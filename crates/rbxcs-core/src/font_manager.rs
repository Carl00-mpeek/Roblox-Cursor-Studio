//! Roblox oyun içi font değiştirici.
//!
//! Roblox'un yazı tipleri `<sürüm>/content/fonts/families/*.json` dosyalarında tanımlıdır; her
//! ailenin "faces" listesindeki `assetId` bir font dosyasını gösterir
//! (`rbxasset://fonts/...`). Font uygulanırken seçilen dosya `content/fonts/` altına
//! `RBXCSCustomFont.<uzantı>` olarak kopyalanır ve (emoji aileleri hariç) tüm yüzlerin
//! `assetId`'si ona yönlendirilir. Orijinal JSON'lar sürüm başına yedeklenir; "Varsayılana dön"
//! bunları geri yazar. Roblox güncellenince (yeni sürüm klasörü) font otomatik yeniden uygulanır.
//!
//! Kullanıcının eklediği fontlar `%APPDATA%\RBXCursorStudio\fonts` kütüphanesinde tutulur.
//! Hepsi kullanıcı tarafından seçilen dosyalar olduğu için yapısal olarak doğrulanır
//! (sfnt başlığı, tablo dizini sınırları, `cmap`/`name` tabloları) ve boyutu sınırlanır.

use crate::config::{self, log_error, paths};
use crate::cursor_manager::with_apply_lock;
use crate::detector::{self, RobloxDir};
use crate::json::{self, JObj};
use crate::{bail, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_FONT_BYTES: u64 = 32 * 1024 * 1024;
pub const EXTENSIONS: [&str; 2] = ["ttf", "otf"];
const CUSTOM_STEM: &str = "RBXCSCustomFont";
/// Config anahtarları: etkin font (kütüphanedeki dosya adı) ve en son uygulandığı Roblox sürümü.
pub const CFG_FONT: &str = "robloxFont";
const CFG_FONT_VERSION: &str = "robloxFontVersion";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontInfo {
    /// Kütüphanedeki dosya adı (kimlik).
    pub file: String,
    pub path: PathBuf,
    /// Fontun kendi adı (`name` tablosu) ya da dosya adı.
    pub name: String,
}

pub fn library_dir() -> PathBuf {
    paths().base.join("fonts")
}

fn backup_root() -> PathBuf {
    paths().base.join("fonts-backup")
}

fn fonts_dir(d: &RobloxDir) -> PathBuf {
    d.version_dir.join("content").join("fonts")
}

fn families_dir(d: &RobloxDir) -> PathBuf {
    fonts_dir(d).join("families")
}

// ---------------------------------------------------------------- doğrulama

fn be16(b: &[u8], o: usize) -> Option<usize> {
    b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as usize)
}

fn be32(b: &[u8], o: usize) -> Option<usize> {
    b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

/// sfnt tablo dizini: (etiket, başlangıç, uzunluk). Tablolar dosya sınırları içinde olmalı.
fn tables(buf: &[u8]) -> Option<Vec<([u8; 4], usize, usize)>> {
    let tag = buf.get(0..4)?;
    if tag != [0, 1, 0, 0] && tag != b"OTTO" && tag != b"true" {
        return None;
    }
    let n = be16(buf, 4)?;
    if n == 0 || n > 512 {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let rec = 12 + i * 16;
        let t = buf.get(rec..rec + 4)?;
        let off = be32(buf, rec + 8)?;
        let len = be32(buf, rec + 12)?;
        if off.checked_add(len)? > buf.len() {
            return None;
        }
        out.push(([t[0], t[1], t[2], t[3]], off, len));
    }
    Some(out)
}

/// Yalnızca TrueType/OpenType tek fontlar (koleksiyon .ttc ve web fontları değil).
pub fn validate_font(buf: &[u8]) -> Result<()> {
    if buf.len() < 12 || buf.len() as u64 > MAX_FONT_BYTES {
        bail!("Font dosyası boş ya da çok büyük (en fazla 32 MB).");
    }
    let Some(t) = tables(buf) else { bail!("Geçerli bir TrueType/OpenType font değil.") };
    for need in [b"cmap", b"name", b"head"] {
        if !t.iter().any(|(tag, _, _)| tag == need) {
            bail!("Font dosyası eksik ya da bozuk ({} tablosu yok).", String::from_utf8_lossy(need));
        }
    }
    Ok(())
}

/// `name` tablosundan okunabilir font adı (tam ad, yoksa aile adı). Windows (UTF-16BE) ve
/// Mac Roman (ASCII) kayıtları okunur; İngilizce kayıt tercih edilir.
pub fn font_display_name(buf: &[u8]) -> Option<String> {
    let (_, start, len) = tables(buf)?.into_iter().find(|(tag, _, _)| tag == b"name")?;
    let t = buf.get(start..start + len)?;
    let count = be16(t, 2)?;
    let str_off = be16(t, 4)?;
    let mut best: Option<(u32, String)> = None;
    for i in 0..count.min(1024) {
        let r = 6 + i * 12;
        let (platform, lang, name_id) = (be16(t, r)?, be16(t, r + 4)?, be16(t, r + 6)?);
        let (slen, soff) = (be16(t, r + 8)?, be16(t, r + 10)?);
        if name_id != 4 && name_id != 1 {
            continue;
        }
        let Some(raw) = t.get(str_off + soff..str_off + soff + slen) else { continue };
        let s = match platform {
            0 | 3 => {
                let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
                String::from_utf16_lossy(&units)
            }
            1 => raw.iter().map(|&b| if b.is_ascii() { b as char } else { '?' }).collect(),
            _ => continue,
        };
        let s: String = s.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string();
        if s.is_empty() {
            continue;
        }
        // Puan: tam ad > aile adı, İngilizce > diğer.
        let english = (platform == 3 && lang == 0x409) || (platform == 1 && lang == 0);
        let score = u32::from(name_id == 4) * 2 + u32::from(english);
        if best.as_ref().is_none_or(|(b, _)| score > *b) {
            best = Some((score, s));
        }
    }
    best.map(|(_, s)| s.chars().take(64).collect())
}

fn ext_of(p: &Path) -> Option<String> {
    let e = p.extension()?.to_string_lossy().to_ascii_lowercase();
    EXTENSIONS.contains(&e.as_str()).then_some(e)
}

// ---------------------------------------------------------------- kütüphane

/// Dosya → (boyut, değişme zamanı, geçerliyse font adı). Kütüphane sayfası her yenilendiğinde
/// bütün fontları baştan okuyup doğrulamamak için; dosya değişince kayıt yenilenir.
type FontCache = HashMap<PathBuf, (u64, Option<std::time::SystemTime>, Option<String>)>;
static FONT_CACHE: Mutex<Option<FontCache>> = Mutex::new(None);

fn cached_font_name(path: &Path) -> Option<String> {
    let md = fs::metadata(path).ok()?;
    let key = (md.len(), md.modified().ok());
    let mut guard = FONT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    if let Some((len, mtime, name)) = cache.get(path) {
        if (*len, *mtime) == key {
            return name.clone();
        }
    }
    let name = fs::read(path).ok().filter(|b| validate_font(b).is_ok()).map(|buf| {
        font_display_name(&buf).unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned())
    });
    cache.insert(path.to_path_buf(), (key.0, key.1, name.clone()));
    name
}

pub fn list_fonts() -> Vec<FontInfo> {
    let Ok(rd) = fs::read_dir(library_dir()) else { return Vec::new() };
    let mut out: Vec<FontInfo> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && ext_of(p).is_some())
        .filter_map(|path| {
            let file = path.file_name()?.to_string_lossy().into_owned();
            let name = cached_font_name(&path)?;
            Some(FontInfo { file, path, name })
        })
        .collect();
    out.sort_by_key(|f| f.name.to_lowercase());
    out
}

fn sanitize_stem(stem: &str) -> String {
    let s: String = stem.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(60).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "font".into() } else { s }
}

/// Bir font dosyasını doğrulayıp kütüphaneye kopyalar.
pub fn import_font(src: &Path) -> Result<FontInfo> {
    let Some(ext) = ext_of(src) else { bail!("Yalnızca .ttf ve .otf fontlar eklenebilir.") };
    match fs::metadata(src) {
        Ok(m) if m.is_file() && m.len() <= MAX_FONT_BYTES => {}
        Ok(m) if m.is_file() => bail!("Font dosyası çok büyük (en fazla 32 MB)."),
        _ => bail!("Font dosyası bulunamadı."),
    }
    let buf = fs::read(src)?;
    validate_font(&buf)?;
    let dir = library_dir();
    fs::create_dir_all(&dir)?;
    // Aynı içerik zaten varsa onu döndür.
    if let Some(same) = list_fonts().into_iter().find(|f| fs::read(&f.path).is_ok_and(|b| b == buf)) {
        return Ok(same);
    }
    let stem = sanitize_stem(&src.file_stem().unwrap_or_default().to_string_lossy());
    let mut file = format!("{stem}.{ext}");
    let mut n = 2;
    while dir.join(&file).exists() {
        file = format!("{stem}-{n}.{ext}");
        n += 1;
    }
    let path = dir.join(&file);
    fs::write(&path, &buf)?;
    let name = font_display_name(&buf).unwrap_or_else(|| stem.clone());
    Ok(FontInfo { file, path, name })
}

/// Kütüphanedeki dosyanın güvenli yolu (yalnızca düz dosya adı kabul edilir).
fn library_path(file: &str) -> Result<PathBuf> {
    let p = Path::new(file);
    let plain = p.file_name().is_some_and(|f| f == p.as_os_str()) && !file.contains(['\\', '/']);
    if !plain || ext_of(p).is_none() {
        bail!("Geçersiz font adı.");
    }
    Ok(library_dir().join(file))
}

/// Fontu kütüphaneden siler; etkin fontsa önce Roblox varsayılanına döner.
pub fn delete_font(file: &str) -> Result<()> {
    let path = library_path(file)?;
    if let Some(c) = current_choice() {
        if c.regular == file {
            restore_default()?;
        } else if c.bold.as_deref() == Some(file) {
            apply_choice(&FontChoice { bold: None, ..c })?;
        }
    }
    if path.is_file() {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub fn active_font() -> Option<String> {
    Some(config::get_str(CFG_FONT)).filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------- seçim

const CFG_BOLD: &str = "robloxFontBold";
const CFG_SCOPE: &str = "robloxFontFamilies";

/// Kullanıcının font seçimi: normal yazı, (isteğe bağlı) kalın yazı ve uygulanacak aileler.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontChoice {
    /// Normal yazı için kütüphanedeki dosya.
    pub regular: String,
    /// Kalın (600+) yüzler için ayrı dosya; `None` = normal fontla aynı.
    pub bold: Option<String>,
    /// Uygulanacak Roblox aileleri (JSON dosya adı, uzantısız); `None` = hepsi.
    pub families: Option<Vec<String>>,
}

/// Config'teki etkin seçim (font uygulanmamışsa `None`).
pub fn current_choice() -> Option<FontChoice> {
    let regular = active_font()?;
    let (bold, families) = config::with(|c| {
        let bold = c.get(CFG_BOLD).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        let fams = c.get(CFG_SCOPE).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect());
        (bold, fams)
    });
    Some(FontChoice { regular, bold, families })
}

/// Roblox'un bir yazı ailesi (seçim listesi için).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RobloxFamily {
    /// JSON dosya adı (uzantısız): kimlik.
    pub id: String,
    /// Okunabilir ad ("Builder Sans").
    pub name: String,
}

fn pretty_family_name(id: &str, obj: Option<&JObj>) -> String {
    if let Some(n) = obj.and_then(|o| o.get("name")).and_then(Value::as_str).filter(|n| !n.trim().is_empty()) {
        return n.trim().to_string();
    }
    // "SourceSansPro" → "Source Sans Pro"
    let mut out = String::new();
    for (i, c) in id.chars().enumerate() {
        if i > 0 && c.is_uppercase() && !out.ends_with(' ') {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Aktif Roblox sürümündeki yazı aileleri (emoji aileleri hariç), ada göre sıralı.
pub fn roblox_families() -> Vec<RobloxFamily> {
    let Some(d) = detector::current() else { return Vec::new() };
    let backup = backup_root().join(&d.version);
    let mut out: Vec<RobloxFamily> = family_files(&d)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| {
            let id = p.file_stem()?.to_string_lossy().into_owned();
            // Ad için dokunulmamış orijinali tercih et.
            let src = Some(backup.join(p.file_name()?)).filter(|b| b.is_file()).unwrap_or_else(|| p.clone());
            let obj = fs::read_to_string(src).ok().and_then(|t| json::parse_object(t.trim_start_matches('\u{feff}')));
            if obj.as_ref().is_some_and(|o| is_emoji_family(&p, o)) {
                return None;
            }
            Some(RobloxFamily { name: pretty_family_name(&id, obj.as_ref()), id })
        })
        .collect();
    out.sort_by_key(|f| f.name.to_lowercase());
    out
}

// ---------------------------------------------------------------- Roblox'a uygulama

const BOLD_STEM: &str = "RBXCSCustomFont-Bold";

fn asset_id(stem: &str, ext: &str) -> String {
    format!("rbxasset://fonts/{stem}.{ext}")
}

fn is_emoji_family(path: &Path, obj: &JObj) -> bool {
    let n = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let inner = obj.get("name").and_then(Value::as_str).unwrap_or("").to_lowercase();
    n.contains("emoji") || inner.contains("emoji")
}

fn family_files(d: &RobloxDir) -> Result<Vec<PathBuf>> {
    let dir = families_dir(d);
    let Ok(rd) = fs::read_dir(&dir) else { bail!("Roblox font klasörü bulunamadı.") };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")))
        .collect();
    v.sort();
    if v.is_empty() {
        bail!("Roblox font aile dosyaları bulunamadı.");
    }
    Ok(v)
}

fn references_custom(text: &str) -> bool {
    text.contains(&format!("rbxasset://fonts/{CUSTOM_STEM}"))
}

/// `faces[].assetId` değerlerini değiştirir: ağırlığı 600 ve üstü olan yüzler `bold` (verildiyse),
/// diğerleri `regular`. Ayrıştırılamazsa `None`.
pub fn rewrite_family(text: &str, regular: &str, bold: Option<&str>) -> Option<String> {
    let mut obj = json::parse_object(text.trim_start_matches('\u{feff}'))?;
    let faces = obj.get_mut("faces")?.as_array_mut()?;
    for face in faces.iter_mut().filter_map(Value::as_object_mut) {
        let weight = face.get("weight").and_then(Value::as_f64).unwrap_or(400.0);
        let target = match bold {
            Some(b) if weight >= 600.0 => b,
            _ => regular,
        };
        face.insert("assetId".into(), Value::String(target.into()));
    }
    serde_json::to_string_pretty(&Value::Object(obj)).ok()
}

fn remove_custom_files(fonts: &Path) {
    for stem in [CUSTOM_STEM, BOLD_STEM] {
        for e in EXTENSIONS {
            let _ = fs::remove_file(fonts.join(format!("{stem}.{e}")));
        }
    }
}

/// Fontu (ve varsa kalın fontu) kopyalar, seçili ailelerin yüzlerini onlara yönlendirir;
/// seçim dışında kalan aileleri orijinaline döndürür. Değiştirilen aile sayısını döndürür.
fn apply_to(d: &RobloxDir, regular: &Path, bold: Option<&Path>, families: Option<&[String]>) -> Result<usize> {
    let Some(ext) = ext_of(regular) else { bail!("Geçersiz font dosyası.") };
    let buf = fs::read(regular)?;
    validate_font(&buf)?;
    let bold_buf = match bold {
        Some(b) => {
            let Some(bext) = ext_of(b) else { bail!("Geçersiz kalın font dosyası.") };
            let bb = fs::read(b)?;
            validate_font(&bb)?;
            Some((bext, bb))
        }
        None => None,
    };
    let files = family_files(d)?;
    let fonts = fonts_dir(d);
    remove_custom_files(&fonts);
    fs::write(fonts.join(format!("{CUSTOM_STEM}.{ext}")), &buf)?;
    let regular_id = asset_id(CUSTOM_STEM, &ext);
    let bold_id = match &bold_buf {
        Some((bext, bb)) => {
            fs::write(fonts.join(format!("{BOLD_STEM}.{bext}")), bb)?;
            Some(asset_id(BOLD_STEM, bext))
        }
        None => None,
    };

    let backup = backup_root().join(&d.version);
    fs::create_dir_all(&backup)?;
    let mut changed = 0;
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let Some(obj) = json::parse_object(text.trim_start_matches('\u{feff}')) else { continue };
        if is_emoji_family(&path, &obj) {
            continue;
        }
        let name = path.file_name().expect("dosya adı");
        let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        // Yalnızca dokunulmamış orijinali yedekle; değişiklikler hep orijinalden üretilir.
        if !backup.join(name).is_file() && !references_custom(&text) {
            fs::write(backup.join(name), &text)?;
        }
        let original = match fs::read_to_string(backup.join(name)) {
            Ok(o) => o,
            Err(_) if !references_custom(&text) => text.clone(),
            Err(_) => continue, // orijinali bilinmiyor; dokunma
        };
        let in_scope = families.is_none_or(|f| f.iter().any(|x| x.eq_ignore_ascii_case(&id)));
        let new_text = if in_scope {
            rewrite_family(&original, &regular_id, bold_id.as_deref()).unwrap_or_else(|| original.clone())
        } else {
            original
        };
        if new_text != text {
            fs::write(&path, &new_text)?;
        }
        if in_scope {
            changed += 1;
        }
    }
    Ok(changed)
}

fn restore_on(d: &RobloxDir) -> Result<usize> {
    let backup = backup_root().join(&d.version);
    let mut restored = 0;
    if let Ok(rd) = fs::read_dir(&backup) {
        for e in rd.flatten() {
            let p = e.path();
            let Some(name) = p.file_name() else { continue };
            if p.is_file() && families_dir(d).is_dir() {
                fs::copy(&p, families_dir(d).join(name))?;
                restored += 1;
            }
        }
    }
    let leftover = family_files(d)
        .unwrap_or_default()
        .iter()
        .filter(|p| fs::read_to_string(p).is_ok_and(|t| references_custom(&t)))
        .count();
    if leftover > 0 {
        bail!("{leftover} font dosyasının yedeği bulunamadı; Roblox'u yeniden yüklemek ya da bir sonraki Roblox güncellemesi bunları düzeltir.");
    }
    remove_custom_files(&fonts_dir(d));
    let _ = fs::remove_dir_all(&backup);
    Ok(restored)
}

/// Artık var olmayan Roblox sürümlerinin yedeklerini siler.
fn prune_backups(dirs: &[RobloxDir]) {
    let keep: HashSet<&str> = dirs.iter().map(|d| d.version.as_str()).collect();
    let Ok(rd) = fs::read_dir(backup_root()) else { return };
    for e in rd.flatten() {
        if !keep.contains(e.file_name().to_string_lossy().as_ref()) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

fn choice_paths(choice: &FontChoice) -> Result<(PathBuf, Option<PathBuf>)> {
    let regular = library_path(&choice.regular)?;
    if !regular.is_file() {
        bail!("Font dosyası bulunamadı.");
    }
    let bold = match choice.bold.as_deref() {
        Some(b) => {
            let p = library_path(b)?;
            if !p.is_file() {
                bail!("Kalın yazı fontu bulunamadı.");
            }
            Some(p)
        }
        None => None,
    };
    Ok((regular, bold))
}

/// Seçimi aktif Roblox sürümüne uygular ve config'e kaydeder. Değiştirilen aile sayısını döndürür.
pub fn apply_choice(choice: &FontChoice) -> Result<usize> {
    if choice.families.as_ref().is_some_and(|f| f.is_empty()) {
        bail!("En az bir yazı ailesi seç.");
    }
    let (regular, bold) = choice_paths(choice)?;
    let dirs = detector::roblox_dirs();
    let Some(active) = dirs.first() else { bail!("Roblox bulunamadı.") };
    with_apply_lock(|| {
        let n = apply_to(active, &regular, bold.as_deref(), choice.families.as_deref())?;
        config::with(|c| {
            c.insert(CFG_FONT.into(), choice.regular.clone().into());
            c.insert(CFG_BOLD.into(), choice.bold.clone().unwrap_or_default().into());
            c.insert(
                CFG_SCOPE.into(),
                match &choice.families {
                    Some(f) => Value::Array(f.iter().cloned().map(Value::String).collect()),
                    None => Value::Null,
                },
            );
            c.insert(CFG_FONT_VERSION.into(), active.version.clone().into());
        });
        config::save();
        prune_backups(&dirs);
        Ok(n)
    })
}

/// Yalnızca normal yazı fontunu (her yerde) uygular.
pub fn apply_font(file: &str) -> Result<usize> {
    apply_choice(&FontChoice { regular: file.to_string(), ..Default::default() })
}

/// Roblox'un kendi fontlarına döner.
pub fn restore_default() -> Result<usize> {
    let r = match detector::current() {
        Some(active) => with_apply_lock(|| restore_on(&active)),
        None => Ok(0),
    };
    config::with(|c| {
        for k in [CFG_FONT, CFG_BOLD, CFG_FONT_VERSION] {
            c.insert(k.into(), "".into());
        }
        c.insert(CFG_SCOPE.into(), Value::Null);
    });
    config::save();
    r
}

/// Otomatik onarım: font seçiliyse ve Roblox güncellendiyse (ya da dosyalar geri alındıysa)
/// fontu yeniden uygular. `Some(sonuç)` yalnızca bir uygulama denendiğinde döner.
pub fn maybe_reapply(dirs: &[RobloxDir]) -> Option<Result<usize>> {
    let active = dirs.first()?;
    let choice = current_choice()?;
    if !config::with(|c| c.get("autoReinstall") != Some(&Value::Bool(false))) {
        return None;
    }
    let (regular, bold) = choice_paths(&choice).ok()?;
    let ext = ext_of(&regular)?;
    let installed = fonts_dir(active).join(format!("{CUSTOM_STEM}.{ext}")).is_file();
    if installed && config::get_str(CFG_FONT_VERSION) == active.version {
        return None;
    }
    let r = with_apply_lock(|| apply_to(active, &regular, bold.as_deref(), choice.families.as_deref()));
    match &r {
        Ok(_) => {
            config::set_key(CFG_FONT_VERSION, active.version.clone().into());
            prune_backups(dirs);
        }
        Err(e) => log_error(&format!("Font yeniden uygulanamadı: {e}")),
    }
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gerekli tablolarla en küçük sfnt: cmap, head ve "Test Font" adlı name tablosu.
    pub fn tiny_font() -> Vec<u8> {
        let name_str: Vec<u8> = "Test Font".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        let mut name = Vec::new();
        for v in [0u16, 1, 6 + 12] {
            name.extend_from_slice(&v.to_be_bytes());
        }
        for v in [3u16, 1, 0x409, 4, name_str.len() as u16, 0] {
            name.extend_from_slice(&v.to_be_bytes());
        }
        name.extend_from_slice(&name_str);
        let tables: [(&[u8; 4], Vec<u8>); 3] = [(b"cmap", vec![0; 4]), (b"head", vec![0; 54]), (b"name", name)];
        let mut out = vec![0, 1, 0, 0];
        out.extend_from_slice(&(tables.len() as u16).to_be_bytes());
        out.extend_from_slice(&[0; 6]);
        let mut off = 12 + tables.len() * 16;
        let mut body = Vec::new();
        for (tag, data) in &tables {
            out.extend_from_slice(*tag);
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&(off as u32).to_be_bytes());
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            body.extend_from_slice(data);
            off += data.len();
        }
        out.extend(body);
        out
    }

    #[test]
    fn validates_and_names_fonts() {
        let f = tiny_font();
        assert!(validate_font(&f).is_ok());
        assert_eq!(font_display_name(&f).as_deref(), Some("Test Font"));
        assert!(validate_font(b"wOFF0000000000000").is_err());
        assert!(validate_font(&f[..30]).is_err());
        let mut bad = f.clone();
        bad[12 + 16 + 12] = 0xFF; // head tablosunun uzunluğu dosyayı aşar
        assert!(validate_font(&bad).is_err());
    }

    #[test]
    fn rewrites_family_faces() {
        let text = r#"{"name":"Gotham","faces":[{"name":"Regular","weight":400,"style":"normal","assetId":"rbxasset://fonts/GothamSSm-Book.otf"},{"name":"Bold","weight":700,"style":"normal","assetId":"rbxasset://fonts/GothamSSm-Bold.otf"}]}"#;
        let (reg, bold) = (asset_id(CUSTOM_STEM, "ttf"), asset_id(BOLD_STEM, "otf"));
        let out = rewrite_family(text, &reg, None).unwrap();
        assert!(references_custom(&out));
        assert_eq!(out.matches(&reg).count(), 2);
        assert!(out.contains("\"weight\": 700"));
        let out = rewrite_family(text, &reg, Some(&bold)).unwrap();
        assert_eq!((out.matches(&reg).count(), out.matches(&bold).count()), (1, 1));
        assert!(references_custom(&out));
        assert!(rewrite_family("{}", &reg, None).is_none());
    }

    #[test]
    fn apply_and_restore_round_trip() {
        let root = std::env::temp_dir().join(format!("rbxcs-font-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        if std::env::var_os("RBXCS_DATA_DIR").is_none() {
            std::env::set_var("RBXCS_DATA_DIR", root.join("data"));
        }
        let vdir = root.join("version-abc");
        let fam = vdir.join("content").join("fonts").join("families");
        fs::create_dir_all(&fam).unwrap();
        let gotham = r#"{"name":"Gotham","faces":[{"name":"Regular","weight":400,"style":"normal","assetId":"rbxasset://fonts/GothamSSm-Book.otf"}]}"#;
        let emoji = r#"{"name":"TwemojiMozilla","faces":[{"name":"Regular","weight":400,"style":"normal","assetId":"rbxasset://fonts/TwemojiMozilla.ttf"}]}"#;
        fs::write(fam.join("Gotham.json"), gotham).unwrap();
        fs::write(fam.join("TwemojiMozilla.json"), emoji).unwrap();
        let font = root.join("my.ttf");
        fs::write(&font, tiny_font()).unwrap();
        let d = RobloxDir {
            mtime: 0.0,
            version: "version-abc".into(),
            version_dir: vdir.clone(),
            cursor_dir: vdir.clone(),
            exe_path: vdir.join("x.exe"),
            has_executable: false,
            is_running: false,
        };

        let source = r#"{"name":"Source Sans Pro","faces":[{"name":"Bold","weight":700,"style":"normal","assetId":"rbxasset://fonts/SourceSansPro-Bold.ttf"}]}"#;
        fs::write(fam.join("SourceSansPro.json"), source).unwrap();
        let bold = root.join("bold.otf");
        fs::write(&bold, tiny_font()).unwrap();

        // her yerde, kalın font ile
        assert_eq!(apply_to(&d, &font, Some(&bold), None).unwrap(), 2);
        assert!(vdir.join("content/fonts/RBXCSCustomFont.ttf").is_file());
        assert!(vdir.join("content/fonts/RBXCSCustomFont-Bold.otf").is_file());
        assert!(references_custom(&fs::read_to_string(fam.join("Gotham.json")).unwrap()));
        assert!(fs::read_to_string(fam.join("SourceSansPro.json")).unwrap().contains("RBXCSCustomFont-Bold.otf"));
        assert_eq!(fs::read_to_string(fam.join("TwemojiMozilla.json")).unwrap(), emoji, "emoji dokunulmaz");

        // kapsam daraltılınca seçim dışı aile orijinaline döner; kalın dosya kaldırılır
        assert_eq!(apply_to(&d, &font, None, Some(&["Gotham".to_string()])).unwrap(), 1);
        assert_eq!(fs::read_to_string(fam.join("SourceSansPro.json")).unwrap(), source);
        assert!(references_custom(&fs::read_to_string(fam.join("Gotham.json")).unwrap()));
        assert!(!vdir.join("content/fonts/RBXCSCustomFont-Bold.otf").exists());

        restore_on(&d).unwrap();
        assert_eq!(fs::read_to_string(fam.join("Gotham.json")).unwrap(), gotham);
        assert!(!vdir.join("content/fonts/RBXCSCustomFont.ttf").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn library_names_are_plain_files() {
        assert!(library_path("a.ttf").is_ok());
        assert!(library_path("../a.ttf").is_err());
        assert!(library_path("x\\a.ttf").is_err());
        assert!(library_path("a.exe").is_err());
        assert_eq!(sanitize_stem("My Font (1)"), "My-Font--1");
        assert_eq!(pretty_family_name("SourceSansPro", None), "Source Sans Pro");
    }
}
