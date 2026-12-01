//! C# `Integrations/DiscordRpc.cs` karşılığı: Discord Zengin Durum (Rich Presence), otomatik.
//!
//! Discord'un yerel IPC protokolü (`\\.\pipe\discord-ipc-N`, `[opcode][uzunluk][JSON]`
//! çerçeveleri) doğrudan konuşulur, ek bağımlılık yoktur. Discord kapalıysa sessizce bekler;
//! açılınca 15 sn içinde bağlanır.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use rbxcs_core::config;
use rbxcs_core::json::{num, stringify, JObj};
use serde_json::{json, Value};
use windows_sys::Win32::System::Pipes::PeekNamedPipe;

const DEFAULT_CLIENT_ID: &str = "1554020877723500565";
const GITHUB_URL: &str = "https://github.com/Carl00-mpeek/Roblox-Cursor-Studio";
const POLL: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(3);

struct Conn {
    pipe: Option<File>,
    last_key: String,
}

static CONNECTED: AtomicBool = AtomicBool::new(false);
static ROBLOX_RUNNING: AtomicBool = AtomicBool::new(false);
/// Zamanlayıcının kuşağı; `start`/`stop` değiştirir, eski zamanlayıcı iş parçacığı kendiliğinden biter.
static TIMER_GEN: AtomicU64 = AtomicU64::new(0);

fn gate() -> MutexGuard<'static, Conn> {
    static G: OnceLock<Mutex<Conn>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(Conn { pipe: None, last_key: String::new() })).lock().unwrap_or_else(|e| e.into_inner())
}

fn session_start() -> f64 {
    static S: OnceLock<f64> = OnceLock::new();
    *S.get_or_init(config::now_ms)
}

pub fn connected() -> bool {
    CONNECTED.load(Ordering::SeqCst)
}

/// Her 15 sn'de bir (hemen ilk turla başlayarak) durumu günceller.
pub fn start() {
    session_start();
    let gen = TIMER_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = std::thread::Builder::new().name("DiscordRpc".into()).spawn(move || {
        while TIMER_GEN.load(Ordering::SeqCst) == gen {
            tick();
            let until = Instant::now() + POLL;
            while Instant::now() < until {
                if TIMER_GEN.load(Ordering::SeqCst) != gen {
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    });
}

pub fn stop() {
    TIMER_GEN.fetch_add(1, Ordering::SeqCst);
    disconnect();
}

/// Durumu hemen (arka planda) yeniden gönderir.
pub fn refresh() {
    let _ = std::thread::Builder::new().name("DiscordRpcRefresh".into()).spawn(tick);
}

pub fn set_roblox_running(running: bool) {
    if ROBLOX_RUNNING.swap(running, Ordering::SeqCst) == running {
        return;
    }
    refresh();
}

fn reset(c: &mut Conn) {
    c.pipe = None;
    CONNECTED.store(false, Ordering::SeqCst);
    c.last_key.clear();
}

fn disconnect() {
    let mut c = gate();
    if let Some(p) = c.pipe.as_mut() {
        let _ = write_frame(p, 2, "{}");
    }
    reset(&mut c);
}

/// Her zaman uygulamanın kendi kimliği; isteyen Discord > Etkinlik Gizliliği'nden kapatır.
fn client_id() -> &'static str {
    DEFAULT_CLIENT_ID
}

fn connect(c: &mut Conn) -> bool {
    for i in 0..10 {
        let name = format!(r"\\.\pipe\discord-ipc-{i}");
        let Ok(mut pipe) = OpenOptions::new().read(true).write(true).open(&name) else { continue };
        let hello = json!({ "v": num(1.0), "client_id": client_id() });
        // READY (veya hata) — bağlantının geçerli olduğunu doğrular
        if write_frame(&mut pipe, 0, &stringify(&hello, false)).is_ok() && read_frame(&mut pipe).is_ok() {
            c.pipe = Some(pipe);
            CONNECTED.store(true, Ordering::SeqCst);
            return true;
        }
    }
    false
}

/// Etkinlik yükü (C# ile aynı alan sırası).
pub fn build_activity(roblox_running: bool, last_pack: &str, start_ms: f64, pid: u32, nonce: &str) -> (String, Value) {
    let details = if roblox_running { "Roblox için imleç kullanıyor" } else { "İmleçlerini özelleştiriyor" };
    let units: Vec<u16> = last_pack.encode_utf16().take(128).collect();
    let state = String::from_utf16_lossy(&units);
    let key = format!("{details}|{state}");
    let mut activity = JObj::new();
    activity.insert("details".into(), details.into());
    activity.insert("timestamps".into(), json!({ "start": num(start_ms) }));
    activity.insert("instance".into(), false.into());
    activity.insert("buttons".into(), json!([{ "label": "GitHub", "url": GITHUB_URL }]));
    if !state.is_empty() {
        activity.insert("state".into(), state.into());
    }
    let payload = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": num(pid as f64), "activity": Value::Object(activity) },
        "nonce": nonce,
    });
    (key, payload)
}

fn tick() {
    let mut c = gate();
    if c.pipe.is_none() {
        reset(&mut c);
        if !connect(&mut c) {
            return;
        }
    }
    let (key, payload) = build_activity(
        ROBLOX_RUNNING.load(Ordering::SeqCst),
        &config::get_str("lastPack"),
        session_start(),
        std::process::id(),
        &new_guid(),
    );
    if key == c.last_key {
        return;
    }
    let Some(pipe) = c.pipe.as_mut() else { return };
    let ok = write_frame(pipe, 1, &stringify(&payload, false)).is_ok() && read_frame(pipe).is_ok();
    if ok {
        c.last_key = key;
    } else {
        // Discord kapandı: bağlantıyı bırak, sonraki turda yeniden aranır.
        reset(&mut c);
    }
}

pub fn encode_frame(opcode: i32, json: &str) -> Vec<u8> {
    let body = json.as_bytes();
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&opcode.to_le_bytes());
    frame.extend_from_slice(&(body.len() as i32).to_le_bytes());
    frame.extend_from_slice(body);
    frame
}

fn write_frame(f: &mut File, opcode: i32, json: &str) -> std::io::Result<()> {
    f.write_all(&encode_frame(opcode, json))?;
    f.flush()
}

fn read_frame(f: &mut File) -> std::io::Result<String> {
    let header = read_exact_timeout(f, 8)?;
    let len = i32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    if !(0..=1 << 20).contains(&len) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "geçersiz çerçeve"));
    }
    Ok(String::from_utf8_lossy(&read_exact_timeout(f, len as usize)?).into_owned())
}

/// Discord yanıt vermezse iş parçacığı sonsuza dek takılmasın: veri gelene kadar en fazla 3 sn bekler.
fn read_exact_timeout(f: &mut File, n: usize) -> std::io::Result<Vec<u8>> {
    let mut buf = vec![0u8; n];
    let mut got = 0;
    let deadline = Instant::now() + READ_TIMEOUT;
    while got < n {
        let mut avail = 0u32;
        let ok = unsafe {
            PeekNamedPipe(f.as_raw_handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut avail, std::ptr::null_mut())
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        if avail == 0 {
            if Instant::now() >= deadline {
                return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "Discord yanıt vermedi"));
            }
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let want = (n - got).min(avail as usize);
        let r = f.read(&mut buf[got..got + want])?;
        if r == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        got += r;
    }
    Ok(buf)
}

/// Rastgele bir GUID ("xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx"), C# `Guid.NewGuid()` biçiminde.
pub fn new_guid() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut bytes = [0u8; 16];
    for (i, chunk) in bytes.chunks_mut(8).enumerate() {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.write_usize(i);
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_layout() {
        let f = encode_frame(1, "{}");
        assert_eq!(f, vec![1, 0, 0, 0, 2, 0, 0, 0, b'{', b'}']);
    }

    #[test]
    fn activity_payload_matches_csharp() {
        let (key, p) = build_activity(false, "Benim Paketim", 1700000000000.0, 42, "n");
        assert_eq!(key, "İmleçlerini özelleştiriyor|Benim Paketim");
        assert_eq!(
            stringify(&p, false),
            r#"{"cmd":"SET_ACTIVITY","args":{"pid":42,"activity":{"details":"İmleçlerini özelleştiriyor","timestamps":{"start":1700000000000},"instance":false,"buttons":[{"label":"GitHub","url":"https://github.com/Carl00-mpeek/Roblox-Cursor-Studio"}],"state":"Benim Paketim"}},"nonce":"n"}"#
        );
        let (_, p) = build_activity(true, "", 1.0, 1, "n");
        assert!(p["args"]["activity"].get("state").is_none());
        let long = "x".repeat(300);
        let (key, _) = build_activity(true, &long, 1.0, 1, "n");
        assert_eq!(key.len(), "Roblox için imleç kullanıyor|".len() + 128);
    }

    #[test]
    fn guid_format() {
        let g = new_guid();
        assert_eq!(g.len(), 36);
        assert_eq!(&g[14..15], "4");
        assert_ne!(g, new_guid());
    }
}
