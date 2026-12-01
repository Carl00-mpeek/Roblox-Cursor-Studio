//! İmleç PNG'lerinin doğrulanması, Roblox klasörüne güvenli kopyalanması (yedek + SHA-256
//! doğrulama + rollback), "Orijinale Dön", aktif imleç bilgisi, geçmiş ve otomatik onarım.
//! Diske yazan tüm işlemler (`pack_manager::apply_pack_instant` dahil) aynı `APPLY_LOCK`
//! kilidini paylaşır; böylece iki işlem birbirinin dosyasını ezemez.
//!
//! C# sürümündeki `async Task` metotları burada eşzamanlıdır; arayüz bunları arka plan
//! iş parçacığında çağırır.

use crate::config::{self, log_error, paths};
use crate::detector::{self, RobloxDir, KINDS, TARGETS};
use crate::json::{self, JObj, JObjExt};
use crate::pack_manager::PackInfo;
use crate::pngzip;
use crate::{bail, Error, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;

const COPY_RETRY_DELAYS: [u64; 6] = [100, 200, 400, 800, 1200, 1800];
const NO_ROBLOX: &str = "Roblox imleç klasörü bulunamadı. Roblox yüklü ve en az bir kez çalıştırılmış olmalı.";

#[derive(Debug, Default, Clone)]
pub struct ActiveCursorInfo {
    pub found: bool,
    pub files: HashMap<String, Option<PathBuf>>,
    pub originals: HashMap<String, bool>,
    pub active_pack_name: Option<String>,
    pub cache_key: String,
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub id: String,
    pub kind: String,
    pub file: String,
    pub saved_at: f64,
}

impl HistoryEntry {
    pub fn full_path(&self) -> PathBuf {
        paths().history_dir.join(&self.file)
    }
}

// ---------- Doğrulama ve karma ----------
pub fn validate_png(kind: &str, buf: &[u8]) -> std::result::Result<(), String> {
    if buf.len() < 33 {
        return Err("PNG verisi eksik veya bozuk.".into());
    }
    if !pngzip::has_png_signature(buf) {
        return Err("İmleç dosyası geçerli bir PNG değil.".into());
    }
    let Some((w, h)) = pngzip::png_size(buf) else { return Err("PNG IHDR bölümü bulunamadı.".into()) };
    let expected = detector::canvas_size(kind);
    if w != expected || h != expected {
        let file = detector::target_file(kind).unwrap_or("?");
        return Err(format!("{file} {expected}x{expected} olmalı; alınan {w}x{h}."));
    }
    Ok(())
}

pub fn validate_file(kind: &str, path: &Path) -> bool {
    fs::read(path).map(|b| validate_png(kind, &b).is_ok()).unwrap_or(false)
}

pub fn sha256(path: &Path) -> std::io::Result<String> {
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn same_file_hash(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else { return false };
    if !ma.is_file() || !mb.is_file() || ma.len() != mb.len() {
        return false;
    }
    matches!((sha256(a), sha256(b)), (Ok(x), Ok(y)) if x == y)
}

fn copy_once(src: &Path, dst: &Path, attempt: usize) -> Result<()> {
    // Önce aynı klasörde geçici dosyaya yaz; yarım PNG hedefte kalmasın.
    let tmp = PathBuf::from(format!(
        "{}.rbxcs-tmp-{}-{}-{attempt}",
        dst.display(),
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    fs::copy(src, &tmp)?;
    let r = fs::copy(&tmp, dst);
    let _ = fs::remove_file(&tmp);
    r?;
    if same_file_hash(src, dst) {
        Ok(())
    } else {
        bail!("Kopyalama sonrası SHA-256 doğrulaması başarısız.")
    }
}

/// Doğrulamalı kopya; dosya kilitliyse artan aralıklarla tekrar dener.
pub fn copy_file_verified(src: &Path, dst: &Path) -> Result<()> {
    if !src.is_file() {
        bail!("Kaynak dosya bulunamadı: {}", src.display());
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut last = None;
    for (attempt, delay) in COPY_RETRY_DELAYS.iter().enumerate() {
        match copy_once(src, dst, attempt) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                if attempt < COPY_RETRY_DELAYS.len() - 1 {
                    sleep(Duration::from_millis(*delay));
                }
            }
        }
    }
    Err(last.unwrap_or_else(|| Error::new(format!("Dosya kopyalanamadı: {}", dst.display()))))
}

// ---------- Tüm "diske yaz" işlemlerinin paylaştığı sıra ----------
static APPLY_LOCK: Mutex<()> = Mutex::new(());

pub fn with_apply_lock<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    let _g = APPLY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

// ---------- Yedekleme / Uygulama / Geri Alma ----------
pub fn backup_if_needed() -> Result<RobloxDir> {
    let Some(info) = detector::current() else { bail!("{NO_ROBLOX}") };
    for (kind, file) in TARGETS {
        let src = detector::cursor_path(&info, kind).expect("geçerli tür");
        let dst = paths().backup.join(file);
        if src.is_file() && !dst.exists() {
            copy_file_verified(&src, &dst)?;
        }
    }
    Ok(info)
}

/// `current/` klasöründeki imleçleri aktif Roblox sürümüne uygular; biri başarısız olursa
/// önceden uygulananları yedekten geri alır.
pub fn apply_current_to_roblox() -> Result<usize> {
    with_apply_lock(|| {
        let dir_info = backup_if_needed()?;
        let mut pending = Vec::new();
        for (kind, file) in TARGETS {
            let src = paths().current.join(file);
            if !src.is_file() {
                continue;
            }
            if !validate_file(kind, &src) {
                let s = detector::canvas_size(kind);
                bail!("{file} geçersiz veya beklenen {s}x{s} PNG değil.");
            }
            pending.push((file, src, detector::cursor_path(&dir_info, kind).expect("geçerli tür")));
        }
        if pending.is_empty() {
            bail!("Uygulanacak imleç bulunamadı. Önce en az bir imleç seçin.");
        }

        let mut rollback: Vec<(PathBuf, PathBuf)> = Vec::new();
        for (file, src, dst) in &pending {
            let backup_file = paths().backup.join(file);
            if dst.is_file() && backup_file.is_file() {
                rollback.push((dst.clone(), backup_file));
            }
            if let Err(e) = copy_file_verified(src, dst) {
                // Bir dosya kilitliyse diğerlerini yarım uygulanmış bırakma.
                for (d, b) in rollback.iter().rev() {
                    if let Err(re) = copy_file_verified(b, d) {
                        log_error(&re.0);
                    }
                }
                return Err(e);
            }
        }
        for (file, src, dst) in &pending {
            if !same_file_hash(src, dst) {
                bail!("{file} uygulandıktan sonra doğrulanamadı.");
            }
        }
        Ok(pending.len())
    })
}

/// Gerçek Roblox varsayılanlarını geri yükler. Kaynak olarak kullanıcı yedeği değil,
/// uygulamaya gömülü doğrulanmış orijinal PNG'ler kullanılır.
pub fn restore_defaults() -> Result<usize> {
    with_apply_lock(|| {
        let dirs = detector::roblox_dirs();
        let Some(active) = dirs.first() else { bail!("{NO_ROBLOX}") };
        let mut restored = 0;
        let mut missing = Vec::new();
        for (kind, file) in TARGETS {
            let bundled = paths().bundled_originals.join(file);
            if !bundled.is_file() {
                missing.push(file);
                continue;
            }
            if !validate_file(kind, &bundled) {
                bail!("Uygulama içindeki orijinal {file} geçersiz.");
            }
            copy_file_verified(&bundled, &detector::cursor_path(active, kind).expect("geçerli tür"))?;
            restored += 1;
        }
        if !missing.is_empty() {
            bail!("Orijinal imleç dosyaları eksik: {}", missing.join(", "));
        }
        // CURRENT'taki özel imleçleri temizle ki otomatik onarım eski paketi geri kurmasın.
        for (_, file) in TARGETS {
            let _ = fs::remove_file(paths().current.join(file));
        }
        config::with(|c| {
            c.insert("lastPack".into(), "".into());
            c.insert("lastKnownVersion".into(), active.version.clone().into());
        });
        config::save();
        Ok(restored)
    })
}

/// Tek bir imleci Roblox'un orijinaline döndürür; diğerlerine dokunmaz.
pub fn restore_one(kind: &str) -> Result<bool> {
    with_apply_lock(|| {
        let Some(file) = detector::target_file(kind) else { bail!("Geçersiz imleç türü.") };
        let Some(active) = detector::current() else { bail!("{NO_ROBLOX}") };
        let bundled = paths().bundled_originals.join(file);
        if !bundled.is_file() {
            bail!("Orijinal imleç dosyası eksik: {file}");
        }
        if !validate_file(kind, &bundled) {
            bail!("Uygulama içindeki orijinal {file} geçersiz.");
        }
        copy_file_verified(&bundled, &detector::cursor_path(&active, kind).expect("geçerli tür"))?;
        let _ = fs::remove_file(paths().current.join(file));
        config::set_key("lastPack", "".into());
        Ok(true)
    })
}

fn safe_hash(p: &Path) -> String {
    sha256(p).unwrap_or_else(|_| "x".into())
}

/// Roblox'ta o an aktif olan imleçleri okur ve kayıtlı paketlerden biriyle birebir aynı olup
/// olmadığını kontrol eder.
pub fn active_info(packs: &[PackInfo]) -> ActiveCursorInfo {
    let mut result = ActiveCursorInfo::default();
    let Some(dir_info) = detector::current() else { return result };
    result.found = true;

    let mut hashes: HashMap<&str, String> = HashMap::new();
    for kind in KINDS {
        let p = detector::cursor_path(&dir_info, kind).expect("geçerli tür");
        if p.is_file() {
            hashes.insert(kind, sha256(&p).unwrap_or_else(|_| "0".into()));
            result.files.insert(kind.into(), Some(p));
        } else {
            result.files.insert(kind.into(), None);
        }
    }
    result.cache_key = KINDS
        .iter()
        .map(|k| format!("{k}:{}", hashes.get(k).map(String::as_str).unwrap_or("0")))
        .collect::<Vec<_>>()
        .join("-");

    for (kind, file) in TARGETS {
        let orig = paths().bundled_originals.join(file);
        let is_orig = matches!(hashes.get(kind), Some(h) if orig.is_file() && safe_hash(&orig) == *h);
        result.originals.insert(kind.into(), is_orig);
    }

    for pack in packs {
        let (mut compared_any, mut all_match) = (false, true);
        for (kind, file) in TARGETS {
            let pack_file = pack.dir.join(file);
            if !pack_file.is_file() {
                continue;
            }
            compared_any = true;
            match hashes.get(kind) {
                Some(h) if safe_hash(&pack_file) == *h => {}
                _ => {
                    all_match = false;
                    break;
                }
            }
        }
        if compared_any && all_match {
            result.active_pack_name = Some(pack.name.clone());
            break;
        }
    }
    result
}

pub fn current_completion() -> usize {
    TARGETS.iter().filter(|(_, f)| paths().current.join(f).is_file()).count()
}

// ---------- Geçmiş ----------
static HISTORY_GATE: Mutex<()> = Mutex::new(());

fn read_history() -> Vec<JObj> {
    fs::read_to_string(&paths().history_manifest)
        .ok()
        .and_then(|t| json::parse(&t).ok())
        .and_then(|v| match v {
            Value::Array(a) => Some(a.into_iter().filter_map(|x| x.as_object().cloned()).collect()),
            _ => None,
        })
        .unwrap_or_default()
}

fn write_history(list: Vec<JObj>) -> Result<()> {
    let v = Value::Array(list.into_iter().map(Value::Object).collect());
    fs::write(&paths().history_manifest, json::stringify(&v, true))?;
    Ok(())
}

/// Yol bileşeni içermeyen dosya adı (C# `Path.GetFileName`).
fn file_name_only(s: &str) -> String {
    s.rsplit(['/', '\\']).next().unwrap_or("").to_owned()
}

pub fn add_history_entry(kind: &str, buffer: &[u8]) -> Result<()> {
    let _g = HISTORY_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let now = config::now_ms();
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let rnd: String = (0..6).map(|_| CHARS[fastrand::usize(..CHARS.len())] as char).collect();
    let id = format!("{}-{rnd}", now as i64);
    let file = format!("{id}.png");
    fs::write(paths().history_dir.join(&file), buffer)?;

    let mut list = read_history();
    let mut e = JObj::new();
    e.insert("id".into(), id.into());
    e.insert("kind".into(), kind.into());
    e.insert("file".into(), file.into());
    e.insert("savedAt".into(), json::num(now.floor()));
    list.insert(0, e);
    while list.len() > config::HISTORY_MAX {
        if let Some(removed) = list.pop() {
            let _ = fs::remove_file(paths().history_dir.join(file_name_only(removed.str_or("file", ""))));
        }
    }
    write_history(list)
}

pub fn list_history() -> Vec<HistoryEntry> {
    let _g = HISTORY_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let mut v: Vec<HistoryEntry> = read_history()
        .iter()
        .map(|e| HistoryEntry {
            id: e.str_or("id", "").into(),
            kind: e.str_or("kind", "").into(),
            file: file_name_only(e.str_or("file", "")),
            saved_at: e.num_or("savedAt", 0.0),
        })
        .filter(|e| !e.file.is_empty() && e.full_path().is_file())
        .collect();
    v.sort_by(|a, b| b.saved_at.total_cmp(&a.saved_at));
    v
}

pub fn apply_history_item_to_current(id: &str) -> Result<String> {
    let _g = HISTORY_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let list = read_history();
    let Some(entry) = list.iter().find(|e| e.str_or("id", "") == id) else { bail!("Geçmiş öğesi bulunamadı.") };
    let kind = entry.str_or("kind", "");
    let Some(target) = detector::target_file(kind) else { bail!("Geçersiz imleç türü.") };
    let src = paths().history_dir.join(file_name_only(entry.str_or("file", "")));
    if !src.is_file() {
        bail!("Geçmiş dosyası bulunamadı.");
    }
    fs::copy(&src, paths().current.join(target))?;
    Ok(kind.to_owned())
}

pub fn delete_history_item(id: &str) -> Result<bool> {
    let _g = HISTORY_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = read_history();
    let Some(idx) = list.iter().position(|e| e.str_or("id", "") == id) else { return Ok(false) };
    let removed = list.remove(idx);
    let _ = fs::remove_file(paths().history_dir.join(file_name_only(removed.str_or("file", ""))));
    write_history(list)?;
    Ok(true)
}

// ---------- Otomatik Düzeltme ----------
#[derive(Debug, Default)]
pub struct RepairOutcome {
    pub performed: bool,
    pub count: usize,
    pub error: Option<String>,
}

/// Roblox güncellenince ya da dosyalar başka biri tarafından değiştirilince onarır.
pub fn maybe_reinstall(dirs: &[RobloxDir]) -> RepairOutcome {
    let Some(active) = dirs.first() else { return RepairOutcome::default() };
    if !config::with(|c| c.truthy("autoReinstall")) {
        return RepairOutcome::default();
    }
    let latest = active.version.clone();
    let last_known = config::get_str("lastKnownVersion");
    let has_current = TARGETS.iter().any(|(_, f)| paths().current.join(f).is_file());
    if !has_current {
        if last_known != latest {
            config::set_key("lastKnownVersion", latest.into());
        }
        return RepairOutcome::default();
    }

    let needs_repair = last_known != latest
        || TARGETS.iter().any(|(kind, file)| {
            let src = paths().current.join(file);
            src.is_file() && !same_file_hash(&src, &detector::cursor_path(active, kind).expect("geçerli tür"))
        });
    if !needs_repair {
        return RepairOutcome::default();
    }

    match apply_current_to_roblox() {
        Ok(count) => {
            config::set_key("lastKnownVersion", latest.into());
            RepairOutcome { performed: true, count, error: None }
        }
        Err(e) => {
            // Dosyalar Roblox tarafından geçici olarak kilitli olabilir; sonraki turda tekrar dener.
            log_error(&e.0);
            RepairOutcome { performed: false, count: 0, error: Some(e.0) }
        }
    }
}
