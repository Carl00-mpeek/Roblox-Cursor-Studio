//! Dosya dokusu önbelleği: (yol, en büyük kenar, filtre) başına; dosyanın değişme zamanı ya da
//! boyutu değişince yeniden yüklenir (en fazla 1,5 sn'de bir denetlenir).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};

use crate::imaging::{self, RgbaImage};

struct Entry {
    stamp: Option<(SystemTime, u64)>,
    checked: Instant,
    tex: Option<TextureHandle>,
}

/// Kare dokuları, oynatma adımları (kare indeksi, süre ms) ve toplam süre.
type AniTex = (Vec<TextureHandle>, Vec<(usize, f64)>, f64);

struct AniEntry {
    stamp: Option<(SystemTime, u64)>,
    checked: Instant,
    /// Çözülemezse `None`.
    anim: Option<AniTex>,
}

#[derive(Default)]
pub struct TexCache {
    map: HashMap<(PathBuf, u32, bool), Entry>,
    ani: HashMap<(PathBuf, u32), AniEntry>,
}

fn shrink(img: RgbaImage, max_side: u32) -> RgbaImage {
    if max_side == 0 || (img.w as u32 <= max_side && img.h as u32 <= max_side) {
        return img;
    }
    let Some(buf) = image::RgbaImage::from_raw(img.w as u32, img.h as u32, img.px.clone()) else { return img };
    let small = image::DynamicImage::ImageRgba8(buf).thumbnail(max_side, max_side).into_rgba8();
    RgbaImage::from_raw(small.width() as usize, small.height() as usize, small.into_raw())
}

fn stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

pub fn to_color_image(img: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.w, img.h], &img.px)
}

pub fn opts(nearest: bool) -> TextureOptions {
    if nearest {
        TextureOptions::NEAREST
    } else {
        TextureOptions::LINEAR
    }
}

impl TexCache {
    /// Dosyayı doku olarak döndürür (boyut: doku pikseli).
    pub fn file(&mut self, ctx: &egui::Context, path: &Path, max_side: u32, nearest: bool) -> Option<(egui::TextureId, Vec2)> {
        let key = (path.to_path_buf(), max_side, nearest);
        let now = Instant::now();
        let reload = match self.map.get_mut(&key) {
            Some(e) if now.duration_since(e.checked).as_millis() < 1500 => false,
            Some(e) => {
                e.checked = now;
                stamp(path) != e.stamp
            }
            None => true,
        };
        if reload {
            let st = stamp(path);
            let tex = st.and_then(|_| imaging::load_for_display(path, max_side)).map(|img| {
                ctx.load_texture(format!("file:{}", path.display()), to_color_image(&img), opts(nearest))
            });
            self.map.insert(key.clone(), Entry { stamp: st, checked: now, tex });
        }
        let t = self.map.get(&key)?.tex.as_ref()?;
        Some((t.id(), t.size_vec2()))
    }

    /// .ani dosyasının o anki karesini döndürür (oynatılıyor; sıradaki kare için yeniden çizim ister).
    pub fn ani(&mut self, ctx: &egui::Context, path: &Path, max_side: u32) -> Option<(egui::TextureId, Vec2)> {
        const MAX_ANI_BYTES: u64 = 16 * 1024 * 1024;
        let key = (path.to_path_buf(), max_side);
        let now = Instant::now();
        let reload = match self.ani.get_mut(&key) {
            Some(e) if now.duration_since(e.checked).as_millis() < 1500 => false,
            Some(e) => {
                e.checked = now;
                stamp(path) != e.stamp
            }
            None => true,
        };
        if reload {
            let st = stamp(path);
            let anim = st
                .filter(|s| s.1 <= MAX_ANI_BYTES)
                .and_then(|_| std::fs::read(path).ok())
                .and_then(|b| imaging::decode_ani(&b).ok())
                .map(|a| {
                    let texs: Vec<TextureHandle> = a
                        .frames
                        .into_iter()
                        .enumerate()
                        .map(|(i, f)| ctx.load_texture(format!("ani:{}#{i}", path.display()), to_color_image(&shrink(f, max_side)), opts(true)))
                        .collect();
                    let total: f64 = a.steps.iter().map(|s| s.1).sum();
                    (texs, a.steps, total.max(1.0))
                });
            self.ani.insert(key.clone(), AniEntry { stamp: st, checked: now, anim });
        }
        let (texs, steps, total) = self.ani.get(&key)?.anim.as_ref()?;
        let t = (ctx.input(|i| i.time) * 1000.0) % total;
        let (mut acc, mut pick, mut left) = (0.0, steps[0].0, steps[0].1);
        for &(f, ms) in steps {
            if t < acc + ms {
                pick = f;
                left = acc + ms - t;
                break;
            }
            acc += ms;
        }
        if steps.len() > 1 {
            ctx.request_repaint_after(std::time::Duration::from_millis(left.ceil().max(10.0) as u64));
        }
        let tex = texs.get(pick)?;
        Some((tex.id(), tex.size_vec2()))
    }

    /// Belirli bir yolun önbelleğini düşürür (dosya yerinde yeniden yazıldığında).
    pub fn forget(&mut self, path: &Path) {
        self.map.retain(|k, _| k.0 != path);
        self.ani.retain(|k, _| k.0 != path);
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.ani.clear();
    }
}
