//! Görsel çözme/kodlama ve imleç düzenleyicisinin piksel işlemleri (C# `Imaging/ImageIO.cs`).
//! Tüm piksel işleri "düz" (önceden çarpılmamış) RGBA dizileri üzerinde yapılır; tarayıcıdaki
//! canvas getImageData/putImageData davranışına denk gelir. `.cur`/`.ico` dosyaları elle çözülür.
//!
//! C# `Math.Round` varsayılan olarak "çifte yuvarlar" (banker's rounding); birebir aynı piksel
//! sonuçları için burada da `round_ties_even` kullanılır.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

use rbxcs_core::{config, detector, Error, Result};

const MAX_PIXELS: u64 = 64 * 1024 * 1024;
const MAX_SIDE: u32 = 16384;

/// Düz alfalı RGBA görüntü (satır başına w*4 bayt).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl RgbaImage {
    pub fn new(w: usize, h: usize) -> Self {
        let (w, h) = (w.max(1), h.max(1));
        RgbaImage { w, h, px: vec![0; w * h * 4] }
    }

    pub fn from_raw(w: usize, h: usize, px: Vec<u8>) -> Self {
        debug_assert_eq!(px.len(), w * h * 4);
        RgbaImage { w, h, px }
    }

    /// PNG olarak kodlar (8 bit RGBA).
    pub fn to_png(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.w as u32, self.h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut wr = enc.write_header().map_err(|e| Error::new(format!("PNG yazılamadı: {e}")))?;
            wr.write_image_data(&self.px).map_err(|e| Error::new(format!("PNG yazılamadı: {e}")))?;
        }
        Ok(out)
    }
}

pub fn is_cur_or_ico(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("cur" | "ico")
    )
}

pub fn load_file(path: &Path) -> Result<RgbaImage> {
    let bytes = std::fs::read(path).map_err(|e| Error::new(e.to_string()))?;
    if is_cur_or_ico(path) {
        return decode_cur_or_ico(&bytes);
    }
    decode(&bytes)
}

/// png, jpg, bmp, gif, webp... çözer; düz RGBA döndürür.
pub fn decode(data: &[u8]) -> Result<RgbaImage> {
    let err = |e: &dyn std::fmt::Display| Error::new(format!("Görsel çözülemedi: {e}"));
    // Sınırlar çözmeden ÖNCE uygulanır: başlığında devasa boyut yazan küçük bir dosya
    // (sıkıştırma bombası) yüzlerce MB bellek ayıramaz.
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().map_err(|e| err(&e))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_PIXELS * 4);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| err(&e))?;
    let (w, h) = (img.width() as u64, img.height() as u64);
    if w == 0 || h == 0 || w * h > MAX_PIXELS {
        return Err(Error::new("Geçersiz görsel boyutu"));
    }
    let rgba = img.into_rgba8();
    Ok(RgbaImage::from_raw(w as usize, h as usize, rgba.into_raw()))
}

/// Arayüzde göstermek için yükler; `max_side > 0` ise en uzun kenarı bu boyuta küçültür.
/// Hata durumunda `None` (C# `LoadForDisplay`).
pub fn load_for_display(path: &Path, max_side: u32) -> Option<RgbaImage> {
    let bytes = std::fs::read(path).ok()?;
    let img = if is_cur_or_ico(path) { decode_cur_or_ico(&bytes).ok()? } else { decode(&bytes).ok()? };
    if max_side == 0 || (img.w as u32 <= max_side && img.h as u32 <= max_side) {
        return Some(img);
    }
    let buf = image::RgbaImage::from_raw(img.w as u32, img.h as u32, img.px)?;
    let small = image::DynamicImage::ImageRgba8(buf).thumbnail(max_side, max_side).into_rgba8();
    Some(RgbaImage::from_raw(small.width() as usize, small.height() as usize, small.into_raw()))
}

/// Arkaplan için yumuşak bulanıklık.
pub fn blurred(img: &RgbaImage, sigma: f32) -> RgbaImage {
    let Some(buf) = image::RgbaImage::from_raw(img.w as u32, img.h as u32, img.px.clone()) else { return img.clone() };
    let out = image::imageops::fast_blur(&buf, sigma);
    RgbaImage::from_raw(out.width() as usize, out.height() as usize, out.into_raw())
}

// ---------- .cur / .ico ----------
fn at(d: &[u8], i: i64) -> u8 {
    if i >= 0 && (i as usize) < d.len() { d[i as usize] } else { 0 }
}
fn u16le(b: &[u8], o: usize) -> u32 {
    if o + 1 < b.len() { b[o] as u32 | (b[o + 1] as u32) << 8 } else { 0 }
}
fn u32le(b: &[u8], o: usize) -> u32 {
    if o + 3 < b.len() { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) } else { 0 }
}

pub fn decode_cur_or_ico(buf: &[u8]) -> Result<RgbaImage> {
    let bad = || Error::new("Geçersiz .cur/.ico dosyası");
    if buf.len() < 6 {
        return Err(bad());
    }
    let (reserved, ty, count) = (u16le(buf, 0), u16le(buf, 2), u16le(buf, 4));
    if reserved != 0 || (ty != 1 && ty != 2) || count == 0 {
        return Err(bad());
    }
    // En büyük görseli seç (genelde en net sonuç).
    let mut best: Option<(u32, u32, i64, i64)> = None;
    for i in 0..count as usize {
        let off = 6 + i * 16;
        if off + 16 > buf.len() {
            break;
        }
        let ew = if buf[off] == 0 { 256 } else { buf[off] as u32 };
        let eh = if buf[off + 1] == 0 { 256 } else { buf[off + 1] as u32 };
        let bytes = u32le(buf, off + 8) as i32 as i64;
        let img_off = u32le(buf, off + 12) as i32 as i64;
        if best.is_none_or(|(bw, bh, _, _)| ew * eh > bw * bh) {
            best = Some((ew, eh, bytes, img_off));
        }
    }
    let Some((_, _, bytes, off)) = best else { return Err(Error::new("Görsel girişi okunamadı")) };
    if off < 0 || bytes <= 0 || off + bytes > buf.len() as i64 {
        return Err(Error::new("Görsel girişi okunamadı"));
    }
    let data = &buf[off as usize..(off + bytes) as usize];
    if data.len() > 8 && data[..4] == [0x89, 0x50, 0x4E, 0x47] {
        return decode(data);
    }
    decode_dib(data)
}

#[cfg(test)]
mod ani_tests {
    /// Elle verilen bir .ani dosyasını çözer: `RBXCS_TEST_ANI=yol cargo test ani_file`.
    #[test]
    fn ani_file() {
        let Some(p) = std::env::var_os("RBXCS_TEST_ANI") else { return };
        let a = super::decode_ani(&std::fs::read(p).unwrap()).unwrap();
        println!("frames={} steps={} first={}x{}", a.frames.len(), a.steps.len(), a.frames[0].w, a.frames[0].h);
        assert!(!a.frames.is_empty() && !a.steps.is_empty());
    }

    #[test]
    fn rejects_garbage() {
        assert!(super::decode_ani(b"RIFF\x04\0\0\0ACON").is_err());
        assert!(super::decode_ani(b"not an ani").is_err());
    }
}

/// Çözülmüş .ani: kareler ve oynatma sırası (kare indeksi, süre ms).
pub struct AniFrames {
    pub frames: Vec<RgbaImage>,
    pub steps: Vec<(usize, f64)>,
}

/// .ani (RIFF/ACON) dosyasını önizleme için çözer: her `icon` parçası bir .cur/.ico'dur.
/// `seq ` varsa adımlar onun sırasıdır; `rate` adım başına süredir (yoksa `anih` varsayılanı).
pub fn decode_ani(buf: &[u8]) -> Result<AniFrames> {
    if !rbxcs_core::pack_format::is_valid_ani_structure(buf) {
        return Err(Error::new("Geçersiz ya da bozuk ANI dosyası."));
    }
    let len = buf.len();
    let (mut jif, mut rate, mut seq, mut icons) = (0u32, Vec::new(), Vec::new(), Vec::new());
    let mut pos = 12usize;
    while pos + 8 <= len {
        let id = &buf[pos..pos + 4];
        let size = u32le(buf, pos + 4) as usize;
        let start = pos + 8;
        if start + size > len {
            break;
        }
        match id {
            b"anih" if size >= 36 => jif = u32le(buf, start + 28),
            b"rate" => rate.extend((0..size / 4).map(|i| u32le(buf, start + i * 4))),
            b"seq " => seq.extend((0..size / 4).map(|i| u32le(buf, start + i * 4) as usize)),
            b"LIST" if size >= 4 && &buf[start..start + 4] == b"fram" => {
                let (mut sub, end) = (start + 4, start + size);
                while sub + 8 <= end {
                    let ss = u32le(buf, sub + 4) as usize;
                    if sub + 8 + ss > end {
                        break;
                    }
                    if &buf[sub..sub + 4] == b"icon" && icons.len() < 512 {
                        icons.push(&buf[sub + 8..sub + 8 + ss]);
                    }
                    sub += 8 + ss + (ss % 2);
                }
            }
            _ => {}
        }
        pos = start + size + (size % 2);
    }
    // Çözülemeyen kareler atlanır; indeksler kaymasın diye eşleme tutulur.
    let mut frames = Vec::new();
    let frame_of: Vec<Option<usize>> = icons
        .iter()
        .map(|d| {
            decode_cur_or_ico(d).ok().map(|img| {
                frames.push(img);
                frames.len() - 1
            })
        })
        .collect();
    if frames.is_empty() {
        return Err(Error::new("ANI içinde çözülebilen kare yok."));
    }
    let ms = |j: u32| (if j == 0 { 4 } else { j }) as f64 * 1000.0 / 60.0;
    let order: Vec<usize> = if seq.is_empty() { (0..frame_of.len()).collect() } else { seq };
    let mut steps: Vec<(usize, f64)> = order
        .iter()
        .enumerate()
        .filter_map(|(k, &i)| frame_of.get(i).copied().flatten().map(|f| (f, ms(rate.get(k).copied().unwrap_or(jif)))))
        .collect();
    if steps.is_empty() {
        steps = (0..frames.len()).map(|f| (f, ms(jif))).collect();
    }
    Ok(AniFrames { frames, steps })
}

fn decode_dib(d: &[u8]) -> Result<RgbaImage> {
    let header_size = u32le(d, 0) as i32 as i64;
    let width = u32le(d, 4) as i32 as i64;
    let raw_height = u32le(d, 8) as i32 as i64;
    let height = raw_height.abs() / 2; // AND maskesi yüzünden iki katı
    let bit_count = u16le(d, 14) as i64;
    let compression = u32le(d, 16);
    if width <= 0 || height <= 0 || width > 1024 || height > 1024 {
        return Err(Error::new("Geçersiz görsel boyutu"));
    }
    if compression != 0 {
        return Err(Error::new("Sıkıştırılmış .cur/.ico dosyaları desteklenmiyor"));
    }
    let palette: Option<Vec<[u8; 3]>> = (bit_count <= 8).then(|| {
        (0..1i64 << bit_count)
            .map(|i| {
                let o = header_size + i * 4;
                if o + 3 < d.len() as i64 { [at(d, o + 2), at(d, o + 1), at(d, o)] } else { [0, 0, 0] }
            })
            .collect()
    });
    let xor_start = header_size + palette.as_ref().map_or(0, |p| p.len() as i64 * 4);
    let row_xor = (bit_count * width + 31) / 32 * 4;
    let and_start = xor_start + row_xor * height;
    let row_and = (width + 31) / 32 * 4;

    let (w, h) = (width as usize, height as usize);
    let mut img = RgbaImage::new(w, h);
    for y in 0..height {
        let src_y = height - 1 - y; // DIB satırları alttan üste
        let row_off = xor_start + src_y * row_xor;
        let and_off = and_start + src_y * row_and;
        for x in 0..width {
            let (mut r, mut g, mut b, mut a) = (0u8, 0u8, 0u8, 255u8);
            if bit_count == 32 {
                let o = row_off + x * 4;
                (b, g, r, a) = (at(d, o), at(d, o + 1), at(d, o + 2), at(d, o + 3));
            } else if bit_count == 24 {
                let o = row_off + x * 3;
                (b, g, r) = (at(d, o), at(d, o + 1), at(d, o + 2));
            } else if let Some(pal) = &palette {
                let v = at(d, row_off + x * bit_count / 8) as usize;
                let idx = match bit_count {
                    8 => v,
                    4 => if x % 2 == 0 { v >> 4 } else { v & 0x0F },
                    1 => (v >> (7 - x % 8)) & 1,
                    _ => 0,
                };
                [r, g, b] = pal.get(idx).copied().unwrap_or([0, 0, 0]);
            }
            if bit_count != 32 && (at(d, and_off + x / 8) >> (7 - x % 8)) & 1 == 1 {
                a = 0;
            }
            let di = (y as usize * w + x as usize) * 4;
            img.px[di..di + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    Ok(img)
}

// =================================================================== İmleç düzenleyicisi
pub const EDITOR_SIZE: usize = 64;

pub fn export_size_for(kind: &str) -> usize {
    if kind == "shiftlock" { 32 } else { EDITOR_SIZE }
}

pub type Rgb = [u8; 3];

#[derive(Clone, Debug)]
pub struct EditorState {
    pub kind: String,
    pub img: std::sync::Arc<RgbaImage>,
    pub scale: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    /// Renk değişikliği; `None` = orijinal renkler.
    pub recolor: Option<Recolor>,
    pub outline: Option<(Rgb, i32)>,
    pub shadow: Option<(Rgb, i32)>,
}

impl EditorState {
    pub fn new(kind: &str, img: RgbaImage) -> Self {
        EditorState {
            kind: kind.into(),
            img: std::sync::Arc::new(img),
            scale: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            recolor: None,
            outline: None,
            shadow: None,
        }
    }
}

fn rnd(v: f64) -> f64 {
    v.round_ties_even()
}

/// canvas.drawImage(img, x, y, w, h) — imageSmoothingEnabled = false, source-over.
pub fn draw_image_nearest(dst: &mut RgbaImage, src: &RgbaImage, x: f64, y: f64, w: f64, h: f64) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let x0 = (x.floor() as i64).max(0);
    let y0 = (y.floor() as i64).max(0);
    let x1 = (dst.w as i64).min((x + w).ceil() as i64);
    let y1 = (dst.h as i64).min((y + h).ceil() as i64);
    for dy in y0..y1 {
        let fy = (dy as f64 + 0.5 - y) / h;
        if !(0.0..1.0).contains(&fy) {
            continue;
        }
        let sy = (src.h - 1).min((fy * src.h as f64) as usize);
        for dx in x0..x1 {
            let fx = (dx as f64 + 0.5 - x) / w;
            if !(0.0..1.0).contains(&fx) {
                continue;
            }
            let sx = (src.w - 1).min((fx * src.w as f64) as usize);
            let si = (sy * src.w + sx) * 4;
            let di = (dy as usize * dst.w + dx as usize) * 4;
            let s = [src.px[si], src.px[si + 1], src.px[si + 2], src.px[si + 3]];
            blend_over(&mut dst.px, di, s[0], s[1], s[2], s[3]);
        }
    }
}

fn blend_over(d: &mut [u8], i: usize, r: u8, g: u8, b: u8, a: u8) {
    if a == 0 {
        return;
    }
    let da = d[i + 3];
    if a == 255 || da == 0 {
        d[i..i + 4].copy_from_slice(&[r, g, b, a]);
        return;
    }
    let sa = a as f64 / 255.0;
    let d_a = da as f64 / 255.0;
    let oa = sa + d_a * (1.0 - sa);
    let mix = |s: u8, t: u8| rnd((s as f64 * sa + t as f64 * d_a * (1.0 - sa)) / oa) as u8;
    d[i] = mix(r, d[i]);
    d[i + 1] = mix(g, d[i + 1]);
    d[i + 2] = mix(b, d[i + 2]);
    d[i + 3] = rnd(oa * 255.0) as u8;
}

/// src'yi (ox, oy) kaydırarak dst üstüne bindirir (globalAlpha ile).
fn draw_offset(dst: &mut RgbaImage, src: &RgbaImage, ox: i64, oy: i64, alpha: f64) {
    for y in 0..src.h as i64 {
        let ty = y + oy;
        if ty < 0 || ty >= dst.h as i64 {
            continue;
        }
        for x in 0..src.w as i64 {
            let tx = x + ox;
            if tx < 0 || tx >= dst.w as i64 {
                continue;
            }
            let si = (y as usize * src.w + x as usize) * 4;
            let a = rnd(src.px[si + 3] as f64 * alpha) as u8;
            let di = (ty as usize * dst.w + tx as usize) * 4;
            blend_over(&mut dst.px, di, src.px[si], src.px[si + 1], src.px[si + 2], a);
        }
    }
}

// ---------- renklendirme ----------
pub fn hsl_to_rgb(h: f64, s: f64, l: f64) -> Rgb {
    let (r, g, b) = if s == 0.0 {
        (l, l, l)
    } else {
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        (hue2rgb(p, q, h + 1.0 / 3.0), hue2rgb(p, q, h), hue2rgb(p, q, h - 1.0 / 3.0))
    };
    [rnd(r * 255.0) as u8, rnd(g * 255.0) as u8, rnd(b * 255.0) as u8]
}

fn hue2rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 0.5 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

/// Renk değiştirme yöntemi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    /// İmleci seçilen renge boyar; gölgelendirme ve siyah kontur korunur, beyaz imleçler de
    /// boyanır (en açık ton seçilen renk olur).
    Paint,
    /// Renkleri ton çemberinde kaydırır; doygunluk ve parlaklık korunur (renkli imleçler için,
    /// beyaz/gri değişmez).
    Hue,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recolor {
    pub mode: ColorMode,
    /// `Paint` için hedef renk.
    pub color: Rgb,
    /// `Hue` için kaydırma (derece).
    pub hue: i32,
    /// 0..=1: orijinalle karışım oranı.
    pub strength: f64,
}

impl Default for Recolor {
    fn default() -> Self {
        Recolor { mode: ColorMode::Paint, color: [0xE1, 0x1D, 0x48], hue: 0, strength: 1.0 }
    }
}

fn luma(p: &[u8; 4]) -> f64 {
    (0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64) / 255.0
}

pub fn rgb_to_hsl(c: [u8; 3]) -> (f64, f64, f64) {
    let [r, g, b] = c.map(|v| v as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

/// Görseli `rc`'ye göre yeniden renklendirir.
pub fn recolor(img: &mut RgbaImage, rc: &Recolor) {
    let strength = rc.strength.clamp(0.0, 1.0);
    if strength <= 0.0 {
        return;
    }
    let px = img.px.as_chunks_mut::<4>().0;
    // Boya: parlaklık en açık piksele göre normalize edilir (beyaz → tam hedef renk). Neredeyse
    // tamamen koyu bir imleçte koyuluk dolgu sayılır, yoksa hiçbir şey boyanmazdı.
    let ymax = px.iter().filter(|p| p[3] > 32).map(luma).fold(0.0f64, f64::max);
    let dark = ymax < 0.1;
    let shift = rc.hue.rem_euclid(360) as f64 / 360.0;
    for p in px.iter_mut() {
        if p[3] == 0 {
            continue;
        }
        let target = match rc.mode {
            ColorMode::Paint => {
                let y = luma(p);
                let l = if dark { 1.0 - y } else { (y / ymax).min(1.0) };
                rc.color.map(|c| (c as f64 * l).round().clamp(0.0, 255.0) as u8)
            }
            ColorMode::Hue => {
                let (h, sat, l) = rgb_to_hsl([p[0], p[1], p[2]]);
                if sat < 0.02 {
                    [p[0], p[1], p[2]]
                } else {
                    hsl_to_rgb((h + shift).fract(), sat, l)
                }
            }
        };
        for i in 0..3 {
            p[i] = (p[i] as f64 + (target[i] as f64 - p[i] as f64) * strength).round() as u8;
        }
    }
}

pub fn recolored(src: &RgbaImage, rc: &Recolor) -> RgbaImage {
    let mut c = src.clone();
    recolor(&mut c, rc);
    c
}

// ---------- kontur / gölge ----------
fn tinted_mask(layer: &RgbaImage, c: Rgb) -> RgbaImage {
    let mut m = RgbaImage::new(layer.w, layer.h);
    for (dst, src) in m.px.as_chunks_mut::<4>().0.iter_mut().zip(layer.px.as_chunks::<4>().0) {
        if src[3] != 0 {
            dst.copy_from_slice(&[c[0], c[1], c[2], src[3]]);
        }
    }
    m
}

pub fn apply_effects(layer: RgbaImage, st: &EditorState, out_scale: f64) -> RgbaImage {
    if st.outline.is_none() && st.shadow.is_none() {
        return layer;
    }
    let mut output = RgbaImage::new(layer.w, layer.h);
    if let Some((color, thickness)) = st.shadow {
        let th = (rnd(thickness as f64 * out_scale) as i64).max(1);
        draw_offset(&mut output, &tinted_mask(&layer, color), th, th, 0.5);
    }
    if let Some((color, thickness)) = st.outline {
        let th = (rnd(thickness as f64 * out_scale) as i64).max(1);
        let mask = tinted_mask(&layer, color);
        for i in 0..16 {
            let a = i as f64 / 16.0 * std::f64::consts::PI * 2.0;
            draw_offset(&mut output, &mask, rnd(a.cos() * th as f64) as i64, rnd(a.sin() * th as f64) as i64, 1.0);
        }
    }
    draw_offset(&mut output, &layer, 0, 0, 1.0);
    output
}

/// Görselin ortalama parlaklığına göre kontrast kontur rengi (siyah/beyaz).
pub fn contrast_color_for(layer: &RgbaImage) -> Rgb {
    let (mut sum, mut n) = (0.0, 0usize);
    for p in layer.px.as_chunks::<4>().0 {
        if p[3] > 32 {
            sum += 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
            n += 1;
        }
    }
    if n > 0 && sum / n as f64 > 128.0 { [0, 0, 0] } else { [255, 255, 255] }
}

/// Editör durumuna göre yalnızca imleç katmanını çizer. Durum her zaman 64 birimlik editör
/// uzayında tutulur; `out_size` farklıysa orantılı ölçeklenir.
pub fn render_layer(st: &EditorState, out_size: usize) -> RgbaImage {
    let mut layer = RgbaImage::new(out_size, out_size);
    let img = &*st.img;
    let es = EDITOR_SIZE as f64;
    let out_scale = out_size as f64 / es;
    let base_ratio = (es / img.w as f64).min(es / img.h as f64);
    let ratio = base_ratio * st.scale * out_scale;
    let (w, h) = (img.w as f64 * ratio, img.h as f64 * ratio);
    let x = (out_size as f64 - w) / 2.0 + st.offset_x * out_scale;
    let y = (out_size as f64 - h) / 2.0 + st.offset_y * out_scale;
    draw_image_nearest(&mut layer, img, x, y, w, h);
    if let Some(rc) = &st.recolor {
        recolor(&mut layer, rc);
    }
    apply_effects(layer, st, out_scale)
}

// ---------- alfa sınırları / referans hizalama ----------
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub min_x: i64,
    pub min_y: i64,
    pub max_x: i64,
    pub max_y: i64,
    pub canvas: i64,
}

impl Bounds {
    pub fn width(&self) -> i64 {
        self.max_x - self.min_x + 1
    }
    pub fn height(&self) -> i64 {
        self.max_y - self.min_y + 1
    }
}

pub fn alpha_bounds(img: &RgbaImage, threshold: u8) -> Option<Bounds> {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (img.w as i64, img.h as i64, -1i64, -1i64);
    for y in 0..img.h {
        for x in 0..img.w {
            if img.px[(y * img.w + x) * 4 + 3] > threshold {
                let (x, y) = (x as i64, y as i64);
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    (max_x >= 0).then_some(Bounds { min_x, min_y, max_x, max_y, canvas: 0 })
}

/// Uygulamayla gelen gerçek Roblox PNG'lerinden açılışta ölçülür; okunamazsa bunlar kullanılır.
fn fallback(kind: &str) -> Bounds {
    let (min_x, min_y, max_x, max_y, canvas) = match kind {
        "click" => (24, 32, 44, 59, 64),
        "text" => (29, 21, 35, 42, 64),
        "shiftlock" => (0, 0, 31, 31, 32),
        _ => (29, 32, 45, 57, 64),
    };
    Bounds { min_x, min_y, max_x, max_y, canvas }
}

fn reference() -> &'static RwLock<HashMap<String, Bounds>> {
    static R: OnceLock<RwLock<HashMap<String, Bounds>>> = OnceLock::new();
    R.get_or_init(|| RwLock::new(detector::KINDS.iter().map(|k| (k.to_string(), fallback(k))).collect()))
}

/// Gömülü orijinal Roblox imleçlerinden referans sınırlarını ölçer.
pub fn load_reference_profiles() {
    for (kind, file) in detector::TARGETS {
        let p = config::paths().bundled_originals.join(file);
        let Ok(img) = load_file(&p) else { continue };
        if let Some(mut b) = alpha_bounds(&img, 8) {
            b.canvas = export_size_for(kind) as i64;
            reference().write().unwrap_or_else(|e| e.into_inner()).insert(kind.to_string(), b);
        }
    }
}

/// "Otomatik Sığdır": görünür içeriği Roblox'un varsayılan imlecinin kapladığı alana oturtur.
/// Dönüş: (ölçek, kaydırma x, kaydırma y).
pub fn scale_and_align_to_reference(kind: &str, img: &RgbaImage) -> (f64, f64, f64) {
    let ref_b = reference().read().unwrap_or_else(|e| e.into_inner()).get(kind).copied().unwrap_or_else(|| fallback("arrow"));
    let es = EDITOR_SIZE as f64;
    let canvas = if ref_b.canvas > 0 { ref_b.canvas as f64 } else { export_size_for(kind) as f64 };
    let factor = es / canvas;
    let (ref_min_x, ref_min_y) = (ref_b.min_x as f64 * factor, ref_b.min_y as f64 * factor);
    let (ref_w, ref_h) = (ref_b.width() as f64 * factor, ref_b.height() as f64 * factor);

    let Some(bb) = alpha_bounds(img, 8) else { return (1.0, 0.0, 0.0) };
    let base_ratio = (es / img.w as f64).min(es / img.h as f64);
    let fit_ratio = (ref_w / bb.width() as f64).min(ref_h / bb.height() as f64);
    let scale = (fit_ratio / base_ratio).clamp(0.05, 3.0);
    let ratio = base_ratio * scale;
    let left = (es - img.w as f64 * ratio) / 2.0;
    let top = (es - img.h as f64 * ratio) / 2.0;
    (scale, ref_min_x - (left + bb.min_x as f64 * ratio), ref_min_y - (top + bb.min_y as f64 * ratio))
}

/// "Sadece Ortala": görünür içeriğin merkezini tuvalin merkezine taşır.
pub fn smart_center(img: &RgbaImage, scale: f64) -> (f64, f64) {
    let Some(b) = alpha_bounds(img, 8) else { return (0.0, 0.0) };
    let es = EDITOR_SIZE as f64;
    let ratio = (es / img.w as f64).min(es / img.h as f64) * scale;
    let cx = (b.min_x + b.max_x + 1) as f64 / 2.0 * ratio;
    let cy = (b.min_y + b.max_y + 1) as f64 / 2.0 * ratio;
    (es / 2.0 - ((es - img.w as f64 * ratio) / 2.0 + cx), es / 2.0 - ((es - img.h as f64 * ratio) / 2.0 + cy))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, c: [u8; 4]) -> RgbaImage {
        RgbaImage::from_raw(w, h, c.repeat(w * h))
    }

    #[test]
    fn png_roundtrip() {
        let img = solid(3, 2, [10, 20, 30, 200]);
        let png = img.to_png().unwrap();
        assert!(rbxcs_core::pngzip::has_png_signature(&png));
        assert_eq!(decode(&png).unwrap(), img);
    }

    #[test]
    fn ico_dib_32bit_and_24bit_mask() {
        // 2x2, 32 bit DIB: satırlar alttan üste.
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&2i32.to_le_bytes());
        dib.extend_from_slice(&4i32.to_le_bytes()); // AND maskesiyle iki kat
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&32u16.to_le_bytes());
        dib.extend_from_slice(&[0u8; 24]);
        // alt satır: mavi, yeşil ; üst satır: kırmızı, yarı saydam beyaz (BGRA)
        dib.extend_from_slice(&[255, 0, 0, 255, 0, 255, 0, 255]);
        dib.extend_from_slice(&[0, 0, 255, 255, 255, 255, 255, 128]);
        dib.extend_from_slice(&[0u8; 8]); // AND maskesi
        let mut ico = vec![0, 0, 1, 0, 1, 0];
        ico.extend_from_slice(&[2, 2, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(&dib);
        let img = decode_cur_or_ico(&ico).unwrap();
        assert_eq!((img.w, img.h), (2, 2));
        assert_eq!(&img.px[0..4], &[255, 0, 0, 255]); // üst-sol kırmızı
        assert_eq!(&img.px[4..8], &[255, 255, 255, 128]);
        assert_eq!(&img.px[8..12], &[0, 0, 255, 255]); // alt-sol mavi
        assert!(decode_cur_or_ico(&[0, 0, 3, 0, 1, 0]).is_err());
    }

    #[test]
    fn blend_and_render() {
        let mut d = vec![0, 0, 255, 255];
        blend_over(&mut d, 0, 255, 0, 0, 128);
        // C#: round((255*0.50196)/1) = 128, mavi round(255*1*(1-0.50196)) = 127
        assert_eq!(d, vec![128, 0, 127, 255]);

        let st = EditorState::new("arrow", solid(32, 32, [255, 255, 255, 255]));
        let out = render_layer(&st, 64);
        assert_eq!(alpha_bounds(&out, 8), Some(Bounds { min_x: 0, min_y: 0, max_x: 63, max_y: 63, canvas: 0 }));
        let small = render_layer(&EditorState { scale: 0.5, ..st.clone() }, 32);
        assert_eq!(alpha_bounds(&small, 8), Some(Bounds { min_x: 8, min_y: 8, max_x: 23, max_y: 23, canvas: 0 }));
    }

    #[test]
    fn colorize_and_contrast() {
        assert_eq!(hsl_to_rgb(0.0, 0.6, 0.5), [204, 51, 51]);
        assert_eq!(hsl_to_rgb(0.5, 0.0, 0.5), [128, 128, 128]);
        // Boya: beyaz tam hedef renge döner, siyah kontur siyah kalır, gri gölge koyu ton olur.
        let mut img = RgbaImage::new(3, 1);
        img.px.copy_from_slice(&[255, 255, 255, 255, 0, 0, 0, 255, 128, 128, 128, 255]);
        let red = Recolor { color: [200, 20, 40], ..Recolor::default() };
        let c = recolored(&img, &red);
        assert_eq!(&c.px[0..4], &[200, 20, 40, 255]);
        assert_eq!(&c.px[4..8], &[0, 0, 0, 255]);
        assert_eq!(&c.px[8..12], &[100, 10, 20, 255]);
        // Yarım güç orijinalle karışır.
        let half = recolored(&img, &Recolor { strength: 0.5, ..red });
        assert_eq!(&half.px[0..4], &[228, 138, 148, 255]);
        // Tamamen siyah imleç de boyanır.
        assert_eq!(&recolored(&solid(1, 1, [0, 0, 0, 255]), &red).px, &[200, 20, 40, 255]);
        // Ton kaydır: renk döner, beyaz değişmez.
        let hue = Recolor { mode: ColorMode::Hue, hue: 120, ..Recolor::default() };
        assert_eq!(&recolored(&solid(1, 1, [255, 0, 0, 255]), &hue).px, &[0, 255, 0, 255]);
        assert_eq!(&recolored(&solid(1, 1, [255, 255, 255, 255]), &hue).px, &[255, 255, 255, 255]);
        let (h, s2, l) = rgb_to_hsl([0, 0, 255]);
        assert!((h - 2.0 / 3.0).abs() < 1e-9 && (s2 - 1.0).abs() < 1e-9 && (l - 0.5).abs() < 1e-9);
        assert_eq!(contrast_color_for(&solid(2, 2, [250, 250, 250, 255])), [0, 0, 0]);
        assert_eq!(contrast_color_for(&solid(2, 2, [5, 5, 5, 255])), [255, 255, 255]);
    }

    #[test]
    fn effects_grow_bounds() {
        let mut img = RgbaImage::new(16, 16);
        for y in 6..10 {
            for x in 6..10 {
                let i = (y * 16 + x) * 4;
                img.px[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let st = EditorState { outline: Some(([0, 0, 0], 2)), ..EditorState::new("arrow", img.clone()) };
        let out = render_layer(&st, 64);
        let plain = render_layer(&EditorState::new("arrow", img), 64);
        let (a, b) = (alpha_bounds(&out, 8).unwrap(), alpha_bounds(&plain, 8).unwrap());
        assert_eq!((a.min_x, a.max_x), (b.min_x - 2, b.max_x + 2));
    }

    #[test]
    fn auto_fit_matches_reference_box() {
        let img = solid(100, 100, [0, 0, 0, 255]);
        let (scale, ox, oy) = scale_and_align_to_reference("arrow", &img);
        let st = EditorState { scale, offset_x: ox, offset_y: oy, ..EditorState::new("arrow", img.clone()) };
        let b = alpha_bounds(&render_layer(&st, 64), 8).unwrap();
        let r = fallback("arrow");
        assert!((b.min_x - r.min_x).abs() <= 1 && (b.min_y - r.min_y).abs() <= 1, "{b:?}");
        let (cx, cy) = smart_center(&img, 0.5);
        assert!(cx.abs() < 1e-9 && cy.abs() < 1e-9);
    }
}
