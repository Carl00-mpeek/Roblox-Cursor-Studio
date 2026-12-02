//! Animasyonlu imlecin denetleyici tarafı (C# `Animation/AnimController.cs`): `anim/config.json`'u
//! yönetir, motoru (`AnimEngine`) yapılandırır ve Roblox'un kendi statik imleç dokusunu senkron
//! tutar — bir duruma animasyon atanınca o durumun PNG'si (görünmez marker'lı) şeffaf PNG ile
//! değiştirilir, animasyon kaldırılınca orijinal PNG geri konur.
//!
//! C#'taki `async` metotlar burada eşzamanlıdır; arayüz bunları arka plan iş parçacığında çağırır.
//! Roblox'a yazan adımlar `cursor_manager::apply_current_to_roblox` üzerinden genel uygulama
//! kilidini kendileri alır; bu yüzden bu metotlar o kilit TUTULURKEN çağrılmamalıdır.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};

use rbxcs_core::json::{self, JObj, JObjExt};
use rbxcs_core::pack_manager::{self, ApplyResult};
use rbxcs_core::{bail, config, cursor_manager, detector, pngzip, Result};
use serde_json::Value;

use crate::anim_engine::{AnimEngine, AnimSettings};

pub const STATES: [&str; 4] = ["arrow", "click", "text", "shiftlock"];
pub const MAX_FPS: i32 = 240;

/// pngzip ile aynı: click = ArrowCursor.png (hover), text = IBeamCursor.png
const MARKERS: [(&str, i32); 2] = [("click", 3), ("text", 5)];

fn marker_of(kind: &str) -> i32 {
    MARKERS.iter().find(|(k, _)| *k == kind).map(|(_, m)| *m).unwrap_or(0)
}

fn is_state(kind: &str) -> bool {
    STATES.contains(&kind)
}

pub type StateCallback = Arc<dyn Fn(&str) + Send + Sync>;
pub type EnabledCallback = Arc<dyn Fn(bool) + Send + Sync>;
pub type ClickCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Callbacks {
    state: Option<StateCallback>,
    enabled: Option<EnabledCallback>,
    click: Option<ClickCallback>,
}

pub struct AnimController {
    anim_dir: PathBuf,
    png_backup_dir: PathBuf,
    cfg_path: PathBuf,
    cfg: Mutex<JObj>,
    engine: AnimEngine,
    enabled: Mutex<bool>,
    last_state: Mutex<String>,
    callbacks: RwLock<Callbacks>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn default_state() -> JObj {
    let mut o = JObj::new();
    o.insert("ani".into(), "".into());
    o.insert("scale".into(), json::num(1.0));
    o.insert("speed".into(), json::num(1.0));
    o.insert("fps".into(), json::num(0.0));
    o.insert("centerAuto".into(), true.into());
    o.insert("hotspotX".into(), json::num(-1.0));
    o.insert("hotspotY".into(), json::num(-1.0));
    o
}

fn clamp_fps(v: Option<&Value>) -> i32 {
    (json::to_number(v, 0.0).round_ties_even() as i32).clamp(0, MAX_FPS)
}

fn n(o: &JObj, k: &str, def: f64) -> f64 {
    json::to_number(o.get(k), def)
}

/// `centerAuto` yalnızca açıkça `false` ise kapalıdır.
fn center(o: &JObj) -> bool {
    !matches!(o.get("centerAuto"), Some(Value::Bool(false)))
}

fn settings_of(s: &JObj) -> AnimSettings {
    AnimSettings {
        scale: n(s, "scale", 1.0),
        speed: n(s, "speed", 1.0),
        fps: clamp_fps(s.get("fps")),
        hotspot_x: n(s, "hotspotX", -1.0) as i32,
        hotspot_y: n(s, "hotspotY", -1.0) as i32,
        center_auto: center(s),
    }
}

fn png_path(kind: &str) -> PathBuf {
    config::paths().current.join(detector::target_file(kind).unwrap_or("_"))
}

fn apply_quiet() {
    if let Err(e) = cursor_manager::apply_current_to_roblox() {
        config::log_error(&format!("Animasyon PNG senkronu Roblox'a uygulanamadı: {e}"));
    }
}

/// Paket meta verisindeki bir duruma ait seçenekler (`ani` hariç).
fn options_from(entry: &JObj) -> JObj {
    let mut o = JObj::new();
    for k in ["scale", "speed", "fps", "centerAuto", "hotspotX", "hotspotY"] {
        o.insert(k.into(), entry.get(k).cloned().unwrap_or(Value::Null));
    }
    o
}

impl AnimController {
    /// Süreç genelindeki tek denetleyici (C# `AnimController.Instance`).
    pub fn instance() -> &'static AnimController {
        static INSTANCE: OnceLock<AnimController> = OnceLock::new();
        INSTANCE.get_or_init(|| AnimController::with_dir(config::paths().base.join("anim")))
    }

    fn with_dir(anim_dir: PathBuf) -> AnimController {
        let png_backup_dir = anim_dir.join("png-backup");
        let cfg_path = anim_dir.join("config.json");
        let _ = fs::create_dir_all(&png_backup_dir);
        let cfg = read_cfg(&cfg_path);
        let global = cfg.obj("__global").cloned().unwrap_or_default();
        let enabled = global.truthy("enabled");
        let engine = AnimEngine::new();
        engine.set_enabled(enabled);
        engine.set_follow_ms(global.num_or("followMs", 8.0) as i32);

        let c = AnimController {
            anim_dir,
            png_backup_dir,
            cfg_path,
            cfg: Mutex::new(cfg),
            engine,
            enabled: Mutex::new(enabled),
            last_state: Mutex::new("arrow".into()),
            callbacks: RwLock::new(Callbacks::default()),
        };
        // Motor olaylarını denetleyicinin dinleyicilerine aktar. (Tek örnek 'static olduğundan
        // geri çağrılar `instance()` üzerinden erişir.)
        c.engine.on_state_changed(Arc::new(|s: &str| {
            let me = AnimController::instance();
            *lock(&me.last_state) = s.to_string();
            let cb = me.callbacks.read().unwrap_or_else(|e| e.into_inner()).state.clone();
            if let Some(cb) = cb {
                cb(s);
            }
        }));
        c.engine.on_click(Arc::new(|| {
            let cb = AnimController::instance().callbacks.read().unwrap_or_else(|e| e.into_inner()).click.clone();
            if let Some(cb) = cb {
                cb();
            }
        }));
        c
    }

    pub fn engine(&self) -> &AnimEngine {
        &self.engine
    }

    pub fn anim_dir(&self) -> &Path {
        &self.anim_dir
    }

    pub fn enabled(&self) -> bool {
        *lock(&self.enabled)
    }

    pub fn last_state(&self) -> String {
        lock(&self.last_state).clone()
    }

    pub fn on_state_changed(&self, cb: StateCallback) {
        self.callbacks.write().unwrap_or_else(|e| e.into_inner()).state = Some(cb);
    }

    pub fn on_enabled_changed(&self, cb: EnabledCallback) {
        self.callbacks.write().unwrap_or_else(|e| e.into_inner()).enabled = Some(cb);
    }

    pub fn on_click_sound(&self, cb: ClickCallback) {
        self.callbacks.write().unwrap_or_else(|e| e.into_inner()).click = Some(cb);
    }

    fn write_cfg(&self) {
        let text = json::stringify_obj(&lock(&self.cfg));
        if let Err(e) = fs::write(&self.cfg_path, text) {
            config::log_error(&format!("anim/config.json yazılamadı: {e}"));
        }
    }

    pub fn get_config(&self) -> JObj {
        lock(&self.cfg).clone()
    }

    fn state_cfg(&self, kind: &str) -> JObj {
        lock(&self.cfg).obj(kind).cloned().unwrap_or_else(default_state)
    }

    fn state_ani(&self, kind: &str) -> String {
        lock(&self.cfg).obj(kind).map(|s| s.str_or("ani", "").to_string()).unwrap_or_default()
    }

    fn backup_path(&self, kind: &str) -> PathBuf {
        self.png_backup_dir.join(detector::target_file(kind).unwrap_or("_"))
    }

    fn load_into_engine(&self, kind: &str, s: &JObj) -> Result<usize> {
        self.engine.set_ani(kind, Path::new(s.str_or("ani", "")), settings_of(s))
    }

    // ---------- genel ayarlar / aç-kapa ----------
    pub fn set_global_settings(&self, options: &JObj) -> JObj {
        let g = {
            let mut cfg = lock(&self.cfg);
            let g = cfg.entry("__global").or_insert_with(|| Value::Object(JObj::new()));
            if !g.is_object() {
                *g = Value::Object(JObj::new());
            }
            let g = g.as_object_mut().expect("nesne");
            g.merge(options);
            if let Some(f) = g.get("followMs").and_then(Value::as_f64) {
                g.insert("followMs".into(), json::num((f.round_ties_even() as i32).clamp(1, 50) as f64));
            }
            g.clone()
        };
        self.write_cfg();
        self.engine.set_follow_ms(g.num_or("followMs", 8.0) as i32);
        g
    }

    /// Overlay'i açar/kapatır (genel kısayol). Kapanınca .ani atanmış durumların şeffaf PNG'leri
    /// gerçek PNG'lerle değiştirilir (yoksa Roblox'ta görünmez imleç kalırdı). PNG eşitlemesi arka
    /// plan iş parçacığında yapılır.
    pub fn set_enabled(&'static self, on: bool) -> bool {
        *lock(&self.enabled) = on;
        {
            let mut cfg = lock(&self.cfg);
            if let Some(g) = cfg.get_mut("__global").and_then(Value::as_object_mut) {
                g.insert("enabled".into(), on.into());
            }
        }
        self.write_cfg();
        self.engine.set_enabled(on);
        let cb = self.callbacks.read().unwrap_or_else(|e| e.into_inner()).enabled.clone();
        if let Some(cb) = cb {
            cb(on);
        }
        std::thread::spawn(move || self.sync_pngs_for_enabled_state());
        on
    }

    pub fn toggle_enabled(&'static self) -> bool {
        self.set_enabled(!self.enabled())
    }

    pub fn set_click_sound_enabled(&self, on: bool) {
        self.engine.set_click_sound(on);
    }

    fn sync_pngs_for_enabled_state(&self) {
        for kind in STATES {
            if self.state_ani(kind).is_empty() {
                continue;
            }
            let r = if self.enabled() { self.blank_static_png(kind) } else { self.restore_static_png(kind, true) };
            if let Err(e) = r {
                config::log_error(&format!("PNG eşitlenemedi ({kind}): {e}"));
            }
        }
    }

    // ---------- statik PNG boşaltma / geri yükleme ----------
    fn blank_static_png(&self, kind: &str) -> Result<()> {
        let (live, backup) = (png_path(kind), self.backup_path(kind));
        if live.is_file() && !backup.is_file() {
            fs::copy(&live, &backup)?;
        }
        let size = detector::canvas_size(kind) as i32;
        fs::write(&live, pngzip::make_transparent_png(size, size, marker_of(kind)))?;
        apply_quiet();
        Ok(())
    }

    fn restore_static_png(&self, kind: &str, keep_backup: bool) -> Result<()> {
        let (live, backup) = (png_path(kind), self.backup_path(kind));
        if !backup.is_file() {
            return Ok(());
        }
        fs::copy(&backup, &live)?;
        if !keep_backup {
            fs::remove_file(&backup)?;
        }
        apply_quiet();
        Ok(())
    }

    /// Eski sürümler PNG'yi marker'sız boşaltıyordu; .ani atanmış durumları bir kez yükselt.
    fn upgrade_blank_markers(&self) {
        let mut changed = false;
        for (kind, marker) in MARKERS {
            if self.state_ani(kind).is_empty() {
                continue;
            }
            let live = png_path(kind);
            let size = detector::canvas_size(kind) as i32;
            let expected = pngzip::make_transparent_png(size, size, marker);
            if let Ok(cur) = fs::read(&live) {
                // Aynı marker ile başka bir sıkıştırıcının ürettiği PNG de kabul.
                if cur == expected || is_blank_with_marker(&cur, size as u32, marker as u8) {
                    continue;
                }
            }
            match fs::write(&live, &expected) {
                Ok(()) => changed = true,
                Err(e) => config::log_error(&format!("Marker yükseltilemedi ({kind}): {e}")),
            }
        }
        if changed {
            apply_quiet();
        }
    }

    // ---------- genel API ----------

    /// Bir duruma .ani atar (`ani_path` boşsa animasyonu kaldırır). Güncel durum yapılandırmasını döndürür.
    pub fn set_state_ani(&self, kind: &str, ani_path: &str, options: &JObj) -> Result<JObj> {
        if !is_state(kind) {
            bail!("Geçersiz durum: {kind}");
        }
        let mut state_cfg = self.state_cfg(kind);
        state_cfg.merge(options);

        if ani_path.is_empty() {
            state_cfg.insert("ani".into(), "".into());
            lock(&self.cfg).insert(kind.into(), Value::Object(state_cfg.clone()));
            self.write_cfg();
            self.engine.clear(kind);
            self.restore_static_png(kind, false)?;
            return Ok(state_cfg);
        }

        if !Path::new(ani_path).is_file() {
            bail!("ANI dosyası bulunamadı: {ani_path}");
        }
        state_cfg.insert("ani".into(), ani_path.into());
        // Önce motor dosyayı gerçekten yüklesin; bozuksa kullanıcı gerçek bir hata görür ve
        // diskteki imleç boşaltılmadan kalır.
        self.load_into_engine(kind, &state_cfg)?;

        lock(&self.cfg).insert(kind.into(), Value::Object(state_cfg.clone()));
        self.write_cfg();
        // Overlay kapalıyken boşaltma: aksi halde Roblox'ta görünmez imleç kalır.
        if self.enabled() {
            self.blank_static_png(kind)?;
        }
        Ok(state_cfg)
    }

    pub fn preview_state(&self, kind: &str, ms: i32) -> Result<()> {
        if !is_state(kind) {
            bail!("Geçersiz durum: {kind}");
        }
        let s = self.state_cfg(kind);
        if s.str_or("ani", "").is_empty() {
            bail!("Önce bu durum için bir .ani dosyası ata.");
        }
        if !self.engine.is_loaded(kind) {
            // Uygulama açılışında yüklenemediyse şimdi tekrar dene.
            self.load_into_engine(kind, &s)?;
        }
        if !self.engine.preview(kind, ms) {
            bail!("Bu durum için yüklü bir animasyon yok.");
        }
        Ok(())
    }

    pub fn set_state_config(&self, kind: &str, options: &JObj) -> Result<JObj> {
        if !is_state(kind) {
            bail!("Geçersiz durum: {kind}");
        }
        let s = {
            let mut cfg = lock(&self.cfg);
            let mut s = cfg.obj(kind).cloned().unwrap_or_else(default_state);
            s.merge(options);
            cfg.insert(kind.into(), Value::Object(s.clone()));
            s
        };
        self.write_cfg();
        if !s.str_or("ani", "").is_empty() {
            self.engine.configure(kind, settings_of(&s));
        }
        Ok(s)
    }

    /// Animasyonlu Paket için yalnızca .ani atanmış durumların anlık görüntüsü
    /// (`pack_manager::save_anim_pack_as` girdisi). `only_kinds` boşsa tüm durumlar.
    pub fn snapshot_for_pack(&self, only_kinds: &[String]) -> Option<JObj> {
        let cfg = lock(&self.cfg);
        let mut anim = JObj::new();
        for kind in STATES.iter().filter(|k| only_kinds.is_empty() || only_kinds.iter().any(|o| o == *k)) {
            let Some(s) = cfg.obj(kind) else { continue };
            let ani = s.str_or("ani", "");
            if ani.is_empty() || !Path::new(ani).is_file() {
                continue;
            }
            let mut e = JObj::new();
            e.insert("ani".into(), ani.into());
            e.merge(&options_from(s));
            anim.insert((*kind).into(), Value::Object(e));
        }
        if anim.is_empty() {
            return None;
        }
        let mut out = JObj::new();
        out.insert("anim".into(), Value::Object(anim));
        out.insert("global".into(), cfg.get("__global").cloned().unwrap_or_else(|| Value::Object(JObj::new())));
        Some(out)
    }

    /// Animasyonlu Paketin kayıtlı yapılandırmasını uygular. Pakette olmayan durumların
    /// animasyonu temizlenir; bir durum başarısız olsa bile diğerleri uygulanır.
    pub fn apply_pack_anim(&self, dir: &Path, meta: Option<&JObj>) {
        let Some(meta) = meta else { return };
        let Some(anim) = meta.obj("anim") else { return };
        for kind in STATES {
            let r = (|| -> Result<()> {
                match anim.obj(kind).filter(|e| !e.str_or("ani", "").is_empty()) {
                    Some(entry) => {
                        let rel = entry.str_or("ani", "");
                        if Path::new(rel).is_absolute() || rel.starts_with(['\\', '/']) {
                            bail!("Paket içindeki .ani yolu geçersiz: {rel}");
                        }
                        let rel = rel.replace('\\', "/");
                        let segs: Vec<&str> = rel.split('/').collect();
                        let ani_path = pack_manager::resolve_inside(dir, &segs)?;
                        self.set_state_ani(kind, &ani_path.to_string_lossy(), &options_from(entry))?;
                    }
                    None if !self.state_ani(kind).is_empty() => {
                        self.set_state_ani(kind, "", &JObj::new())?;
                    }
                    None => {}
                }
                Ok(())
            })();
            if let Err(e) = r {
                config::log_error(&format!("Paket animasyonu uygulanamadı ({kind}): {e}"));
            }
        }
        if let Some(f) = meta.obj("global").and_then(|g| g.get("followMs")).and_then(Value::as_f64) {
            let mut o = JObj::new();
            o.insert("followMs".into(), json::num(f));
            self.set_global_settings(&o);
        }
    }

    /// `pack_manager::apply_pack_instant` / `apply_pack_from_buffer` / zamanlayıcı sonucu için
    /// kısayol: animasyonlu paketse `.ani` atamalarını uygular.
    pub fn apply_result(&self, r: &ApplyResult) {
        if r.animated {
            self.apply_pack_anim(&r.dir, r.meta.as_ref());
        }
    }

    /// Açılışta: motoru kayıtlı animasyonlarla başlat ve PNG'leri overlay durumuna göre eşitle.
    pub fn init_from_config(&self) {
        // Güvenlik ağı: .ani dosyası artık yoksa (silinmiş, taşınmış, eski sürümün geçici paket
        // klasörü...) atamayı kaldır ve statik PNG'yi geri yükle; yoksa Roblox'ta boş imleç kalır.
        for kind in STATES {
            let ani = self.state_ani(kind);
            if ani.is_empty() || Path::new(&ani).is_file() {
                continue;
            }
            config::log_error(&format!("Animasyon dosyası bulunamadı, atama kaldırıldı ({kind}): {ani}"));
            if let Err(e) = self.set_state_ani(kind, "", &JObj::new()) {
                config::log_error(&format!("Eksik animasyon temizlenemedi ({kind}): {e}"));
            }
        }
        for kind in STATES {
            let s = self.state_cfg(kind);
            if s.str_or("ani", "").is_empty() {
                continue;
            }
            if let Err(e) = self.load_into_engine(kind, &s) {
                config::log_error(&format!("Animasyon yüklenemedi ({kind}): {e}"));
            }
        }

        let log = |kind: &str, r: Result<()>| {
            if let Err(e) = r {
                config::log_error(&format!("PNG geri yüklenemedi ({kind}): {e}"));
            }
        };
        // Güvenlik ağı: yedeği olup artık .ani atanmamış durumları geri yükle.
        for kind in STATES {
            if self.state_ani(kind).is_empty() && self.backup_path(kind).is_file() {
                log(kind, self.restore_static_png(kind, false));
            }
        }

        if self.enabled() {
            self.upgrade_blank_markers();
        } else {
            for kind in STATES {
                if !self.state_ani(kind).is_empty() && self.backup_path(kind).is_file() {
                    log(kind, self.restore_static_png(kind, true));
                }
            }
        }
    }

    pub fn shutdown(&self) {
        self.engine.shutdown();
    }
}

fn read_cfg(path: &Path) -> JObj {
    let raw = fs::read(path)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|t| json::parse_object(&t))
        .unwrap_or_default();
    let mut cfg = JObj::new();
    for s in STATES {
        let raw_state = raw.obj(s).cloned().unwrap_or_default();
        let mut st = default_state();
        st.merge(&raw_state);
        // Eski sürümde centerAuto yoksa ve elle hotspot verilmişse, elle seçimi koru.
        if !raw_state.contains_key("centerAuto")
            && (raw_state.num_or("hotspotX", -1.0) >= 0.0 || raw_state.num_or("hotspotY", -1.0) >= 0.0)
        {
            st.insert("centerAuto".into(), false.into());
        }
        cfg.insert(s.into(), Value::Object(st));
    }
    let mut global = JObj::new();
    global.insert("followMs".into(), json::num(8.0));
    global.insert("enabled".into(), false.into());
    if let Some(g) = raw.obj("__global") {
        global.merge(g);
    }
    cfg.insert("__global".into(), Value::Object(global));
    cfg
}

/// PNG, `size`×`size` ve tüm (RGBA) baytları `marker` ise başka bir sıkıştırıcıyla üretilmiş
/// aynı boş+marker PNG'dir.
fn is_blank_with_marker(png_bytes: &[u8], size: u32, marker: u8) -> bool {
    let mut dec = png::Decoder::new(std::io::Cursor::new(png_bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA);
    let Ok(mut reader) = dec.read_info() else { return false };
    let info = reader.info();
    if info.width != size || info.height != size {
        return false;
    }
    let Some(len) = reader.output_buffer_size() else { return false };
    let mut buf = vec![0u8; len];
    let Ok(frame) = reader.next_frame(&mut buf) else { return false };
    if frame.color_type != png::ColorType::Rgba {
        return false;
    }
    buf[..frame.buffer_size()].iter().all(|&b| b == marker)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_marker_png_detected() {
        for m in [0u8, 3, 5] {
            let p = pngzip::make_transparent_png(64, 64, m as i32);
            assert!(is_blank_with_marker(&p, 64, m), "marker {m}");
            assert!(!is_blank_with_marker(&p, 32, m));
        }
        let p = pngzip::make_transparent_png(64, 64, 3);
        assert!(!is_blank_with_marker(&p, 64, 5));
    }

    #[test]
    fn cfg_defaults_and_legacy_hotspot() {
        let dir = std::env::temp_dir().join(format!("rbxcs-anim-cfg-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("config.json");
        fs::write(&p, r#"{"arrow":{"ani":"x.ani","hotspotX":4},"__global":{"enabled":true}}"#).unwrap();
        let c = read_cfg(&p);
        let arrow = c.obj("arrow").unwrap();
        assert_eq!(arrow.get("centerAuto"), Some(&Value::Bool(false)));
        assert_eq!(c.obj("click").unwrap().get("centerAuto"), Some(&Value::Bool(true)));
        assert!(c.obj("__global").unwrap().truthy("enabled"));
        assert_eq!(c.obj("__global").unwrap().num_or("followMs", 0.0), 8.0);
        let text = json::stringify_obj(&c);
        assert!(text.contains("\"scale\": 1,") && text.contains("\"hotspotY\": -1"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fps_clamp_matches_csharp_rounding() {
        assert_eq!(clamp_fps(Some(&json::num(2.5))), 2);
        assert_eq!(clamp_fps(Some(&json::num(3.5))), 4);
        assert_eq!(clamp_fps(Some(&json::num(999.0))), MAX_FPS);
        assert_eq!(clamp_fps(Some(&Value::String("12".into()))), 12);
    }
}
