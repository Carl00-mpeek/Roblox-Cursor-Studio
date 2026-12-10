//! Paket yönetimi: listeleme, kaydetme, uygulama, silme, dışa/içe aktarma, paket meta verisi
//! ve zamanlı paket değiştirici. Roblox'a yazma `cursor_manager::with_apply_lock` kilidini kullanır.
//!
//! C# sürümünde `AnimController` doğrudan çağrılıyordu; çekirdeği arayüzden bağımsız tutmak
//! için burada animasyon tarafı çağırana bırakılır:
//! - `save_anim_pack_as` animasyon anlık görüntüsünü parametre olarak alır,
//! - `apply_pack_instant` sonucu `animated == true` ise çağıran `.ani` atamalarını uygular
//!   (kilit bırakıldıktan SONRA — kilit içinde yapılırsa kilitlenme olur).

use crate::config::{self, log_error, paths};
use crate::cursor_manager::{self, with_apply_lock};
use crate::detector::{self, KINDS, TARGETS};
use crate::json::{self, JObj, JObjExt};
use crate::pack_format;
use crate::{bail, Result};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::Duration;

const FAST_APPLY_DELAYS: [u64; 4] = [0, 20, 45, 80];
const MAX_PACK_FILE_BYTES: u64 = 24 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct PackInfo {
    pub name: String,
    pub dir: PathBuf,
    /// tür → PNG yolu
    pub thumbs: BTreeMap<String, PathBuf>,
    /// tür → .ani yolu (animasyonlu paketlerde önizleme bunlardan yapılır)
    pub anis: BTreeMap<String, PathBuf>,
    pub animated: bool,
    pub favorite: bool,
    pub tags: Vec<String>,
}

impl PackInfo {
    pub fn count(&self) -> usize {
        self.thumbs.len()
    }
}

#[derive(Debug, Clone)]
pub struct ApplyResult {
    pub name: String,
    pub count: usize,
    pub version: String,
    pub animated: bool,
    /// Animasyonlu paketin klasörü ve meta verisi (çağıran `.ani` atamalarını uygular).
    pub dir: PathBuf,
    pub meta: Option<JObj>,
}

#[derive(Debug, Clone)]
pub struct ImportResult {
    pub name: String,
    pub count: usize,
    pub animated: bool,
}

// ---------- Güvenli yollar ----------
/// `..` ve `.` bileşenlerini sözdizimsel olarak çözer (C# `Path.GetFullPath` gibi; diske bakmaz).
fn normalize(p: &Path) -> PathBuf {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Bir yolu `base_dir` içinde çözer; dışarı çıkmaya çalışan her şeyi reddeder.
pub fn resolve_inside(base_dir: &Path, segments: &[&str]) -> Result<PathBuf> {
    let root = normalize(base_dir);
    let mut t = root.clone();
    for s in segments {
        // Mutlak bir parça (C:\..., \x) Path.Combine'da olduğu gibi kökü değiştirir → reddedilir.
        t.push(s);
    }
    let target = normalize(&t);
    let r = root.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    let tl = target.to_string_lossy().to_lowercase();
    let sep = std::path::MAIN_SEPARATOR;
    if !tl.starts_with(&format!("{r}{sep}")) || tl.len() <= r.len() + 1 {
        bail!("Geçersiz dosya yolu: paket klasörünün dışına çıkılamaz.");
    }
    Ok(target)
}

/// Paket adını güvenli bir paket klasörü yoluna çevirir.
pub fn pack_dir(name: &str) -> Result<PathBuf> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['\\', '/', '\0']) {
        bail!("Geçersiz paket adı.");
    }
    resolve_inside(&paths().packs, &[name])
}

fn meta_path(dir: &Path) -> PathBuf {
    dir.join("pack-meta.json")
}

pub fn read_meta(dir: &Path) -> Option<JObj> {
    fs::read_to_string(meta_path(dir)).ok().and_then(|t| json::parse_object(&t))
}

fn write_meta(dir: &Path, meta: &JObj) -> Result<()> {
    fs::write(meta_path(dir), json::stringify_obj(meta))?;
    Ok(())
}

/// pack-meta.json'a kısmi güncelleme (favori, etiketler...). Yeni (favori, etiketler) döner.
pub fn update_meta(name: &str, partial: &JObj) -> Result<(bool, Vec<String>)> {
    let dir = pack_dir(name)?;
    if !dir.is_dir() {
        bail!("Paket bulunamadı.");
    }
    let mut next = read_meta(&dir).unwrap_or_default();
    next.merge(partial);
    write_meta(&dir, &next)?;
    Ok((next.truthy("favorite"), json::string_list(next.get("tags"))))
}

pub fn list_packs() -> Vec<PackInfo> {
    let mut list = Vec::new();
    let Ok(rd) = fs::read_dir(&paths().packs) else { return list };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for dir in dirs {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if name.starts_with(TRASH_PREFIX) {
            let _ = remove_tree(&dir);
            continue;
        }
        if name.starts_with("__tmp_apply__") || name.starts_with('.') {
            continue;
        }
        // Silinirken kilitli kalmış boş klasör paket değildir; temizlemeyi dene.
        if has_no_files(&dir) {
            let _ = remove_tree(&dir);
            continue;
        }
        let mut info = PackInfo { name, dir: dir.clone(), ..Default::default() };
        for (kind, file) in TARGETS {
            let p = dir.join(file);
            if p.is_file() {
                info.thumbs.insert(kind.into(), p);
            }
        }
        if let Some(meta) = read_meta(&dir) {
            info.animated = meta.truthy("animated");
            info.favorite = meta.truthy("favorite");
            info.tags = json::string_list(meta.get("tags"));
            if let Some(Value::Object(anim)) = meta.get("anim") {
                for kind in KINDS {
                    let rel = anim.get(kind).and_then(|v| v.get("ani")).and_then(Value::as_str).unwrap_or("");
                    let parts: Vec<&str> = rel.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
                    if parts.is_empty() {
                        continue;
                    }
                    if let Ok(p) = resolve_inside(&dir, &parts) {
                        if p.is_file() {
                            info.anis.insert(kind.to_string(), p);
                        }
                    }
                }
            }
        }
        list.push(info);
    }
    list
}

fn replace_chars(s: &str, bad: impl Fn(char) -> bool) -> String {
    s.chars().map(|c| if bad(c) { '_' } else { c }).collect()
}

fn is_path_char(c: char) -> bool {
    matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
}

/// Kullanıcının yazdığı paket adını klasör adına çevirir. `.`/`..` (paket klasörünün kendisi ya da
/// üst klasörü), Windows'un sessizce kırptığı sondaki nokta/boşluklar, kontrol karakterleri ve
/// ayrılmış adlar (CON, NUL, COM1...) reddedilir; aksi halde kaydetme var olan bir klasörü silebilir.
fn safe_pack_name(name: &str) -> Result<String> {
    let safe = replace_chars(name, |c| is_path_char(c) || (c as u32) < 0x20);
    let safe = safe.trim().trim_end_matches(['.', ' ']).to_owned();
    if safe.is_empty() || safe.chars().all(|c| c == '.') {
        bail!("Geçersiz paket adı.");
    }
    if safe.encode_utf16().count() > 100 {
        bail!("Paket adı çok uzun (en fazla 100 karakter).");
    }
    let stem = safe.split('.').next().unwrap_or("").trim_end();
    if pack_format::is_reserved_win_name(stem) {
        bail!("Bu ad Windows tarafından ayrılmış; başka bir paket adı seçin.");
    }
    if safe.starts_with("__tmp_apply__") || safe.starts_with('.') {
        bail!("Geçersiz paket adı.");
    }
    Ok(safe)
}

fn find_roblox_cursor_sources() -> BTreeMap<&'static str, PathBuf> {
    for info in detector::roblox_dirs() {
        let files: BTreeMap<_, _> = KINDS
            .iter()
            .filter_map(|k| detector::cursor_path(&info, k).filter(|p| p.is_file()).map(|p| (*k, p)))
            .collect();
        if !files.is_empty() {
            return files;
        }
    }
    BTreeMap::new()
}

fn unique_suffix() -> String {
    format!("{}-{}", std::process::id(), chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0))
}

fn copy_sources_to_pack(name: &str, resolver: impl Fn(&str, &str) -> Option<PathBuf>) -> Result<String> {
    let safe = safe_pack_name(name)?;
    // Hedef her zaman paket klasörünün İÇİNDE olmalı (aşağıda remove_dir_all çağrılıyor).
    let dst = resolve_inside(&paths().packs, &[&safe])?;
    let temp = resolve_inside(&paths().packs, &[&format!(".{safe}.tmp-{}", unique_suffix())])?;
    let run = || -> Result<String> {
        fs::create_dir_all(&temp)?;
        let mut copied = 0;
        for (kind, file) in TARGETS {
            let Some(src) = resolver(kind, file).filter(|p| p.is_file()) else { continue };
            fs::copy(&src, temp.join(file))?;
            copied += 1;
        }
        if copied == 0 {
            bail!("Kaydedilecek cursor bulunamadı. Önce cursor seçin veya Roblox cursorlarının bulunduğundan emin olun.");
        }
        if dst.is_dir() {
            if let Err(e) = remove_dir_retry(&dst, &[0, 40, 80, 150, 250, 400]) {
                bail!("Eski paket silinemedi: {e}");
            }
        }
        fs::rename(&temp, &dst)?;
        config::set_key("lastPack", safe.clone().into());
        Ok(safe.clone())
    };
    let r = run();
    if r.is_err() && temp.is_dir() {
        let _ = fs::remove_dir_all(&temp);
    }
    r
}

/// Öncelik: uygulamada seçilmiş (CURRENT) → Roblox'taki aktif → gömülü varsayılan.
fn preferred_source(kind: &str, file: &str, active: &BTreeMap<&str, PathBuf>) -> Option<PathBuf> {
    let current = paths().current.join(file);
    if current.is_file() {
        return Some(current);
    }
    if let Some(a) = active.get(kind).filter(|p| p.is_file()) {
        return Some(a.clone());
    }
    Some(paths().bundled_originals.join(file)).filter(|p| p.is_file())
}

pub fn save_pack_as(name: &str, selected_kinds: &[String]) -> Result<String> {
    let active = find_roblox_cursor_sources();
    let sel: HashSet<&str> = if selected_kinds.is_empty() {
        KINDS.into_iter().collect()
    } else {
        selected_kinds.iter().map(String::as_str).collect()
    };
    copy_sources_to_pack(name, |kind, file| if sel.contains(kind) { preferred_source(kind, file, &active) } else { None })
}

pub fn save_active_cursors_as_pack(name: &str) -> Result<String> {
    let active = find_roblox_cursor_sources();
    if active.is_empty() {
        bail!("Roblox cursor dosyaları bulunamadı. Önce Roblox'u açıp cursorların oluştuğundan emin olun.");
    }
    copy_sources_to_pack(name, |kind, _| active.get(kind).cloned())
}

/// Animasyonlu paket kaydeder. `snapshot`: `{ "anim": { tür: { "ani": <mutlak yol>, ... } }, "global": {...} }`
/// (C# `AnimController.SnapshotForPack` çıktısı).
pub fn save_anim_pack_as(name: &str, snapshot: &JObj) -> Result<String> {
    let Some(anim) = snapshot.obj("anim").filter(|a| !a.is_empty()) else {
        bail!("Seçilen durumlar için atanmış bir .ani animasyonu bulunamadı.");
    };
    let active = find_roblox_cursor_sources();
    let kinds: HashSet<&str> = anim.keys().map(String::as_str).collect();
    let saved = copy_sources_to_pack(name, |kind, file| if kinds.contains(kind) { preferred_source(kind, file, &active) } else { None })?;

    let dir = paths().packs.join(&saved);
    let anim_dir = dir.join("anim");
    fs::create_dir_all(&anim_dir)?;
    let existing = read_meta(&dir).unwrap_or_default();
    let mut out_anim = JObj::new();
    for (kind, v) in anim {
        let Some(entry) = v.as_object() else { continue };
        let mut entry = entry.clone();
        let src = PathBuf::from(entry.str_or("ani", ""));
        let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_else(|| ".ani".into());
        let rel = format!("{kind}{ext}");
        fs::copy(&src, anim_dir.join(&rel))?;
        entry.insert("ani".into(), format!("anim/{rel}").into());
        out_anim.insert(kind.clone(), Value::Object(entry));
    }
    let mut meta = JObj::new();
    meta.insert("animated".into(), true.into());
    meta.insert("anim".into(), Value::Object(out_anim));
    meta.insert("global".into(), snapshot.get("global").cloned().unwrap_or(Value::Null));
    meta.insert("favorite".into(), existing.truthy("favorite").into());
    meta.insert(
        "tags".into(),
        existing.get("tags").filter(|t| t.is_array()).cloned().unwrap_or_else(|| Value::Array(vec![])),
    );
    write_meta(&dir, &meta)?;
    Ok(saved)
}

/// Hızlı paket uygulama: doğrudan aktif Roblox sürümüne yazar; kilit varsa kısa aralıklarla
/// tekrar dener. CURRENT de güncellenir ki otomatik onarım paketi ezmesin.
pub fn apply_pack_instant(name: &str, keep_as_last_pack: bool) -> Result<ApplyResult> {
    let dir = pack_dir(name)?;
    if !dir.is_dir() {
        bail!("Paket bulunamadı.");
    }
    let Some(active) = detector::current() else { bail!("Roblox imleç klasörü bulunamadı.") };
    cursor_manager::backup_if_needed()?;

    let mut pending = Vec::new();
    for (kind, file) in TARGETS {
        let src = dir.join(file);
        if !src.is_file() {
            continue;
        }
        if !cursor_manager::validate_file(kind, &src) {
            let s = detector::canvas_size(kind);
            bail!("{file} geçersiz veya {s}x{s} PNG değil.");
        }
        pending.push((file, src, detector::cursor_path(&active, kind).expect("geçerli tür")));
    }
    if pending.is_empty() {
        bail!("Paketin içinde uygulanabilir cursor bulunamadı.");
    }

    with_apply_lock(|| {
        for (file, src, dst) in &pending {
            let mut last = None;
            for delay in FAST_APPLY_DELAYS {
                if delay > 0 {
                    sleep(Duration::from_millis(delay));
                }
                let r = dst
                    .parent()
                    .map(fs::create_dir_all)
                    .transpose()
                    .and_then(|_| fs::copy(src, dst));
                match r {
                    Ok(_) => {
                        last = None;
                        break;
                    }
                    Err(e) => last = Some(e),
                }
            }
            if let Some(e) = last {
                return Err(e.into());
            }
            let _ = fs::copy(src, paths().current.join(file));
        }
        config::with(|c| {
            if keep_as_last_pack {
                c.insert("lastPack".into(), name.into());
            }
            c.insert("lastKnownVersion".into(), active.version.clone().into());
        });
        config::save();
        let meta = read_meta(&dir);
        Ok(ApplyResult {
            name: name.to_owned(),
            count: pending.len(),
            version: active.version.clone(),
            animated: meta.as_ref().map(|m| m.truthy("animated")).unwrap_or(false),
            dir: dir.clone(),
            meta,
        })
    })
}

/// Kaydedilmeden uygulanan animasyonlu paketin `.ani` dosyalarının kalıcı yeri
/// (`<veri>/anim/external-pack`). Animasyon yapılandırması bu dosyaların mutlak yolunu sakladığı
/// için geçici paket klasöründe bırakılamazlar: klasör silinince uygulama yeniden açıldığında
/// animasyon yüklenemez ve Roblox'ta boş (görünmez) imleç kalırdı.
pub fn external_anim_dir() -> PathBuf {
    paths().base.join("anim").join("external-pack")
}

/// Geçici paketin `anim/*.ani` dosyalarını ve pack-meta.json'unu `external_anim_dir()` altına
/// taşır (eskisinin yerine). Yeni klasörü döndürür.
fn persist_external_anim(src_dir: &Path) -> Result<PathBuf> {
    let dst = external_anim_dir();
    let parent = dst.parent().expect("anim klasörü");
    let staging = parent.join(format!(".external-pack.tmp-{}", unique_suffix()));
    let run = || -> Result<()> {
        fs::create_dir_all(staging.join("anim"))?;
        for e in fs::read_dir(src_dir.join("anim"))?.flatten() {
            let p = e.path();
            let is_ani = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ani"));
            if p.is_file() && is_ani {
                if let Some(f) = p.file_name() {
                    fs::copy(&p, staging.join("anim").join(f))?;
                }
            }
        }
        if meta_path(src_dir).is_file() {
            fs::copy(meta_path(src_dir), meta_path(&staging))?;
        }
        if dst.is_dir() {
            remove_dir_retry(&dst, &[0, 40, 80, 150, 250, 400])?;
        }
        fs::rename(&staging, &dst)?;
        Ok(())
    };
    let r = run();
    if staging.is_dir() {
        let _ = fs::remove_dir_all(&staging);
    }
    r.map(|_| dst)
}

/// `.rbxcursor` içeriğini kalıcı paket olarak kaydetmeden Roblox'a uygular. Paket animasyonluysa
/// `.ani` dosyaları önce kalıcı bir klasöre (`external_anim_dir`) kopyalanır, sonra `apply_anim`
/// o klasörü gösteren sonuçla çağrılır.
pub fn apply_pack_from_buffer(
    buf: &[u8],
    suggested_name: &str,
    apply_anim: impl FnOnce(&ApplyResult) -> Result<()>,
) -> Result<ApplyResult> {
    let temp_base = format!("__tmp_apply__{}", chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0));
    let imported = import_pack_from_buffer(buf, &temp_base)?;
    let r = apply_pack_instant(&imported.name, false).and_then(|mut res| {
        if res.animated {
            res.dir = persist_external_anim(&res.dir)?;
            apply_anim(&res)?;
        }
        Ok(res)
    });
    let _ = delete_pack(&imported.name);
    let mut res = r?;
    res.name = if suggested_name.is_empty() { "Paket".into() } else { suggested_name.into() };
    Ok(res)
}

pub fn apply_pack_to_current(name: &str) -> Result<usize> {
    let dir = pack_dir(name)?;
    if !dir.is_dir() {
        bail!("Paket bulunamadı.");
    }
    let mut count = 0;
    for (_, file) in TARGETS {
        let src = dir.join(file);
        if src.is_file() {
            fs::copy(&src, paths().current.join(file))?;
            count += 1;
        }
    }
    Ok(count)
}

/// Silinen paketlerin taşındığı gizli klasörlerin ön eki (`list_packs` bunları atlar ve temizler).
const TRASH_PREFIX: &str = ".deleted-";

/// Meşgul hataları — 5: erişim engellendi (silinmeyi bekleyen dosya), 32: başka işlem kullanıyor,
/// 145: klasör boş değil (içindekiler henüz tam silinmedi).
fn is_busy(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32 | 145))
}

/// Klasörü içeriğiyle siler: dosyalar `remove_file`, klasörler `remove_dir` (DeleteFileW /
/// RemoveDirectoryW) ile. `fs::remove_dir_all` Windows'ta klasörü kendi bayraklarıyla açtığı için
/// uygulanmış paketin klasöründe os error 32 verip boş klasörü geride bırakıyordu; klasik yol
/// aynı durumda sorunsuz siliyor.
fn remove_tree(dir: &Path) -> std::io::Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        if e.file_type()?.is_dir() {
            remove_tree(&p)?;
        } else {
            if let Ok(m) = fs::metadata(&p) {
                let mut perm = m.permissions();
                if perm.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    perm.set_readonly(false);
                    let _ = fs::set_permissions(&p, perm);
                }
            }
            match fs::remove_file(&p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
    }
    fs::remove_dir(dir)
}

/// Klasörü siler; meşgul hatalarında verilen aralıklarla yeniden dener.
fn remove_dir_retry(dir: &Path, delays: &[u64]) -> std::io::Result<()> {
    let mut last = Ok(());
    for &delay in delays {
        if delay > 0 {
            sleep(Duration::from_millis(delay));
        }
        match remove_tree(dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) if is_busy(&e) => last = Err(e),
            Err(e) => return Err(e),
        }
    }
    last
}

/// Klasörde (alt klasörler dahil) hiç dosya kalmadı mı?
fn has_no_files(dir: &Path) -> bool {
    let Ok(rd) = fs::read_dir(dir) else { return true };
    rd.flatten().all(|e| e.path().is_dir() && has_no_files(&e.path()))
}

/// Arka planda, klasörü tutan işlem bırakana kadar silmeyi dener (yaklaşık 30 sn).
fn remove_later(dir: PathBuf) {
    thread::spawn(move || {
        let _ = remove_dir_retry(&dir, &[500, 1000, 2000, 3000, 5000, 8000, 10000]);
    });
}

/// Paketi siler. Uygulanmış paketin klasörü silme anında bir süre başka bir işlem tarafından açık
/// tutulabiliyor (os error 32): dosyalar siliniyor ama boş klasör kalıyordu. Bu yüzden klasör önce
/// gizli bir çöp adına taşınıp silinir; yine de kilitli kalan boş klasör listede görünmez, arka
/// planda (ya da bir sonraki listelemede) temizlenir.
pub fn delete_pack(name: &str) -> Result<()> {
    let dir = pack_dir(name)?;
    if dir.exists() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let trash = paths().packs.join(format!("{TRASH_PREFIX}{stamp}"));
        let mut moved = false;
        for delay in [0u64, 50, 150, 300] {
            if delay > 0 {
                sleep(Duration::from_millis(delay));
            }
            match fs::rename(&dir, &trash) {
                Ok(()) => {
                    moved = true;
                    break;
                }
                Err(e) if is_busy(&e) => {}
                Err(_) => break,
            }
        }
        let target = if moved { trash } else { dir };
        match remove_dir_retry(&target, &[0, 40, 80, 150, 250, 400]) {
            Ok(()) => {}
            // Dosyalar gitti, yalnızca kilitli boş klasör kaldı: paket fiilen silindi.
            Err(e) if is_busy(&e) && has_no_files(&target) => remove_later(target),
            Err(e) => return Err(e.into()),
        }
    }
    if config::get_str("lastPack") == name {
        config::set_key("lastPack", "".into());
    }
    Ok(())
}

// ---------- Dışa / içe aktarma ----------
fn unique_pack_name(base_name: &str) -> String {
    let safe = replace_chars(base_name, |c| is_path_char(c) || (c as u32) < 0x20);
    let mut safe = safe.trim().trim_end_matches(['.', ' ']).to_owned();
    if safe.encode_utf16().count() > 100 {
        safe = safe.chars().scan(0, |n, c| { *n += c.len_utf16(); (*n <= 100).then_some(c) }).collect();
    }
    if safe.is_empty() || safe.chars().all(|c| c == '.') {
        safe = "Paket".into();
    }
    let stem = safe.split('.').next().unwrap_or("");
    if pack_format::is_reserved_win_name(stem) {
        safe = format!("_{safe}");
    }
    let mut name = safe.clone();
    let mut counter = 2;
    while paths().packs.join(&name).exists() {
        name = format!("{safe} ({counter})");
        counter += 1;
    }
    name
}

pub fn build_pack_zip(name: &str) -> Result<Vec<u8>> {
    let dir = pack_dir(name)?;
    if !dir.is_dir() {
        bail!("Paket bulunamadı: {name}");
    }
    let mut cursor_files = Vec::new();
    for (_, file) in TARGETS {
        let p = dir.join(file);
        if p.is_file() {
            cursor_files.push((file.to_owned(), fs::read(&p)?));
        }
    }
    if cursor_files.is_empty() {
        bail!("Paketin içinde dışa aktarılacak imleç yok: {name}");
    }
    let mut meta_buffer = None;
    let mut ani_entries = Vec::new();
    if let Some(meta) = read_meta(&dir).filter(|m| m.truthy("animated")) {
        if let Some(anim) = meta.obj("anim") {
            for entry in anim.values().filter_map(Value::as_object) {
                let rel = entry.str_or("ani", "");
                let parts: Vec<&str> = rel.split('/').collect();
                let Ok(abs) = resolve_inside(&dir, &parts) else { continue };
                if abs.is_file() {
                    ani_entries.push((rel.to_owned(), fs::read(&abs)?));
                }
            }
        }
        meta_buffer = Some(fs::read(meta_path(&dir))?);
    }
    pack_format::serialize(name, &cursor_files, meta_buffer.as_deref(), &ani_entries)
}

pub fn export_pack_to(name: &str, file_path: &Path) -> Result<()> {
    fs::write(file_path, build_pack_zip(name)?)?;
    Ok(())
}

/// (dışa aktarılanlar, (ad, hata) listesi)
pub fn export_packs_bulk(names: &[String], out_dir: &Path) -> (Vec<String>, Vec<(String, String)>) {
    let mut exported = Vec::new();
    let mut failed = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    for name in names {
        let mut safe_base = replace_chars(name, is_path_char).trim().to_owned();
        if safe_base.is_empty() {
            safe_base = "Paket".into();
        }
        let mut file_name = format!("{safe_base}.rbxcursor");
        let mut n = 2;
        while used.contains(&file_name.to_lowercase()) || out_dir.join(&file_name).exists() {
            file_name = format!("{safe_base} ({n}).rbxcursor");
            n += 1;
        }
        used.insert(file_name.to_lowercase());
        match export_pack_to(name, &out_dir.join(&file_name)) {
            Ok(()) => exported.push(name.clone()),
            Err(e) => failed.push((name.clone(), e.0)),
        }
    }
    (exported, failed)
}

/// Paket dosyasını belleğe okumadan önce uzantı ve boyut kontrolü yapar.
pub fn read_pack_file(file_path: &Path) -> Result<Vec<u8>> {
    let ext = file_path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext != "rbxcursor" && ext != "zip" {
        bail!("Yalnızca .rbxcursor veya .zip paket dosyaları içe aktarılabilir.");
    }
    let md = match fs::metadata(file_path) {
        Ok(m) if m.is_file() => m,
        _ => bail!("Geçersiz dosya."),
    };
    if md.len() > MAX_PACK_FILE_BYTES {
        bail!("Paket dosyası çok büyük (en fazla 24 MB).");
    }
    Ok(fs::read(file_path)?)
}

pub fn import_pack_from_buffer(buf: &[u8], suggested_name: &str) -> Result<ImportResult> {
    let pack = pack_format::deserialize(buf)?;
    if pack.file_map.is_empty() {
        bail!("Dosyada geçerli bir imleç PNG'si bulunamadı (yalnızca doğrulanmış PNG kabul edilir).");
    }
    for (kind, data) in &pack.file_map {
        if let Err(reason) = cursor_manager::validate_png(kind, data) {
            bail!("Paketteki {} geçersiz: {reason}", detector::target_file(kind).unwrap_or("?"));
        }
    }
    let base = pack
        .manifest_name
        .clone()
        .unwrap_or_else(|| if suggested_name.is_empty() { "İçe Aktarılan Paket".into() } else { suggested_name.into() });
    let name = unique_pack_name(&base);
    let dir = resolve_inside(&paths().packs, &[&name])?;
    fs::create_dir_all(&dir)?;
    for (kind, data) in &pack.file_map {
        fs::write(dir.join(detector::target_file(kind).expect("geçerli tür")), data)?;
    }
    let mut animated = false;
    if let Some(meta) = pack.meta.as_ref().filter(|_| !pack.anim_files.is_empty()) {
        fs::create_dir_all(dir.join("anim"))?;
        for (rel, data) in &pack.anim_files {
            let parts: Vec<&str> = rel.split('/').collect();
            fs::write(resolve_inside(&dir, &parts)?, data)?;
        }
        write_meta(&dir, meta)?;
        animated = true;
    }
    Ok(ImportResult { name, count: pack.file_map.len(), animated })
}

pub fn import_pack_from_path(file_path: &Path) -> Result<ImportResult> {
    let stem = file_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    import_pack_from_buffer(&read_pack_file(file_path)?, &stem)
}

pub fn import_packs_from_paths(paths_in: &[PathBuf]) -> (Vec<ImportResult>, Vec<(PathBuf, String)>) {
    let mut imported = Vec::new();
    let mut failed = Vec::new();
    for p in paths_in {
        if !p.is_file() {
            failed.push((p.clone(), "Dosya bulunamadı.".into()));
            continue;
        }
        match import_pack_from_path(p) {
            Ok(r) => imported.push(r),
            Err(e) => failed.push((p.clone(), e.0)),
        }
    }
    (imported, failed)
}

// ---------- Zamanlı / rastgele paket değiştirici ----------
pub type AppliedCallback = Arc<dyn Fn(&ApplyResult) + Send + Sync>;

struct SchedulerState {
    stop: Arc<AtomicBool>,
}

static SCHEDULER: Mutex<Option<SchedulerState>> = Mutex::new(None);

fn scheduler_candidates() -> Vec<String> {
    let all: Vec<String> = list_packs().into_iter().map(|p| p.name).collect();
    let chosen: Vec<String> = config::with(|c| json::string_list(c.get("schedulerPacks")))
        .into_iter()
        .filter(|n| all.contains(n))
        .collect();
    if chosen.is_empty() { all } else { chosen }
}

pub fn scheduler_stop() {
    if let Some(s) = SCHEDULER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        s.stop.store(true, Ordering::SeqCst);
    }
}

/// Config'e göre zamanlayıcıyı (yeniden) başlatır. `on_applied` her uygulamadan sonra çağrılır
/// (animasyonlu paketlerin `.ani` atamaları ve arayüz yenilemesi için).
pub fn scheduler_start(on_applied: AppliedCallback) {
    scheduler_stop();
    let (enabled, minutes) = config::with(|c| (c.truthy("schedulerEnabled"), c.num_or("schedulerIntervalMin", 30.0)));
    if !enabled {
        return;
    }
    let period = Duration::from_secs_f64(minutes.max(1.0) * 60.0);
    let stop = Arc::new(AtomicBool::new(false));
    *SCHEDULER.lock().unwrap_or_else(|e| e.into_inner()) = Some(SchedulerState { stop: stop.clone() });

    thread::Builder::new()
        .name("pack-scheduler".into())
        .spawn(move || {
            let mut seq_index = 0usize;
            loop {
                // Durdurma isteğine hızlı yanıt vermek için kısa adımlarla bekle.
                let mut waited = Duration::ZERO;
                while waited < period {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let step = Duration::from_millis(500).min(period - waited);
                    sleep(step);
                    waited += step;
                }
                let list = scheduler_candidates();
                if list.is_empty() {
                    continue;
                }
                let name = if config::get_str("schedulerMode") == "sequential" {
                    seq_index %= list.len();
                    let n = list[seq_index].clone();
                    seq_index += 1;
                    n
                } else {
                    list[fastrand::usize(..list.len())].clone()
                };
                match apply_pack_instant(&name, true) {
                    Ok(r) => on_applied(&r),
                    Err(e) => log_error(&e.0),
                }
            }
        })
        .expect("iş parçacığı başlatılamadı");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_names_cannot_escape_or_alias() {
        for bad in ["", " ", ".", "..", " .. ", "...", "CON", "nul.txt", "com1", ".gizli", "__tmp_apply__1"] {
            assert!(safe_pack_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(safe_pack_name("abc. ").unwrap(), "abc");
        assert_eq!(safe_pack_name("a/b").unwrap(), "a_b");
        assert_eq!(safe_pack_name("a/..").unwrap(), "a_");
        assert_eq!(safe_pack_name("x\u{1}y").unwrap(), "x_y");
        assert_eq!(safe_pack_name("Mavi Paket 2").unwrap(), "Mavi Paket 2");
        assert_eq!(safe_pack_name("console").unwrap(), "console");
    }

    #[test]
    fn resolve_inside_rejects_escape() {
        let base = std::env::temp_dir().join("rbxcs-ri");
        assert!(resolve_inside(&base, &["ok"]).is_ok());
        assert!(resolve_inside(&base, &["anim", "a.ani"]).is_ok());
        assert!(resolve_inside(&base, &[".."]).is_err());
        assert!(resolve_inside(&base, &["..", "x"]).is_err());
        assert!(resolve_inside(&base, &["a", "..", "..", "x"]).is_err());
        assert!(resolve_inside(&base, &["."]).is_err());
        #[cfg(windows)]
        assert!(resolve_inside(&base, &["C:\\Windows"]).is_err());
    }
}
