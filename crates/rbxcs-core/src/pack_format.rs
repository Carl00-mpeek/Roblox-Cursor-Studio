//! `.rbxcursor`/`.zip` dosya biçimi: manifest.json, pack-meta.json (animasyonlu paketler) ve
//! imleç PNG'leri. Bir `.rbxcursor` dosyasını herkes hazırlayabileceği için içerik beyaz liste
//! ile filtrelenir (zip slip, sahte PNG, bozuk .ani, komut enjeksiyonu...).

use crate::detector::{KINDS, TARGETS};
use crate::json::{self, JObj, JObjExt};
use crate::pngzip::{self, ascii, u16le, u32le, ZipEntry};
use crate::{bail, Result};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

pub const MAX_ANI_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_PNG_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PACK_TOTAL_BYTES: usize = 24 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct DeserializedPack {
    pub manifest_name: Option<String>,
    /// tür → PNG verisi
    pub file_map: BTreeMap<String, Vec<u8>>,
    /// Temizlenmiş pack-meta.json ya da `None`.
    pub meta: Option<JObj>,
    /// "anim/<ad>.ani" → veri
    pub anim_files: HashMap<String, Vec<u8>>,
}

pub fn is_reserved_win_name(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    if matches!(l.as_str(), "con" | "prn" | "aux" | "nul") {
        return true;
    }
    let b = l.as_bytes();
    b.len() == 4 && (l.starts_with("com") || l.starts_with("lpt")) && (b'1'..=b'9').contains(&b[3])
}

/// Sadece `anim/<ad>.ani` kabul edilir (`ad`: 1–64 adet `[A-Za-z0-9_-]`, Windows'a ayrılmış
/// adlar hariç). Güvenliyse normalize ad, değilse `None`.
pub fn safe_anim_entry_name(raw: Option<&str>) -> Option<String> {
    let n = raw.unwrap_or("").replace('\\', "/");
    let parts: Vec<&str> = n.split('/').collect();
    if parts.len() != 2 || !parts[0].eq_ignore_ascii_case("anim") {
        return None;
    }
    let file = parts[1];
    if file.len() < 5 || !file.is_char_boundary(file.len() - 4) || !file[file.len() - 4..].eq_ignore_ascii_case(".ani") {
        return None;
    }
    let stem = &file[..file.len() - 4];
    let ok = (1..=64).contains(&stem.len())
        && stem.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-');
    if !ok || is_reserved_win_name(stem) {
        return None;
    }
    Some(format!("anim/{file}"))
}

fn clamp(v: Option<&Value>, min: f64, max: f64, fallback: f64, integer: bool) -> Value {
    let n = json::to_number(v, f64::NAN);
    if n.is_nan() {
        return json::num(fallback);
    }
    let c = n.max(min).min(max);
    // C# Math.Round(AwayFromZero) ile aynı (JS Math.round'dan yalnızca negatif .5'te ayrılır).
    json::num(if integer { c.round() } else { c })
}

/// pack-meta.json'u sıfırdan kurar: sadece bilinen durumlar, pakette gerçekten var olan güvenli
/// .ani dosyaları ve sadece sayısal ayarlar. Geçerli girdi yoksa `None`.
pub fn sanitize_meta(raw: Option<&JObj>, anim_files: &HashMap<String, Vec<u8>>) -> Option<JObj> {
    let raw = raw?;
    if !raw.truthy("animated") {
        return None;
    }
    let anim = raw.obj("anim")?;
    let mut out_anim = JObj::new();
    for kind in KINDS {
        let Some(e) = anim.obj(kind) else { continue };
        let Some(ani) = safe_anim_entry_name(e.get("ani").and_then(Value::as_str)) else { continue };
        if !anim_files.contains_key(&ani) {
            continue;
        }
        let mut o = JObj::new();
        o.insert("ani".into(), Value::String(ani));
        o.insert("scale".into(), clamp(e.get("scale"), 0.25, 3.0, 1.0, false));
        o.insert("speed".into(), clamp(e.get("speed"), 0.02, 4.0, 1.0, false));
        o.insert("fps".into(), clamp(e.get("fps"), 0.0, 240.0, 0.0, true));
        o.insert("centerAuto".into(), Value::Bool(e.get("centerAuto") != Some(&Value::Bool(false))));
        o.insert("hotspotX".into(), clamp(e.get("hotspotX"), -1.0, 4096.0, -1.0, true));
        o.insert("hotspotY".into(), clamp(e.get("hotspotY"), -1.0, 4096.0, -1.0, true));
        out_anim.insert(kind.into(), Value::Object(o));
    }
    if out_anim.is_empty() {
        return None;
    }
    let mut global = JObj::new();
    if let Some(g) = raw.obj("global") {
        global.insert("followMs".into(), clamp(g.get("followMs"), 1.0, 50.0, 8.0, true));
    }
    let mut out = JObj::new();
    out.insert("animated".into(), Value::Bool(true));
    out.insert("anim".into(), Value::Object(out_anim));
    out.insert("global".into(), Value::Object(global));
    Some(out)
}

pub fn serialize(
    name: &str,
    cursor_files: &[(String, Vec<u8>)],
    meta_buffer: Option<&[u8]>,
    ani_entries: &[(String, Vec<u8>)],
) -> Result<Vec<u8>> {
    let mut manifest = JObj::new();
    manifest.insert("app".into(), "RBXCursorStudio".into());
    manifest.insert("formatVersion".into(), 1.into());
    manifest.insert("name".into(), name.into());
    manifest.insert("exportedAt".into(), crate::config::now_iso().into());

    let mut entries = vec![ZipEntry { name: "manifest.json".into(), data: json::stringify_obj(&manifest).into_bytes() }];
    for (file, data) in cursor_files {
        entries.push(ZipEntry { name: file.clone(), data: data.clone() });
    }
    if let Some(meta) = meta_buffer {
        entries.push(ZipEntry { name: "pack-meta.json".into(), data: meta.to_vec() });
        for (rel, data) in ani_entries {
            entries.push(ZipEntry { name: rel.clone(), data: data.clone() });
        }
    }
    if entries.len() <= 1 {
        bail!("Dışa aktarılacak imleç yok.");
    }
    Ok(pngzip::build_zip(&entries))
}

/// .ani yalnızca yapısal olarak tutarlı RIFF/ACON imleç animasyonu olabilir (paket içi boyut sınırıyla).
pub fn is_valid_ani(buf: &[u8]) -> bool {
    buf.len() <= MAX_ANI_BYTES && is_valid_ani_structure(buf)
}

/// Boyut sınırı olmadan yapısal ANI doğrulaması. Elle seçilen .ani dosyaları da Windows'un
/// imleç yükleyicisine verilmeden önce bundan geçer.
pub fn is_valid_ani_structure(buf: &[u8]) -> bool {
    let len = buf.len();
    if len < 12 {
        return false;
    }
    if ascii(buf, 0, 4) != b"RIFF" || ascii(buf, 8, 4) != b"ACON" {
        return false;
    }
    if u32le(buf, 4) as usize + 8 > len {
        return false;
    }
    let (mut saw_anih, mut frames) = (false, 0);
    let mut pos = 12usize;
    while pos + 8 <= len {
        let id = ascii(buf, pos, 4);
        let size = u32le(buf, pos + 4) as usize;
        let start = pos + 8;
        if size > len || start + size > len {
            return false;
        }
        if id == b"anih" {
            if size < 36 {
                return false;
            }
            saw_anih = true;
        } else if id == b"LIST" && size >= 4 && ascii(buf, start, 4) == b"fram" {
            let end = start + size;
            let mut sub = start + 4;
            while sub + 8 <= end {
                let sid = ascii(buf, sub, 4);
                let ssize = u32le(buf, sub + 4) as usize;
                let sstart = sub + 8;
                if ssize > len || sstart + ssize > end {
                    return false;
                }
                if sid == b"icon" {
                    frames += 1;
                    if frames > 512 || ssize < 22 {
                        return false;
                    }
                    let s0 = sstart;
                    let (reserved, ty, count) = (u16le(buf, s0), u16le(buf, s0 + 2), u16le(buf, s0 + 4) as usize);
                    if reserved != 0 || (ty != 1 && ty != 2) || !(1..=16).contains(&count) {
                        return false;
                    }
                    if 6 + count * 16 > ssize {
                        return false;
                    }
                    for i in 0..count {
                        let e = s0 + 6 + i * 16;
                        let bytes = u32le(buf, e + 8) as usize;
                        let offset = u32le(buf, e + 12) as usize;
                        if bytes == 0 || offset < 6 + count * 16 || offset > ssize || bytes > ssize - offset {
                            return false;
                        }
                    }
                }
                sub = sstart + ssize + (ssize % 2);
            }
        }
        pos = start + size + (size % 2);
    }
    saw_anih && frames >= 1
}

fn has_drive_prefix(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

pub fn deserialize(buf: &[u8]) -> Result<DeserializedPack> {
    if buf.len() < 22 {
        bail!("Geçersiz veya boş paket dosyası.");
    }
    if buf.len() > MAX_PACK_TOTAL_BYTES {
        bail!("Paket dosyası çok büyük (maks. 24 MB).");
    }
    let entries = pngzip::parse_zip(buf)?;
    let mut result = DeserializedPack::default();
    let mut meta_raw: Option<JObj> = None;
    let mut total = 0usize;

    for entry in entries {
        let norm = entry.name.replace('\\', "/");
        // Zip slip: mutlak yol / .. / boş ad / sürücü harfi reddi
        if norm.is_empty() || norm.starts_with('/') || norm.contains("..") || has_drive_prefix(&norm) {
            continue;
        }
        let base_name = norm.rsplit('/').next().unwrap_or("");
        let data = entry.data;
        total += data.len();
        if total > MAX_PACK_TOTAL_BYTES {
            bail!("Paket içeriği çok büyük (zip bombası şüphesi).");
        }

        if base_name.eq_ignore_ascii_case("manifest.json") {
            if let Some(m) = json::parse_object(&String::from_utf8_lossy(&data)) {
                if let Some(n) = m.get("name").and_then(Value::as_str) {
                    result.manifest_name = Some(truncate_utf16(n, 100));
                }
            }
            continue;
        }
        if base_name.eq_ignore_ascii_case("pack-meta.json") {
            meta_raw = json::parse_object(&String::from_utf8_lossy(&data));
            continue;
        }
        if norm.len() >= 5 && norm.is_char_boundary(5) && norm[..5].eq_ignore_ascii_case("anim/") {
            if let Some(safe) = safe_anim_entry_name(Some(&norm)) {
                if is_valid_ani(&data) {
                    result.anim_files.insert(safe, data);
                }
            }
            continue;
        }
        for (kind, file) in TARGETS {
            if base_name.eq_ignore_ascii_case(file) && pngzip::is_strict_png(&data) && data.len() <= MAX_PNG_BYTES {
                result.file_map.insert(kind.into(), data.clone());
            }
        }
    }
    result.meta = sanitize_meta(meta_raw.as_ref(), &result.anim_files);
    Ok(result)
}

/// JS/C# `s.substring(0, n)` ile aynı: UTF-16 kod birimi sayısına göre keser.
fn truncate_utf16(s: &str, n: usize) -> String {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > n {
            return s[..i].to_owned();
        }
    }
    s.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anim_names() {
        assert_eq!(safe_anim_entry_name(Some("anim/ok_1.ani")).as_deref(), Some("anim/ok_1.ani"));
        assert_eq!(safe_anim_entry_name(Some("ANIM\\a-b.ANI")).as_deref(), Some("anim/a-b.ANI"));
        assert!(safe_anim_entry_name(Some("anim/nul.ani")).is_none());
        assert!(safe_anim_entry_name(Some("anim/COM3.ani")).is_none());
        assert!(safe_anim_entry_name(Some("anim/a/b.ani")).is_none());
        assert!(safe_anim_entry_name(Some("anim/.ani")).is_none());
        assert!(safe_anim_entry_name(Some("anim/ğ.ani")).is_none());
        assert!(safe_anim_entry_name(None).is_none());
    }
}
