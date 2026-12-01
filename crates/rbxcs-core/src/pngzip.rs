//! Bağımlılığı az PNG yazıcı/doğrulayıcı ve ZIP okuyucu/yazıcı (Electron'daki png-lite.js ve
//! zip-lite.js'in, C#'taki `Core/PngZip.cs`'in karşılığı). İki sürüm birbirinin `.rbxcursor`
//! dosyalarını açabilir.

use crate::{bail, Error, Result};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::{Read, Write};

// ---------- CRC32 ----------
const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[n] = c;
        n += 1;
    }
    t
}
static CRC_TABLE: [u32; 256] = crc_table();

pub fn crc32(buf: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in buf {
        c = CRC_TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

// ---------- ikili yardımcılar (sınır dışı okuma 0 döner; çağıranlar boyutu önceden denetler) ----------
pub fn u32be(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}
pub fn u32le(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}
pub fn u16le(b: &[u8], o: usize) -> u16 {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).unwrap_or(0)
}
pub fn ascii(b: &[u8], o: usize, n: usize) -> &[u8] {
    b.get(o..o + n).unwrap_or(&[])
}

// ---------- PNG ----------
pub const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

pub fn has_png_signature(buf: &[u8]) -> bool {
    buf.len() >= 8 && buf[..8] == PNG_SIGNATURE
}

/// (Neredeyse) tamamen şeffaf RGBA PNG. `marker` (0..15) her piksele (m,m,m,m) yazılır —
/// ekranda görünmez ama animasyon katmanı işletim sisteminin imleç bitmap'inden okuyarak
/// hangi Roblox imlecinin aktif olduğunu anlar.
pub fn make_transparent_png(width: i32, height: i32, marker: i32) -> Vec<u8> {
    let w = width.max(1) as u32;
    let h = height.max(1) as u32;
    let m = marker.clamp(0, 15) as u8;
    let row = 1 + w as usize * 4;
    let mut raw = vec![0u8; row * h as usize];
    if m > 0 {
        for y in 0..h as usize {
            raw[y * row + 1..(y + 1) * row].fill(m);
        }
    }
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&PNG_SIGNATURE);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib_compress(&raw));
    write_chunk(&mut out, b"IEND", &[]);
    out
}

fn write_chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(ty);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// zlib sarmalı (RFC1950).
pub fn zlib_compress(raw: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::best());
    e.write_all(raw).expect("bellek içi yazma");
    e.finish().expect("bellek içi yazma")
}

/// PNG'nin IHDR boyutları (imza + IHDR yoksa `None`).
pub fn png_size(buf: &[u8]) -> Option<(u32, u32)> {
    if !has_png_signature(buf) || buf.len() < 33 || ascii(buf, 12, 4) != b"IHDR" {
        return None;
    }
    Some((u32be(buf, 16), u32be(buf, 20)))
}

/// Sıkı PNG doğrulaması: imza + IHDR(13) ile başlar, her chunk'ın boyutu/CRC'si doğru,
/// en az bir IDAT var, IEND ile biter ve IEND'den sonra veri yoktur.
pub fn is_strict_png(buf: &[u8]) -> bool {
    if !has_png_signature(buf) || buf.len() < 45 {
        return false;
    }
    let (mut pos, mut chunks) = (8usize, 0);
    let (mut first, mut saw_idat) = (true, false);
    while pos + 12 <= buf.len() {
        chunks += 1;
        if chunks > 1000 {
            return false;
        }
        let len = u32be(buf, pos) as usize;
        if len > buf.len() || pos + 12 + len > buf.len() {
            return false;
        }
        let ty = ascii(buf, pos + 4, 4);
        if !ty.iter().all(u8::is_ascii_alphabetic) {
            return false;
        }
        let stored = u32be(buf, pos + 8 + len);
        if stored != crc32(&buf[pos + 4..pos + 8 + len]) {
            return false;
        }
        if first {
            if ty != b"IHDR" || len != 13 {
                return false;
            }
            first = false;
        }
        if ty == b"IDAT" {
            saw_idat = true;
        }
        let is_end = ty == b"IEND";
        pos += 12 + len;
        if is_end {
            return saw_idat && len == 0 && pos == buf.len();
        }
    }
    false
}

// ---------- ZIP ----------
#[derive(Debug, Clone)]
pub struct ZipEntry {
    pub name: String,
    pub data: Vec<u8>,
}

const MAX_ENTRIES: usize = 256;
const MAX_ENTRY_BYTES: usize = 32 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;

fn dos_date_time() -> (u16, u16) {
    use chrono::{Datelike, Local, Timelike};
    let d = Local::now();
    let time = ((d.hour() & 0x1F) << 11) | ((d.minute() & 0x3F) << 5) | ((d.second() >> 1) & 0x1F);
    let day = (((d.year() - 1980) as u32 & 0x7F) << 9) | ((d.month() & 0xF) << 5) | (d.day() & 0x1F);
    (time as u16, day as u16)
}

/// "store" (sıkıştırmasız) yöntemle geçerli bir .zip üretir.
pub fn build_zip(entries: &[ZipEntry]) -> Vec<u8> {
    let (time, day) = dos_date_time();
    let mut local = Vec::new();
    let mut central = Vec::new();
    let w16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let w32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for e in entries {
        let name = e.name.as_bytes();
        let crc = crc32(&e.data);
        let size = e.data.len() as u32;
        let offset = local.len() as u32;

        w32(&mut local, 0x0403_4b50);
        for x in [20, 0, 0, time, day] {
            w16(&mut local, x);
        }
        for x in [crc, size, size] {
            w32(&mut local, x);
        }
        w16(&mut local, name.len() as u16);
        w16(&mut local, 0);
        local.extend_from_slice(name);
        local.extend_from_slice(&e.data);

        w32(&mut central, 0x0201_4b50);
        for x in [20, 20, 0, 0, time, day] {
            w16(&mut central, x);
        }
        for x in [crc, size, size] {
            w32(&mut central, x);
        }
        for x in [name.len() as u16, 0, 0, 0, 0] {
            w16(&mut central, x);
        }
        w32(&mut central, 0);
        w32(&mut central, offset);
        central.extend_from_slice(name);
    }
    let central_start = local.len() as u32;
    let central_size = central.len() as u32;
    local.extend_from_slice(&central);
    w32(&mut local, 0x0605_4b50);
    for x in [0, 0, entries.len() as u16, entries.len() as u16] {
        w16(&mut local, x);
    }
    w32(&mut local, central_size);
    w32(&mut local, central_start);
    w16(&mut local, 0);
    local
}

fn find_eocd(buf: &[u8]) -> Result<usize> {
    let start = buf.len().saturating_sub(22 + 65535);
    let mut i = buf.len() - 22;
    loop {
        if u32le(buf, i) == 0x0605_4b50 {
            return Ok(i);
        }
        if i == start {
            bail!("Geçersiz zip dosyası (EOCD kaydı bulunamadı).");
        }
        i -= 1;
    }
}

/// Hem "store" (0) hem "deflate" (8) okunur; zip bombasına karşı sınırlıdır.
pub fn parse_zip(buf: &[u8]) -> Result<Vec<ZipEntry>> {
    if buf.len() < 22 {
        bail!("Geçersiz zip dosyası.");
    }
    let eocd = find_eocd(buf)?;
    let total = u16le(buf, eocd + 10) as usize;
    if total > MAX_ENTRIES {
        bail!("Zip dosyasında çok fazla girdi var.");
    }
    let mut ptr = u32le(buf, eocd + 16) as usize;
    let mut budget = MAX_TOTAL_BYTES;
    let mut entries = Vec::with_capacity(total);

    for _ in 0..total {
        if ptr + 46 > buf.len() || u32le(buf, ptr) != 0x0201_4b50 {
            bail!("Geçersiz zip merkezi dizin girdisi.");
        }
        let p = ptr;
        let method = u16le(buf, p + 10);
        let comp_size = u32le(buf, p + 20) as usize;
        let name_len = u16le(buf, p + 28) as usize;
        let extra_len = u16le(buf, p + 30) as usize;
        let comment_len = u16le(buf, p + 32) as usize;
        let local_offset = u32le(buf, p + 42) as usize;
        if p + 46 + name_len > buf.len() {
            bail!("Geçersiz zip merkezi dizin girdisi.");
        }
        let name = String::from_utf8_lossy(&buf[p + 46..p + 46 + name_len]).into_owned();
        ptr += 46 + name_len + extra_len + comment_len;

        if local_offset + 30 > buf.len() {
            bail!("Zip girdisi geçersiz.");
        }
        let lo = local_offset;
        let data_start = lo + 30 + u16le(buf, lo + 26) as usize + u16le(buf, lo + 28) as usize;
        if comp_size > MAX_ENTRY_BYTES || data_start + comp_size > buf.len() {
            bail!("Zip girdisi geçersiz veya çok büyük.");
        }
        if comp_size > budget {
            bail!("Zip içeriği çok büyük (zip bombası şüphesi).");
        }
        let src = &buf[data_start..data_start + comp_size];
        let data = match method {
            8 => inflate(src, MAX_ENTRY_BYTES.min(budget))
                .map_err(|e| Error::new(format!("Zip girdisi açılamadı (bozuk veya çok büyük): {e}")))?,
            0 => src.to_vec(),
            m => bail!("Desteklenmeyen sıkıştırma yöntemi: {m}"),
        };
        budget = match budget.checked_sub(data.len()) {
            Some(b) => b,
            None => bail!("Zip içeriği çok büyük (zip bombası şüphesi)."),
        };
        entries.push(ZipEntry { name, data });
    }
    Ok(entries)
}

fn inflate(src: &[u8], max_out: usize) -> std::result::Result<Vec<u8>, String> {
    let mut d = flate2::read::DeflateDecoder::new(src).take(max_out as u64 + 1);
    let mut out = Vec::new();
    d.read_to_end(&mut out).map_err(|e| e.to_string())?;
    if out.len() > max_out {
        return Err("çıktı sınırı aşıldı".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_png_is_strict() {
        for m in [0, 3, 15] {
            let p = make_transparent_png(64, 64, m);
            assert!(is_strict_png(&p));
            assert_eq!(png_size(&p), Some((64, 64)));
        }
    }

    #[test]
    fn zip_round_trip() {
        let e = vec![
            ZipEntry { name: "a.txt".into(), data: b"hello".to_vec() },
            ZipEntry { name: "ğ/b.bin".into(), data: vec![0; 1000] },
        ];
        let z = build_zip(&e);
        let back = parse_zip(&z).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].name, "ğ/b.bin");
        assert_eq!(back[0].data, b"hello");
    }

    #[test]
    fn garbage_is_rejected() {
        assert!(parse_zip(&[0u8; 100]).is_err());
        assert!(parse_zip(b"short").is_err());
    }
}
