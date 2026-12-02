//! C# `Services/SystemIntegration.cs` karşılığı (tepsi simgesi `tray` modülündedir):
//! Windows başlangıcında açılma, `.rbxcursor` dosya ilişkilendirmesi ve tek örnek
//! (ikinci açılış dosya yolunu adlandırılmış bir pipe üzerinden ilk örneğe iletir).
//!
//! Kayıt defteri anahtarları, mutex ve pipe adları C# sürümüyle birebir aynıdır; böylece
//! iki sürüm aynı kurulumu paylaşabilir ve birbirini "ilk örnek" olarak tanır.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rbxcs_core::config;
use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_BROKEN_PIPE, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex};
use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;
use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

use crate::win32::wide;

/// Çalışan exe'nin tam yolu (C# `Paths.ExePath`).
pub fn exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

// ---------------- küçük kayıt defteri sarmalayıcısı (HKCU) ----------------

struct Key(HKEY);

impl Key {
    fn open(sub: &str) -> Option<Key> {
        let s = wide(sub);
        let mut h: HKEY = std::ptr::null_mut();
        (unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, s.as_ptr(), 0, KEY_READ, &mut h) } == 0).then_some(Key(h))
    }

    fn create(sub: &str) -> std::io::Result<Key> {
        let s = wide(sub);
        let mut h: HKEY = std::ptr::null_mut();
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                s.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE,
                std::ptr::null(),
                &mut h,
                std::ptr::null_mut(),
            )
        };
        if rc == 0 {
            Ok(Key(h))
        } else {
            Err(std::io::Error::from_raw_os_error(rc as i32))
        }
    }

    /// Dizgi değeri ("" = varsayılan değer); yoksa ya da dizgi değilse `None`.
    fn get_str(&self, name: &str) -> Option<String> {
        let n = wide(name);
        let (mut ty, mut size) = (0u32, 0u32);
        unsafe {
            if RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null(), &mut ty, std::ptr::null_mut(), &mut size) != 0 {
                return None;
            }
            if ty != REG_SZ && ty != REG_EXPAND_SZ {
                return None;
            }
            let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
            let mut bytes = (buf.len() * 2) as u32;
            if RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr() as *mut u8, &mut bytes) != 0 {
                return None;
            }
            buf.truncate(bytes as usize / 2);
            while buf.last() == Some(&0) {
                buf.pop();
            }
            Some(String::from_utf16_lossy(&buf))
        }
    }

    fn get_dword(&self, name: &str) -> Option<u32> {
        let n = wide(name);
        let (mut ty, mut v, mut size) = (0u32, 0u32, 4u32);
        let rc = unsafe { RegQueryValueExW(self.0, n.as_ptr(), std::ptr::null(), &mut ty, &mut v as *mut u32 as *mut u8, &mut size) };
        (rc == 0 && ty == REG_DWORD && size == 4).then_some(v)
    }

    fn set_str(&self, name: &str, value: &str) -> std::io::Result<()> {
        let n = wide(name);
        let v = wide(value);
        let rc = unsafe { RegSetValueExW(self.0, n.as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32) };
        if rc == 0 {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(rc as i32))
        }
    }

    fn delete_value(&self, name: &str) {
        let n = wide(name);
        unsafe {
            RegDeleteValueW(self.0, n.as_ptr());
        }
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

// ---------------- Windows vurgu rengi ----------------

/// Windows'ta seçili vurgu rengi (RGB). `DWM\AccentColor` 0xAABBGGRR biçimindedir.
pub fn accent_color() -> Option<[u8; 3]> {
    let v = Key::open(r"Software\Microsoft\Windows\DWM")?.get_dword("AccentColor")?;
    Some([v as u8, (v >> 8) as u8, (v >> 16) as u8])
}

// ---------------- Windows başlangıcında açılma ----------------

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "RBX Cursor Studio";

pub fn startup_is_enabled() -> bool {
    let exe = exe_path();
    let Some(file) = exe.file_name().and_then(|f| f.to_str()) else { return false };
    Key::open(RUN_KEY)
        .and_then(|k| k.get_str(RUN_VALUE))
        .is_some_and(|v| v.to_lowercase().contains(&file.to_lowercase()))
}

pub fn startup_set(on: bool) -> std::io::Result<()> {
    let k = Key::create(RUN_KEY)?;
    if on {
        k.set_str(RUN_VALUE, &format!("\"{}\"", exe_path().display()))
    } else {
        if k.get_str(RUN_VALUE).is_some() {
            k.delete_value(RUN_VALUE);
        }
        Ok(())
    }
}

// ---------------- .rbxcursor dosya ilişkilendirmesi ----------------

const PROG_ID: &str = "RBXCursorStudio.Pack";

/// .rbxcursor dosyalarına çift tıklayınca bu uygulama açılsın (kullanıcı başına, yönetici gerekmez).
pub fn ensure_file_association() {
    if let Err(e) = register_association() {
        config::log_error(&format!("FileAssociation: {e}"));
    }
}

fn register_association() -> std::io::Result<()> {
    let exe = exe_path().display().to_string();
    let command = format!("\"{exe}\" \"%1\"");
    let cmd_key = format!(r"Software\Classes\{PROG_ID}\shell\open\command");
    if Key::open(&cmd_key).and_then(|k| k.get_str("")).as_deref() == Some(command.as_str()) {
        return Ok(());
    }
    Key::create(r"Software\Classes\.rbxcursor")?.set_str("", PROG_ID)?;
    Key::create(&format!(r"Software\Classes\{PROG_ID}"))?.set_str("", "RBX Cursor Studio Paketi")?;
    Key::create(&format!(r"Software\Classes\{PROG_ID}\DefaultIcon"))?.set_str("", &format!("\"{exe}\",0"))?;
    Key::create(&cmd_key)?.set_str("", &command)?;
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());
    }
    Ok(())
}

// ---------------- tek örnek ----------------

/// Aynı anda tek örnek. İkinci açılış (ör. bir .rbxcursor'a çift tık) argümanını adlandırılmış
/// bir pipe üzerinden ilk örneğe iletir ve kapanır.
pub struct SingleInstance {
    mutex: HANDLE,
    pipe_name: String,
    is_first: bool,
    stop: Arc<AtomicBool>,
    server: Option<JoinHandle<()>>,
}

unsafe impl Send for SingleInstance {}

fn user_name() -> String {
    let mut buf = [0u16; 257];
    let mut len = buf.len() as u32;
    if unsafe { GetUserNameW(buf.as_mut_ptr(), &mut len) } != 0 && len > 0 {
        return String::from_utf16_lossy(&buf[..len as usize - 1]);
    }
    std::env::var("USERNAME").unwrap_or_default()
}

/// Karşılama için kullanıcının adı: Windows'taki görünen adın ilk kelimesi (ör. "Ayşe Yılmaz" →
/// "Ayşe"), yoksa oturum açma adı. Bulunamazsa boş.
pub fn greeting_name() -> String {
    use windows_sys::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let display = if unsafe { GetUserNameExW(NameDisplay, buf.as_mut_ptr(), &mut len) } != 0 {
            String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())])
        } else {
            String::new()
        };
        let raw = if display.trim().is_empty() { user_name() } else { display };
        first_name(&raw)
    })
    .clone()
}

/// Görünen addan karşılamada kullanılacak kısım: ilk kelime, ilk harfi büyük; e-posta ya da
/// alan adı biçimindeyse (`ad@…`, `ALAN\ad`) yalnızca ad kısmı.
fn first_name(raw: &str) -> String {
    let s = raw.rsplit('\\').next().unwrap_or(raw);
    let s = s.split('@').next().unwrap_or(s);
    let word = s.split_whitespace().next().unwrap_or("").chars().take(24).collect::<String>();
    let mut c = word.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// C#'taki kimlik: SHA-256(kullanıcı adı + "|RBXCursorStudio") büyük harf onaltılık ilk 16 karakter.
pub fn instance_id(user: &str) -> String {
    let hash = Sha256::digest(format!("{user}|RBXCursorStudio").as_bytes());
    hash.iter().map(|b| format!("{b:02X}")).collect::<String>()[..16].to_string()
}

impl SingleInstance {
    pub fn new() -> Self {
        let id = instance_id(&user_name());
        let name = wide(&format!(r"Local\RBXCursorStudio-{id}"));
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
        let is_first = !mutex.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
        SingleInstance {
            mutex,
            pipe_name: format!(r"\\.\pipe\RBXCursorStudio-{id}"),
            is_first,
            stop: Arc::new(AtomicBool::new(false)),
            server: None,
        }
    }

    pub fn is_first(&self) -> bool {
        self.is_first
    }

    /// İkinci örnekten: mesajı ilk örneğe gönder (en fazla 2 sn bağlanmayı dener).
    pub fn send_to_first(&self, message: &str) -> bool {
        send_pipe(&self.pipe_name, message.as_bytes(), Duration::from_millis(2000))
    }

    /// İlk örnekte: gelen mesajları dinle (geri çağrı arka plan iş parçacığından gelir).
    pub fn listen(&mut self, on_message: impl Fn(String) + Send + 'static) {
        let name = wide(&self.pipe_name);
        let stop = self.stop.clone();
        self.server = std::thread::Builder::new()
            .name("SingleInstancePipe".into())
            .spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    match serve_once(&name, &stop) {
                        Ok(Some(msg)) => on_message(msg),
                        Ok(None) => {}
                        Err(e) => {
                            if !stop.load(Ordering::SeqCst) {
                                config::log_error(&format!("SingleInstance: {e}"));
                                std::thread::sleep(Duration::from_millis(500));
                            }
                        }
                    }
                }
            })
            .ok();
    }
}

impl Default for SingleInstance {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if self.is_first {
            // Bekleyen ConnectNamedPipe'ı uyandır.
            send_pipe(&self.pipe_name, b"", Duration::from_millis(100));
            if let Some(t) = self.server.take() {
                let _ = t.join();
            }
            unsafe {
                ReleaseMutex(self.mutex);
            }
        }
        if !self.mutex.is_null() {
            unsafe {
                CloseHandle(self.mutex);
            }
        }
    }
}

fn send_pipe(name: &str, data: &[u8], timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let wname = wide(name);
    loop {
        match OpenOptions::new().write(true).open(name) {
            Ok(mut f) => return f.write_all(data).and_then(|_| f.flush()).is_ok(),
            Err(e) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return false;
                }
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) {
                    unsafe {
                        WaitNamedPipeW(wname.as_ptr(), left.as_millis().max(1) as u32);
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(50).min(left));
                }
            }
        }
    }
}

/// Bir istemciyi bekler, gönderdiği her şeyi okur. Durdurulduysa `None`.
fn serve_once(name: &[u16], stop: &AtomicBool) -> std::io::Result<Option<String>> {
    struct Pipe(HANDLE);
    impl Drop for Pipe {
        fn drop(&mut self) {
            unsafe {
                DisconnectNamedPipe(self.0);
                CloseHandle(self.0);
            }
        }
    }
    let h = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            // Her turda önceki örnek kapatıldığı için pipe'ın tek örneği bizimkidir; aynı adı önceden
            // açmış başka bir süreç varsa (pipe ele geçirme) oluşturma başarısız olur. Ağdan bağlanan istemciler reddedilir.
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            4096,
            0,
            std::ptr::null(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    let pipe = Pipe(h);
    if unsafe { ConnectNamedPipe(pipe.0, std::ptr::null_mut()) } == 0 {
        let err = unsafe { GetLastError() };
        if err != ERROR_PIPE_CONNECTED {
            return Err(std::io::Error::from_raw_os_error(err as i32));
        }
    }
    if stop.load(Ordering::SeqCst) {
        return Ok(None);
    }
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let mut read = 0u32;
        let ok = unsafe { ReadFile(pipe.0, buf.as_mut_ptr(), buf.len() as u32, &mut read, std::ptr::null_mut()) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err == ERROR_BROKEN_PIPE {
                break;
            }
            return Err(std::io::Error::from_raw_os_error(err as i32));
        }
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buf[..read as usize]);
        if data.len() > 1 << 20 {
            break;
        }
    }
    Ok(Some(String::from_utf8_lossy(&data).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn greeting_names() {
        assert_eq!(first_name("Ayşe Yılmaz"), "Ayşe");
        assert_eq!(first_name("demha"), "Demha");
        assert_eq!(first_name("DESKTOP-1\\oyuncu"), "Oyuncu");
        assert_eq!(first_name("ali@outlook.com"), "Ali");
        assert_eq!(first_name("  "), "");
    }

    #[test]
    fn instance_id_matches_csharp_format() {
        let id = instance_id("Oyuncu");
        assert_eq!(id.len(), 16);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));
        // SHA-256("a|RBXCursorStudio") — sabit girdi, sabit çıktı
        assert_eq!(instance_id("a"), instance_id("a"));
        assert_ne!(instance_id("a"), instance_id("b"));
    }

    #[test]
    fn pipe_roundtrip() {
        let name = format!(r"\\.\pipe\RBXCursorStudio-test-{}", std::process::id());
        let wname = wide(&name);
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let s2 = stop.clone();
        let t = std::thread::spawn(move || {
            let _ = tx.send(serve_once(&wname, &s2));
        });
        assert!(send_pipe(&name, "C:\\paket.rbxcursor".as_bytes(), Duration::from_secs(3)));
        let got = rx.recv_timeout(Duration::from_secs(3)).unwrap().unwrap();
        assert_eq!(got.as_deref(), Some("C:\\paket.rbxcursor"));
        t.join().unwrap();
        stop.store(true, Ordering::SeqCst);
    }
}
