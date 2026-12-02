//! Kalıcı veri yolları (`%APPDATA%\RBXCursorStudio` ve altı), gömülü varlıklar, hata günlüğü
//! ve `config.json`. Yollar ve dosya biçimi C# / Electron sürümleriyle birebir aynıdır.

use crate::json::{self, JObj, JObjExt};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

// ---------- Yollar ----------
pub struct Paths {
    pub base: PathBuf,
    pub packs: PathBuf,
    pub backup: PathBuf,
    pub current: PathBuf,
    pub user_bg: PathBuf,
    pub history_dir: PathBuf,
    pub sounds: PathBuf,
    pub history_manifest: PathBuf,
    pub config_path: PathBuf,
    pub error_log: PathBuf,
    /// Gömülü varlıklar ilk açılışta buraya çıkarılır.
    pub bundled: PathBuf,
    pub bundled_bg: PathBuf,
    pub bundled_originals: PathBuf,
}

pub const HISTORY_MAX: usize = 24;

static PATHS: OnceLock<Paths> = OnceLock::new();

/// Veri klasörü. `RBXCS_DATA_DIR` ortam değişkeni testlerde gerçek klasörün yerine geçer.
pub fn paths() -> &'static Paths {
    PATHS.get_or_init(|| {
        let base = std::env::var_os("RBXCS_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| app_data_dir().join("RBXCursorStudio"));
        let bundled = base.join("bundled");
        Paths {
            packs: base.join("packs"),
            backup: base.join("backup"),
            current: base.join("current"),
            user_bg: base.join("backgrounds"),
            history_dir: base.join("history"),
            sounds: base.join("sounds"),
            history_manifest: base.join("history.json"),
            config_path: base.join("config.json"),
            error_log: base.join("error.log"),
            bundled_bg: bundled.join("backgrounds"),
            bundled_originals: bundled.join("originals"),
            bundled,
            base,
        }
    })
}

fn app_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn local_app_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

impl Paths {
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for p in [
            &self.base, &self.packs, &self.backup, &self.current, &self.user_bg,
            &self.history_dir, &self.sounds, &self.bundled_bg, &self.bundled_originals,
        ] {
            fs::create_dir_all(p)?;
        }
        Ok(())
    }
}

// ---------- Gömülü varlıklar (C#'taki EmbeddedResource) ----------
macro_rules! asset {
    ($p:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/", $p))
    };
}

pub static BUNDLED_ORIGINALS: &[(&str, &[u8])] = &[
    ("ArrowCursor.png", asset!("originals/ArrowCursor.png")),
    ("ArrowFarCursor.png", asset!("originals/ArrowFarCursor.png")),
    ("IBeamCursor.png", asset!("originals/IBeamCursor.png")),
    ("MouseLockedCursor.png", asset!("originals/MouseLockedCursor.png")),
];

pub static BUNDLED_BACKGROUNDS: &[(&str, &[u8])] = &[
    ("background.png", asset!("backgrounds/background.png")),
    ("background.jpg", asset!("backgrounds/background.jpg")),
];

pub static LOGO_PNG: &[u8] = asset!("backgrounds/logo.png");
pub static LOGO_ICO: &[u8] = asset!("backgrounds/logo.ico");
pub static LANG_JSON: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/lang.json"));

/// Gömülü orijinal imleçleri ve varsayılan arkaplanları diske çıkarır (boyut aynıysa atlar).
pub fn extract_bundled_assets() {
    let p = paths();
    let groups = [(&p.bundled_originals, BUNDLED_ORIGINALS), (&p.bundled_bg, BUNDLED_BACKGROUNDS)];
    for (dir, items) in groups {
        for (name, data) in items.iter() {
            let target = dir.join(name);
            if fs::metadata(&target).map(|m| m.len() == data.len() as u64).unwrap_or(false) {
                continue;
            }
            if let Err(e) = fs::write(&target, data) {
                log_error(&format!("{}: {e}", target.display()));
            }
        }
    }
}

// ---------- Günlük ----------
static LOG_GATE: Mutex<()> = Mutex::new(());

pub fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

pub fn now_ms() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64
}

/// error.log bu boyutu aşınca `error.old.log` olarak döndürülür (en fazla ~2 × 1 MB disk).
const MAX_LOG_BYTES: u64 = 1024 * 1024;

pub fn log_error(text: &str) {
    let _g = LOG_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let log = &paths().error_log;
    if fs::metadata(log).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let _ = fs::rename(log, log.with_file_name("error.old.log"));
    }
    let line = format!("[{}] {text}\n", now_iso());
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&paths().error_log) {
        let _ = f.write_all(line.as_bytes());
    }
}

// ---------- config.json ----------
pub const THEMES: [&str; 6] = ["blue", "purple", "red", "pink", "yellow", "system"];
pub const TRAIL_STYLES: [&str; 7] = ["classic", "stars", "sparkles", "smoke", "fire", "hearts", "rainbow"];

pub fn defaults() -> JObj {
    let v = json!({
        "theme": "red",
        "accent": "#e11d48",
        "background": "background.png",
        "backgroundDim": 0,
        "backgroundBlur": false,
        "reduceMotion": false,
        "lastPack": "",
        "windowBounds": { "width": 1200, "height": 760 },
        "autoReinstall": true,
        "startOnBoot": false,
        "closeToTray": false,
        "historyEnabled": true,
        "lastKnownVersion": "",
        "cursorAutoFit": true,
        "cursorReference": "roblox-defaults",
        "quickSwitch": { "1": "", "2": "", "3": "" },
        "quickSwitchKeys": { "1": "Control+Alt+1", "2": "Control+Alt+2", "3": "Control+Alt+3" },
        "animToggleKey": "Control+Alt+0",
        "applyLastPackOnLaunch": true,
        "schedulerEnabled": false,
        "schedulerMode": "random",
        "schedulerIntervalMin": 30,
        "schedulerPacks": [],
        "uiSettingsTab": "general",
        "packFavOnly": false,
        "trailEnabled": false,
        "trailColor": "#e11d48",
        "trailLength": 14,
        "trailStyle": "classic",
        "trailEverywhere": false,
        "clickSoundEnabled": false,
        "clickSoundVolume": 0.6,
        "clickSoundFile": "",
        "discordRpcEnabled": true,
        "discordClientId": "",
        // Electron sürümünde localStorage'daydı; artık config.json'da.
        "language": "en",
        "lastUpdateCheck": 0
    });
    match v {
        Value::Object(o) => o,
        _ => unreachable!(),
    }
}

static CONFIG: Mutex<Option<JObj>> = Mutex::new(None);

/// Ayar dosyası biçiminin sürümü. Varsayılanlar ya da anlamlar değiştiğinde artırılır ve
/// `migrate`'e o sürüme geçişi yapan adım eklenir; her adım bir kez, sırayla çalışır.
pub const CONFIG_VERSION: u64 = 1;
const VERSION_KEY: &str = "configVersion";

/// `from` sürümündeki ayarları `CONFIG_VERSION`'a taşır. Değişiklik yaptıysa `true`.
pub fn migrate(cfg: &mut JObj, from: u64) -> bool {
    if from >= CONFIG_VERSION {
        return false;
    }
    for v in from + 1..=CONFIG_VERSION {
        migrate_step(cfg, v);
    }
    cfg.insert(VERSION_KEY.into(), Value::from(CONFIG_VERSION));
    true
}

/// Tek bir sürüme geçiş. Yeni adım eklerken: `if version == 2 { … }`.
/// - 1: sürüm numarası ilk kez yazılıyor; ayarların anlamı değişmedi.
fn migrate_step(_cfg: &mut JObj, _version: u64) {}

fn read_from_disk() -> JObj {
    let mut cfg = defaults();
    let path = &paths().config_path;
    // Dosya yoksa ilk kurulumdur: geçiş gerekmez, güncel sürümle başlar.
    let mut from = CONFIG_VERSION;
    if path.exists() {
        match fs::read_to_string(path).map(|t| json::parse_object(t.trim_start_matches('\u{feff}'))) {
            Ok(Some(o)) => {
                from = o.get(VERSION_KEY).and_then(Value::as_u64).unwrap_or(0);
                cfg.merge(&o);
            }
            Ok(None) => log_error("config.json okunamadı (geçersiz JSON)"),
            Err(e) => log_error(&format!("config.json: {e}")),
        }
    }
    cfg.insert(VERSION_KEY.into(), Value::from(CONFIG_VERSION.max(from)));
    if migrate(&mut cfg, from) {
        // Kilit altındayız; `save()` yerine doğrudan yaz.
        if let Err(e) = write_atomic(path, &json::stringify_obj(&cfg)) {
            log_error(&format!("config.json kaydedilemedi: {e}"));
        }
    }
    cfg
}

/// Config'e kilit altında erişir (ilk erişimde diskten okunur).
pub fn with<R>(f: impl FnOnce(&mut JObj) -> R) -> R {
    let mut g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = g.get_or_insert_with(read_from_disk);
    f(cfg)
}

/// Config'in anlık kopyası.
pub fn snapshot() -> JObj {
    with(|c| c.clone())
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    // Windows'ta da hedefin üzerine yazan atomik yeniden adlandırma (MoveFileEx REPLACE_EXISTING).
    fs::rename(&tmp, path)
}

/// Config'i diske yazar.
pub fn save() {
    let text = with(|c| json::stringify_obj(c));
    let path = &paths().config_path;
    if let Err(e) = write_atomic(path, &text) {
        log_error(&format!("config.json kaydedilemedi: {e}"));
        let _ = fs::write(path, &text);
    }
}

/// Kısmi güncellemeyi mevcut config'in üzerine yazar ve kaydeder.
pub fn set(partial: &JObj) {
    with(|c| c.merge(partial));
    save();
}

pub fn set_key(key: &str, value: Value) {
    with(|c| {
        c.insert(key.to_owned(), value);
    });
    save();
}

pub fn get_str(key: &str) -> String {
    with(|c| c.str_or(key, "").to_owned())
}

pub fn theme() -> String {
    let t = with(|c| c.str_or("theme", "red").to_owned());
    if THEMES.contains(&t.as_str()) { t } else { "red".into() }
}

pub fn language() -> &'static str {
    if with(|c| c.str_or("language", "en") == "tr") { "tr" } else { "en" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_once_and_stamps_version() {
        let mut c = JObj::new();
        assert!(migrate(&mut c, 0));
        assert_eq!(c.get(VERSION_KEY).and_then(Value::as_u64), Some(CONFIG_VERSION));
        assert!(!migrate(&mut c, CONFIG_VERSION));
        assert!(!migrate(&mut c, CONFIG_VERSION + 1), "gelecek sürümün dosyasına dokunulmaz");
    }
}
