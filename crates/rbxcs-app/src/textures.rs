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

#[derive(Default)]
pub struct TexCache {
    map: HashMap<(PathBuf, u32, bool), Entry>,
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

    /// Belirli bir yolun önbelleğini düşürür (dosya yerinde yeniden yazıldığında).
    pub fn forget(&mut self, path: &Path) {
        self.map.retain(|k, _| k.0 != path);
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }
}
