//! Tema (C# `ThemeManager` + `Theme.xaml`): vurgu paletleri, sabit renkler ve yazı tipleri.

use std::sync::{Arc, RwLock};

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, RichText};

#[derive(Clone, Copy)]
pub struct Palette {
    pub accent: Color32,
    pub hi: Color32,
    pub lo: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub const PALETTES: [(&str, Palette); 5] = [
    ("blue", Palette { accent: hex(0x3B82F6), hi: hex(0x93C5FD), lo: hex(0x1D4ED8) }),
    ("purple", Palette { accent: hex(0xA855F7), hi: hex(0xD8B4FE), lo: hex(0x7E22CE) }),
    ("red", Palette { accent: hex(0xE11D48), hi: hex(0xFB7185), lo: hex(0xBE123C) }),
    ("pink", Palette { accent: hex(0xEC4899), hi: hex(0xF9A8D4), lo: hex(0xDB2777) }),
    ("yellow", Palette { accent: hex(0xEAB308), hi: hex(0xFDE047), lo: hex(0xCA8A04) }),
];

/// "Sistem" teması: Windows'un vurgu rengini izler.
pub const SYSTEM: &str = "system";

static ACTIVE: RwLock<(&str, Palette)> = RwLock::new(("red", PALETTES[2].1));

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Tek bir renkten palet: çok koyu ya da çok açık sistem renkleri koyu zeminde okunur olacak
/// şekilde orta tona çekilir.
pub fn palette_from(c: Color32) -> Palette {
    let luma = 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
    let accent = if luma < 70.0 {
        mix(c, Color32::WHITE, 0.35)
    } else if luma > 200.0 {
        mix(c, Color32::BLACK, 0.3)
    } else {
        c
    };
    Palette { accent, hi: mix(accent, Color32::WHITE, 0.45), lo: mix(accent, Color32::BLACK, 0.25) }
}

/// Windows vurgu renginden palet (okunamazsa `None`).
pub fn system_palette() -> Option<Palette> {
    rbxcs_native::system::accent_color().map(|[r, g, b]| palette_from(Color32::from_rgb(r, g, b)))
}

pub fn apply(name: &str) {
    let next = if name == SYSTEM {
        system_palette().map(|p| (SYSTEM, p))
    } else {
        PALETTES.iter().find(|(n, _)| *n == name).copied()
    };
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = next.unwrap_or(PALETTES[2]);
}

pub fn current_name() -> &'static str {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).0
}

fn pal() -> Palette {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).1
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub const fn argb(a: u8, r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, a)
}

pub fn accent() -> Color32 {
    pal().accent
}
pub fn accent_hi() -> Color32 {
    pal().hi
}
pub fn accent_lo() -> Color32 {
    pal().lo
}
pub fn accent_soft() -> Color32 {
    with_alpha(pal().accent, 0x40)
}
pub fn accent_faint() -> Color32 {
    with_alpha(pal().accent, 0x1A)
}
pub fn accent_border() -> Color32 {
    with_alpha(pal().hi, 0xD9)
}
/// Birincil düğme dolgusu (C#'taki B3→66 gradyanın ortalaması).
pub fn accent_fill() -> (Color32, Color32) {
    (with_alpha(pal().accent, 0xB3), with_alpha(pal().accent, 0x66))
}

// Köşe yuvarlaklığı ölçeği (CarlUI ilkesi: içteki köşe dıştakinden küçüktür).
/// Düğme, giriş alanı, açılır menü, küçük kutular.
pub const R_CONTROL: u8 = 10;
/// Kart içindeki önizleme sahneleri.
pub const R_INNER: u8 = 10;
/// Kartlar ve seçilebilir kutucuklar.
pub const R_CARD: u8 = 14;
/// Paneller, ayar bölümleri ve diyaloglar.
pub const R_PANEL: u8 = 18;

pub const TEXT: Color32 = hex(0xFAFAFA);
pub const MUTED: Color32 = hex(0xA1A1AA);
pub const LINE: Color32 = argb(0x1A, 0xFF, 0xFF, 0xFF);
pub const HOVER: Color32 = argb(0x14, 0xFF, 0xFF, 0xFF);
pub const CARD: Color32 = argb(0x73, 0, 0, 0);
pub const FIELD: Color32 = argb(0x99, 0, 0, 0);
pub const OK: Color32 = hex(0x4ADE80);
pub const BAD: Color32 = hex(0xF43F5E);
pub const WARN: Color32 = hex(0xFBBF24);
pub const AMBER: Color32 = hex(0xFCD34D);
pub const GLASS: (Color32, Color32) = (argb(0xC7, 0x0C, 0x08, 0x0A), argb(0xD1, 0x06, 0x04, 0x05));
pub const MODAL_BG: Color32 = argb(0xF2, 0x0B, 0x0B, 0x0F);
pub const WINDOW_BG: Color32 = hex(0x050203);
pub const POPUP_BG: Color32 = argb(0xF7, 0x10, 0x10, 0x14);

pub fn hex_color(s: &str) -> Option<Color32> {
    let h = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(h, 16).ok()?;
    match h.len() {
        6 => Some(hex(v)),
        8 => Some(argb((v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8)),
        _ => None,
    }
}

// ---------------------------------------------------------------- yazı tipleri

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum W {
    Regular,
    Semi,
    Bold,
}

pub fn font(size: f32, w: W) -> FontId {
    FontId::new(
        size,
        match w {
            W::Regular => FontFamily::Proportional,
            W::Semi => semibold(),
            W::Bold => bold(),
        },
    )
}

pub fn text(s: impl Into<String>, size: f32, w: W, color: Color32) -> RichText {
    RichText::new(s.into()).font(font(size, w)).color(color)
}

pub fn title(s: impl Into<String>, size: f32) -> RichText {
    text(s, size, W::Bold, TEXT)
}

pub fn muted(s: impl Into<String>, size: f32) -> RichText {
    text(s, size, W::Regular, MUTED)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::path::Path::new(r"C:\Windows\Fonts");
    let load = |f: &str| std::fs::read(dir.join(f)).ok();
    let mut add = |key: &str, file: &str| -> bool {
        match load(file) {
            Some(bytes) => {
                fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            None => false,
        }
    };
    let has_regular = add("segoe", "segoeui.ttf");
    let has_bold = add("segoe-bold", "segoeuib.ttf");
    let has_semi = add("segoe-semi", "seguisb.ttf");
    let has_sym = add("segoe-sym", "seguisym.ttf");
    let has_mono = add("consolas", "consola.ttf");

    let base = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let chain = |primary: Option<&str>| -> Vec<String> {
        let mut v = Vec::new();
        if let Some(p) = primary {
            v.push(p.to_string());
        }
        if has_regular && primary != Some("segoe") {
            v.push("segoe".into());
        }
        if has_sym {
            v.push("segoe-sym".into());
        }
        v.extend(base.iter().cloned());
        v
    };
    let regular = chain(has_regular.then_some("segoe"));
    let bold_chain = chain(has_bold.then_some("segoe-bold"));
    let semi_chain = chain(if has_semi { Some("segoe-semi") } else if has_bold { Some("segoe-bold") } else { None });
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(bold(), bold_chain);
    fonts.families.insert(semibold(), semi_chain);
    if has_mono {
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "consolas".into());
    }
    ctx.set_fonts(fonts);
}

/// Genel egui görünümü (koyu, Segoe UI boyutları, alan renkleri).
pub fn install_style(ctx: &egui::Context) {
    // Uygulama hep koyu: Windows açık temadaysa egui açık stile geçip açılır menüleri ve
    // metin kutularını açık renk çiziyordu (aşağıdaki ayarlar yalnızca etkin stile uygulanır).
    ctx.set_theme(egui::Theme::Dark);
    ctx.global_style_mut(|style| {
        use egui::TextStyle as T;
        style.text_styles = [
            (T::Small, FontId::proportional(11.0)),
            (T::Body, FontId::proportional(13.0)),
            (T::Button, FontId::proportional(13.0)),
            (T::Heading, FontId::new(18.0, bold())),
            (T::Monospace, FontId::monospace(12.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.slider_width = 220.0;
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = true;
        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.override_text_color = Some(TEXT);
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = MODAL_BG;
        v.extreme_bg_color = FIELD;
        v.text_edit_bg_color = Some(FIELD);
        v.window_stroke = egui::Stroke::new(1.0, LINE);
        v.window_corner_radius = egui::CornerRadius::same(12);
        v.menu_corner_radius = egui::CornerRadius::same(R_CONTROL);
        v.hyperlink_color = accent_hi();
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, LINE);
        v.widgets.inactive.bg_fill = argb(0x24, 0xFF, 0xFF, 0xFF);
        v.widgets.inactive.weak_bg_fill = argb(0x24, 0xFF, 0xFF, 0xFF);
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, LINE);
        v.widgets.inactive.corner_radius = egui::CornerRadius::same(R_CONTROL);
        v.widgets.hovered.corner_radius = egui::CornerRadius::same(R_CONTROL);
        v.widgets.active.corner_radius = egui::CornerRadius::same(R_CONTROL);
        v.widgets.hovered.weak_bg_fill = argb(0x33, 0xFF, 0xFF, 0xFF);
        v.widgets.hovered.bg_fill = argb(0x33, 0xFF, 0xFF, 0xFF);
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, argb(0x44, 0xFF, 0xFF, 0xFF));
        v.popup_shadow = egui::epaint::Shadow::NONE;
        v.window_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 30, spread: 0, color: argb(0x80, 0, 0, 0) };
    });
    refresh_accent(ctx);
}

/// Vurgu rengine bağlı egui ayarları (seçim, kaydırıcı, odak çizgisi).
pub fn refresh_accent(ctx: &egui::Context) {
    let a = accent();
    ctx.global_style_mut(|style| {
        let v = &mut style.visuals;
        v.selection.bg_fill = with_alpha(a, 0x80);
        v.selection.stroke = egui::Stroke::new(1.0, a);
        v.widgets.active.bg_fill = a;
        v.widgets.active.weak_bg_fill = with_alpha(a, 0x80);
        v.widgets.active.bg_stroke = egui::Stroke::new(1.0, a);
        v.hyperlink_color = accent_hi();
    });
}
