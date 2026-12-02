//! Düzenleyiciler (C# `UI/Editors.cs`): İmleç Düzenleyici, İmleç Rengi Değiştirici ve
//! Bağlamda Önizleme (sahte oyun sahnesinde gerçek piksel boyutunda deneme).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2};
use rbxcs_core::{config, cursor_manager, detector};

use crate::app::{dialog_actions, spawn, App, Dialog, DlgResult, ToastKind};
use crate::imaging::{self as ci, EditorState, RgbaImage};
use crate::loc::{cursor_name, t};
use crate::theme::{self, argb, W};
use crate::textures;
use crate::ui_kit::{self as k, Btn};

/// İşlenmiş PNG'yi CURRENT'a yazar (ve açıksa Geçmiş'e ekler).
fn save_processed(kind: &str, png: &[u8]) -> Result<(), String> {
    cursor_manager::validate_png(kind, png)?;
    let file = detector::target_file(kind).ok_or_else(|| format!("Bilinmeyen imleç türü: {kind}"))?;
    let dir = &config::paths().current;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(file), png).map_err(|e| e.to_string())?;
    let history = config::with(|c| !matches!(c.get("historyEnabled"), Some(serde_json::Value::Bool(false))));
    if history {
        if let Err(e) = cursor_manager::add_history_entry(kind, png) {
            config::log_error(&e.to_string());
        }
    }
    Ok(())
}

fn upload(ctx: &egui::Context, name: &str, img: &RgbaImage) -> TextureHandle {
    ctx.load_texture(name, textures::to_color_image(img), textures::opts(true))
}

fn rgb_color(c: ci::Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn load_active_images() -> BTreeMap<&'static str, RgbaImage> {
    let mut out = BTreeMap::new();
    let Some(dir) = detector::current() else { return out };
    for kind in detector::KINDS {
        if let Some(p) = detector::cursor_path(&dir, kind).filter(|p| p.is_file()) {
            if let Ok(img) = ci::load_file(&p) {
                out.insert(kind, img);
            }
        }
    }
    out
}

/// Hazır renkler (Boya modu). Beyaz da var: renkli bir imleci beyaza çevirmek için.
const PRESETS: [ci::Rgb; 9] = [
    [0xFF, 0xFF, 0xFF],
    [0xEF, 0x44, 0x44],
    [0xF9, 0x73, 0x16],
    [0xFA, 0xCC, 0x15],
    [0x22, 0xC5, 0x5E],
    [0x22, 0xD3, 0xEE],
    [0x3B, 0x82, 0xF6],
    [0x8B, 0x5C, 0xF6],
    [0xEC, 0x48, 0x99],
];

/// Renk değiştirme denetimleri (düzenleyici ve toplu renk değiştirici ortak). Değiştiyse `true`.
fn recolor_controls(ui: &mut Ui, id: &str, rc: &mut ci::Recolor) -> bool {
    let mut changed = false;
    let w = ui.available_width();
    let (paint, hue) = (t("recolor_paint"), t("recolor_hue"));
    let mut mode = usize::from(rc.mode == ci::ColorMode::Hue);
    let desc = if rc.mode == ci::ColorMode::Paint { "recolor_paint_desc" } else { "recolor_hue_desc" };
    let seg = ui.scope(|ui| k::segments(ui, id, &[paint.as_str(), hue.as_str()], &mut mode, w));
    if seg.inner {
        rc.mode = if mode == 0 { ci::ColorMode::Paint } else { ci::ColorMode::Hue };
        changed = true;
    }
    seg.response.on_hover_text(t(desc));
    ui.add_space(12.0);
    match rc.mode {
        ci::ColorMode::Paint => {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for c in PRESETS {
                    if k::swatch(ui, rgb_color(c), rc.color == c, 28.0).clicked() {
                        rc.color = c;
                        changed = true;
                    }
                }
                let mut custom = rgb_color(rc.color);
                let resp = egui::color_picker::color_edit_button_srgba(ui, &mut custom, egui::color_picker::Alpha::Opaque);
                if resp.on_hover_text(t("recolor_custom")).changed() {
                    rc.color = [custom.r(), custom.g(), custom.b()];
                    changed = true;
                }
            });
        }
        ci::ColorMode::Hue => {
            k::hue_strip(ui, w);
            ui.add_space(2.0);
            let mut h = rc.hue as f64;
            if k::slider(ui, &mut h, 0.0..=359.0, 1.0, w).changed() {
                rc.hue = h as i32;
                changed = true;
            }
        }
    }
    ui.add_space(10.0);
    // Güç: etiket, kaydırıcı ve değer tek satırda.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.label(theme::muted(t("recolor_strength"), 12.0));
        let mut st = rc.strength * 100.0;
        if k::slider(ui, &mut st, 0.0..=100.0, 5.0, (w - 110.0).max(80.0)).changed() {
            rc.strength = st / 100.0;
            changed = true;
        }
        ui.label(theme::muted(crate::loc::tf("recolor_strength_value", &[("n", &((rc.strength * 100.0).round() as i32))]), 12.0));
    });
    changed
}

fn group(ui: &mut Ui, title: &str, right: impl FnOnce(&mut Ui), body: impl FnOnce(&mut Ui)) {
    k::card(ui, 12.0, theme::R_CARD, None, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(theme::text(title, 13.0, W::Bold, theme::TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
        });
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        body(ui);
    });
    ui.add_space(10.0);
}

// =================================================================== İMLEÇ DÜZENLEYİCİ

pub struct Editor {
    st: EditorState,
    tex: Option<TextureHandle>,
    dirty: bool,
    off_x: String,
    off_y: String,
    effect_color: Color32,
    outline: bool,
    shadow: bool,
    thickness: f64,
    /// Renk anahtarı kapatılıp açılınca son ayar geri gelsin.
    last_recolor: ci::Recolor,
    help_open: bool,
    busy: Arc<AtomicBool>,
}

const VIEW: f32 = 256.0;

impl Editor {
    pub fn open(app: &mut App, kind: &str, path: &Path, autofit: bool) {
        let img = match ci::load_file(path) {
            Ok(i) => i,
            Err(e) => {
                let key = if ci::is_cur_or_ico(path) { "cursor_file_error" } else { "image_load_error" };
                app.toast(format!("{} {e}", t(key)), ToastKind::Error);
                return;
            }
        };
        if img.w < 1 || img.h < 1 {
            app.toast(t("image_invalid"), ToastKind::Error);
            return;
        }
        let mut ed = Editor {
            st: EditorState::new(kind, img),
            tex: None,
            dirty: true,
            off_x: "0".into(),
            off_y: "0".into(),
            effect_color: Color32::BLACK,
            outline: false,
            shadow: false,
            thickness: 2.0,
            last_recolor: ci::Recolor::default(),
            help_open: false,
            busy: Arc::new(AtomicBool::new(false)),
        };
        if autofit {
            ed.auto_fit();
        }
        ed.sync_offsets();
        app.open(ed);
    }

    fn auto_fit(&mut self) {
        let (s, ox, oy) = ci::scale_and_align_to_reference(&self.st.kind, &self.st.img);
        self.st.scale = s;
        self.st.offset_x = ox;
        self.st.offset_y = oy;
        self.dirty = true;
    }

    fn sync_offsets(&mut self) {
        self.off_x = format!("{}", self.st.offset_x.round() as i64);
        self.off_y = format!("{}", self.st.offset_y.round() as i64);
    }

    fn update_effects(&mut self) {
        let th = self.thickness as i32;
        let c = [self.effect_color.r(), self.effect_color.g(), self.effect_color.b()];
        self.st.outline = self.outline.then_some((c, th));
        self.st.shadow = self.shadow.then_some(([0, 0, 0], th));
        self.dirty = true;
    }

    fn left(&mut self, ui: &mut Ui) {
        let (stage, resp) = ui.allocate_exact_size(Vec2::splat(VIEW), Sense::drag());
        k::checker(ui.painter(), stage, VIEW / 8.0, 12);
        if self.dirty {
            self.dirty = false;
            let layer = ci::render_layer(&self.st, ci::EDITOR_SIZE);
            self.tex = Some(upload(ui.ctx(), "editor-preview", &layer));
        }
        if let Some(tex) = &self.tex {
            ui.painter().image(tex.id(), stage, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        ui.painter().rect_stroke(stage, theme::R_INNER, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
        let resp = resp.on_hover_cursor(CursorIcon::Move);
        if resp.dragged() {
            let d = resp.drag_delta();
            let f = ci::EDITOR_SIZE as f64 / VIEW as f64;
            self.st.offset_x += d.x as f64 * f;
            self.st.offset_y += d.y as f64 * f;
            self.dirty = true;
            self.sync_offsets();
        }
        ui.add_space(10.0);
        ui.label(theme::muted(t("editor_drag_hint"), 12.0));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (label, is_x) in [("offset_x", true), ("offset_y", false)] {
                ui.vertical(|ui| {
                    ui.label(theme::muted(t(label), 12.0));
                    let text = if is_x { &mut self.off_x } else { &mut self.off_y };
                    if k::input(ui, text, 90.0, "").changed() {
                        if let Ok(v) = text.trim().parse::<f64>() {
                            if is_x {
                                self.st.offset_x = v;
                            } else {
                                self.st.offset_y = v;
                            }
                            self.dirty = true;
                        }
                    }
                });
            }
        });
    }

    fn right(&mut self, ui: &mut Ui, app: &mut App) {
        // boyut
        let mut reset = false;
        group(
            ui,
            &t("size"),
            |ui| reset = k::button(ui, Btn::Flat, &t("reset_size")).clicked(),
            |ui| {
                let w = ui.available_width();
                if k::slider(ui, &mut self.st.scale, 0.4..=3.0, 0.05, w).changed() {
                    self.dirty = true;
                }
            },
        );
        if reset {
            self.st.scale = 1.0;
            self.dirty = true;
        }
        // konum
        group(ui, &t("editor_position"), |_| {}, |ui| {
            let w = ui.available_width();
            if k::button_ex(ui, Btn::PrimarySmall, Some("autofit"), &t("auto_fit"), None, vec2(w, 28.0)).clicked() {
                self.auto_fit();
                self.sync_offsets();
                app.ok(format!("{} ✓", t("cursor_auto_fit")));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let half = vec2((w - 6.0) / 2.0, 28.0);
                if k::button_ex(ui, Btn::Small, None, &t("center"), None, half).clicked() {
                    let (ox, oy) = ci::smart_center(&self.st.img, self.st.scale);
                    self.st.offset_x = ox;
                    self.st.offset_y = oy;
                    self.dirty = true;
                    self.sync_offsets();
                    app.ok(t("cursor_centered"));
                }
                if k::button_ex(ui, Btn::Small, None, &t("manual_center"), None, half).clicked() {
                    self.st.offset_x = 0.0;
                    self.st.offset_y = 0.0;
                    self.dirty = true;
                    self.sync_offsets();
                    app.ok(t("manual_center_done"));
                }
            });
        });
        // renk + efektler
        let mut recolor_on = self.st.recolor.is_some();
        let mut recolor_toggled = false;
        group(
            ui,
            &t("editor_color"),
            |ui| recolor_toggled = k::switch(ui, &mut recolor_on),
            |ui| {
                if let Some(rc) = self.st.recolor.as_mut() {
                    if recolor_controls(ui, "editor", rc) {
                        self.last_recolor = *rc;
                        self.dirty = true;
                    }
                    ui.add_space(12.0);
                }
                ui.label(theme::text(t("editor_effects"), 12.0, W::Semi, theme::TEXT));
                let mut fx = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    fx |= k::checkbox(ui, &mut self.outline, t("editor_outline"));
                    fx |= k::checkbox(ui, &mut self.shadow, t("editor_shadow"));
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.label(theme::muted(t("editor_effect_color"), 12.0));
                    fx |= egui::color_picker::color_edit_button_srgba(ui, &mut self.effect_color, egui::color_picker::Alpha::Opaque).changed();
                    ui.label(theme::muted(t("editor_effect_thickness"), 12.0));
                    fx |= k::slider(ui, &mut self.thickness, 1.0..=4.0, 1.0, 120.0).changed();
                });
                if k::button(ui, Btn::Small, &t("editor_access_preset")).clicked() {
                    let mut bare = self.st.clone();
                    bare.outline = None;
                    bare.shadow = None;
                    self.effect_color = rgb_color(ci::contrast_color_for(&ci::render_layer(&bare, ci::EDITOR_SIZE)));
                    self.outline = true;
                    self.thickness = 3.0;
                    self.st.scale = (self.st.scale * 1.1).min(3.0);
                    fx = true;
                    app.ok(t("editor_access_done"));
                }
                if fx {
                    self.update_effects();
                }
            },
        );
        if recolor_toggled {
            self.st.recolor = recolor_on.then_some(self.last_recolor);
            self.dirty = true;
        }
        // yardım
        let arrow = if self.help_open { "▾ " } else { "▸ " };
        if k::button(ui, Btn::Flat, &format!("{arrow}{}", t("editor_help_title"))).clicked() {
            self.help_open = !self.help_open;
        }
        if self.help_open {
            ui.add(egui::Label::new(theme::muted(t("editor_help"), 12.0)).wrap());
            ui.add(egui::Label::new(theme::muted(t("manual_center_help"), 12.0)).wrap());
        }
    }

    fn save(&mut self, app: &mut App) {
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let kind = self.st.kind.clone();
        let png = match ci::render_layer(&self.st, ci::export_size_for(&kind)).to_png() {
            Ok(p) => p,
            Err(e) => {
                self.busy.store(false, Ordering::SeqCst);
                app.error("save_error", e);
                return;
            }
        };
        let busy = self.busy.clone();
        let id = app.current_modal;
        spawn(
            {
                let kind = kind.clone();
                move || save_processed(&kind, &png).and_then(|_| cursor_manager::apply_current_to_roblox().map_err(|e| e.to_string()))
            },
            move |app, r| {
                busy.store(false, Ordering::SeqCst);
                match r {
                    Ok(_) => {
                        app.ok(format!("{} {} ✓", cursor_name(&kind), t("save")));
                        app.close_modal(id);
                        app.tex.clear();
                        app.refresh_all();
                    }
                    Err(e) => app.error("save_error", e),
                }
            },
        );
    }
}

impl Dialog for Editor {
    fn title(&self) -> String {
        format!("{} — {}", cursor_name(&self.st.kind), t("editor_title"))
    }
    fn width(&self) -> f32 {
        860.0
    }
    fn body(&mut self, ui: &mut Ui, app: &mut App) -> DlgResult {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(VIEW);
                self.left(ui);
            });
            ui.add_space(20.0);
            ui.vertical(|ui| self.right(ui, app));
        });
        DlgResult::Keep
    }
    fn has_footer(&self) -> bool {
        true
    }
    fn footer(&mut self, ui: &mut Ui, app: &mut App) -> DlgResult {
        let mut res = DlgResult::Keep;
        let busy = self.busy.load(Ordering::SeqCst);
        let mut save = false;
        dialog_actions(ui, |ui| {
            save = ui.add_enabled_ui(!busy, |ui| k::button(ui, Btn::Primary, &t("save"))).inner.clicked();
            if k::button(ui, Btn::Ghost, &t("cancel")).clicked() {
                res = DlgResult::Close;
            }
        });
        if save {
            self.save(app);
        }
        res
    }
}

// =================================================================== RENK DEĞİŞTİRİCİ

pub struct ColorChanger {
    images: BTreeMap<&'static str, RgbaImage>,
    previews: Vec<(&'static str, TextureHandle)>,
    rc: ci::Recolor,
    drawn: Option<ci::Recolor>,
    busy: Arc<AtomicBool>,
}

impl ColorChanger {
    pub fn open(app: &mut App) {
        let images = load_active_images();
        if images.is_empty() {
            app.info(t("color_changer_none"));
            return;
        }
        app.open(ColorChanger { images, previews: Vec::new(), rc: ci::Recolor::default(), drawn: None, busy: Arc::new(AtomicBool::new(false)) });
    }
}

impl Dialog for ColorChanger {
    fn title(&self) -> String {
        t("color_changer_title")
    }
    fn width(&self) -> f32 {
        560.0
    }
    fn body(&mut self, ui: &mut Ui, app: &mut App) -> DlgResult {
        if self.drawn != Some(self.rc) {
            self.drawn = Some(self.rc);
            let rc = self.rc;
            self.previews = self.images.iter().map(|(k, img)| (*k, upload(ui.ctx(), &format!("cc-{k}"), &ci::recolored(img, &rc)))).collect();
        }
        let previews = self.previews.clone();
        k::uniform_grid(ui, &previews, previews.len().max(1), 8.0, |ui, _, (kind, tex)| {
            k::card(ui, 8.0, theme::R_CARD, None, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                    k::checker(ui.painter(), r, 5.0, 8);
                    k::paint_fit(ui.painter(), tex.id(), tex.size_vec2(), r, Vec2::splat(52.0));
                    ui.add_space(4.0);
                    ui.label(theme::muted(cursor_name(kind), 12.0));
                });
            });
        });
        recolor_controls(ui, "bulk", &mut self.rc);
        let mut res = DlgResult::Keep;
        let busy = self.busy.load(Ordering::SeqCst);
        let mut apply = false;
        dialog_actions(ui, |ui| {
            apply = ui.add_enabled_ui(!busy, |ui| k::button(ui, Btn::Primary, &t("color_changer_apply"))).inner.clicked();
            if k::button(ui, Btn::Ghost, &t("cancel")).clicked() {
                res = DlgResult::Close;
            }
        });
        if apply && !self.busy.swap(true, Ordering::SeqCst) {
            let images = self.images.clone();
            let busy = self.busy.clone();
            let id = app.current_modal;
            let rc = self.rc;
            spawn(
                move || -> Result<(), String> {
                    for (kind, img) in &images {
                        let png = ci::recolored(img, &rc).to_png().map_err(|e| e.to_string())?;
                        save_processed(kind, &png)?;
                    }
                    cursor_manager::apply_current_to_roblox().map(|_| ()).map_err(|e| e.to_string())
                },
                move |app, r| {
                    busy.store(false, Ordering::SeqCst);
                    match r {
                        Ok(()) => {
                            app.ok(t("color_changer_applied"));
                            app.close_modal(id);
                            app.tex.clear();
                            app.refresh_all();
                        }
                        Err(e) => app.error("save_error", e),
                    }
                },
            );
        }
        res
    }
}

// =================================================================== BAĞLAMDA ÖNİZLEME

pub struct ContextPreview {
    images: BTreeMap<&'static str, (TextureHandle, Vec2)>,
    shift_lock: bool,
}

const SW: f32 = 980.0;
const SH: f32 = 560.0;

impl ContextPreview {
    pub fn open(app: &mut App) {
        let mut images = BTreeMap::new();
        if let Some(dir) = detector::current() {
            for kind in detector::KINDS {
                if let Some(img) = detector::cursor_path(&dir, kind).and_then(|p| ci::load_for_display(&p, 256)) {
                    let size = vec2(img.w as f32, img.h as f32);
                    images.insert(kind, (upload(&app.ctx, &format!("ctx-{kind}"), &img), size));
                }
            }
        }
        app.open(ContextPreview { images, shift_lock: false });
    }

    fn scene(&mut self, ui: &mut Ui, app: &mut App) {
        let w = ui.available_width();
        let s = w / SW;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, SH * s), Sense::click());
        let o = rect.min;
        let at = |x: f32, y: f32| -> Pos2 { pos2(o.x + x * s, o.y + y * s) };
        let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(at(x, y), vec2(w * s, h * s));
        let p = ui.painter_at(rect);
        let font = |size: f32, wt: W| theme::font(size * s, wt);
        let hex = |h: &str| theme::hex_color(h).unwrap_or(Color32::WHITE);

        let mouse = resp.hover_pos().map(|m| pos2(((m.x - o.x) / s).clamp(0.0, SW), ((m.y - o.y) / s).clamp(0.0, SH)));
        let inside = mouse.is_some();
        let play = Rect::from_min_size(pos2(410.0, 370.0), vec2(160.0, 56.0));
        let shift_r = Rect::from_min_size(pos2(900.0, 470.0), vec2(58.0, 58.0));
        let chat = Rect::from_min_size(pos2(22.0, 486.0), vec2(420.0, 48.0));
        let held = inside && ui.input(|i| i.modifiers.shift);
        if resp.clicked() {
            if let Some(m) = mouse {
                if shift_r.contains(m) {
                    self.shift_lock = !self.shift_lock;
                } else if play.contains(m) {
                    app.ok(t("context_play_toast"));
                }
            }
        }
        let shift = self.shift_lock || held;

        // gökyüzü
        let sky = [(0.0, Color32::from_rgb(0x18, 0x2b, 0x46)), (0.55, Color32::from_rgb(0x29, 0x44, 0x5a)), (1.0, Color32::from_rgb(0x18, 0x2a, 0x2d))];
        k::grid_overlay(&p, rect, 1, 32, |_, v| k::stops(&sky, v));
        // dağlar (dışbükey dörtgen dilimleri)
        let pts = [(0.0, 300.0), (120.0, 190.0), (225.0, 290.0), (345.0, 155.0), (500.0, 295.0), (640.0, 175.0), (790.0, 300.0), (900.0, 205.0), (SW, 295.0)];
        for pair in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            p.add(egui::Shape::convex_polygon(vec![at(x0, y0), at(x1, y1), at(x1, 301.0), at(x0, 301.0)], hex("#17283a"), Stroke::NONE));
        }
        p.rect_filled(r(0.0, 300.0, SW, SH - 300.0), 0, hex("#344c3c"));
        let grid = Stroke::new(1.0, argb(0x12, 0xFF, 0xFF, 0xFF));
        let mut x = -40.0;
        while x < SW + 80.0 {
            p.line_segment([at(x, 300.0), at(x + 70.0, SH)], grid);
            x += 52.0;
        }
        let mut y = 340.0;
        while y < SH {
            p.line_segment([at(0.0, y), at(SW, y)], grid);
            y += 42.0;
        }
        // üst çubuk
        p.rect_filled(r(0.0, 0.0, SW, 58.0), 0, argb(0xD1, 8, 12, 20));
        p.text(at(22.0, 10.0), Align2::LEFT_TOP, "RBX CURSOR TEST WORLD", font(15.0, W::Bold), Color32::WHITE);
        p.text(at(22.0, 32.0), Align2::LEFT_TOP, "Cursor preview • live", font(12.0, W::Regular), argb(0x8C, 0xFF, 0xFF, 0xFF));
        p.rect_filled(r(720.0, 12.0, 110.0, 34.0), 9.0 * s, argb(0xB3, 8, 12, 20));
        p.rect_filled(r(842.0, 12.0, 116.0, 34.0), 9.0 * s, argb(0xB3, 8, 12, 20));
        p.text(at(736.0, 20.0), Align2::LEFT_TOP, "HP 100", font(12.0, W::Bold), hex("#6ee7b7"));
        p.text(at(854.0, 20.0), Align2::LEFT_TOP, "COINS 1,240", font(12.0, W::Bold), hex("#ffd166"));
        // nişangah + oyun alanı
        let cross = Stroke::new(2.0 * s, argb(0x52, 0xFF, 0xFF, 0xFF));
        p.line_segment([at(490.0, 205.0), at(490.0, 245.0)], cross);
        p.line_segment([at(470.0, 225.0), at(510.0, 225.0)], cross);
        p.rect_filled(r(392.0, 260.0, 196.0, 82.0), 16.0 * s, argb(0xDB, 20, 25, 35));
        p.text(at(490.0, 274.0), Align2::CENTER_TOP, "PLAY AREA", font(18.0, W::Bold), Color32::WHITE);
        p.text(at(490.0, 304.0), Align2::CENTER_TOP, "Move over buttons / chat to test cursor states", font(12.0, W::Regular), argb(0x8C, 0xFF, 0xFF, 0xFF));
        // oyna düğmesi
        let play_hover = mouse.is_some_and(|m| play.contains(m));
        p.rect_filled(r(play.min.x, play.min.y, play.width(), play.height()), 14.0 * s, if play_hover { hex("#8da8ff") } else { hex("#6f8df5") });
        p.text(at(play.center().x, play.center().y), Align2::CENTER_CENTER, t("context_play"), font(16.0, W::Bold), hex("#08101e"));
        // sohbet
        let cr = r(chat.min.x, chat.min.y, chat.width(), chat.height());
        p.rect_filled(cr, 12.0 * s, argb(0xD1, 8, 12, 20));
        p.rect_stroke(cr, 12.0 * s, Stroke::new(1.0, argb(0x26, 0xFF, 0xFF, 0xFF)), StrokeKind::Inside);
        p.text(at(38.0, 500.0), Align2::LEFT_TOP, t("context_chat_placeholder"), font(13.0, W::Regular), argb(0x94, 0xFF, 0xFF, 0xFF));
        // shift lock göstergesi
        let sr = r(shift_r.min.x, shift_r.min.y, shift_r.width(), shift_r.height());
        p.rect_filled(sr, 13.0 * s, if shift { argb(0x73, 111, 141, 245) } else { argb(0xB8, 8, 12, 20) });
        p.rect_stroke(sr, 13.0 * s, Stroke::new(1.0, if shift { hex("#8da8ff") } else { argb(0x29, 0xFF, 0xFF, 0xFF) }), StrokeKind::Inside);
        p.text(sr.center(), Align2::CENTER_CENTER, if shift { "⌁" } else { "⊙" }, font(20.0, W::Regular), Color32::WHITE);

        // imleç: doğal boyutunda, yumuşatmasız
        if let Some(m) = mouse {
            ui.ctx().set_cursor_icon(CursorIcon::None);
            let hover = if chat.contains(m) { "text" } else if play.contains(m) { "click" } else { "arrow" };
            let kind = if shift { "shiftlock" } else { hover };
            if let Some((tex, size)) = self.images.get(kind).or_else(|| self.images.get("arrow")) {
                let (hx, hy) = match kind {
                    "text" => (2.0, 10.0),
                    "shiftlock" => (16.0, 16.0),
                    _ => (0.0, 0.0),
                };
                let ppp = ui.ctx().pixels_per_point();
                let pos = at((m.x - hx).round(), (m.y - hy).round());
                let img = Rect::from_min_size(pos, *size * s.max(1.0 / ppp));
                p.image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            ui.ctx().request_repaint();
        }
    }
}

impl Dialog for ContextPreview {
    fn title(&self) -> String {
        t("context_preview_title")
    }
    fn width(&self) -> f32 {
        1000.0
    }
    fn body(&mut self, ui: &mut Ui, app: &mut App) -> DlgResult {
        ui.add(egui::Label::new(theme::muted(t("context_preview_help"), 12.0)).wrap());
        ui.add_space(10.0);
        self.scene(ui, app);
        ui.add_space(10.0);
        if k::button(ui, Btn::Small, "⌁").on_hover_text(t("context_shiftlock")).clicked() {
            self.shift_lock = !self.shift_lock;
        }
        DlgResult::Keep
    }
}
