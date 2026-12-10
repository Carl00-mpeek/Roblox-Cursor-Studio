//! Animasyonlu imleç sayfası (C# `UI/AnimView.cs`): her durum için bir kart (.ANI seç / önizle /
//! kaldır, canlı durum noktası) ve dört duruma birden uygulanan ortak ayarlar.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui::{self, vec2, Align2, Color32, Sense, Stroke, StrokeKind, Ui, Vec2};
use rbxcs_core::config;
use rbxcs_core::json::{self, JObj, JObjExt};
use rbxcs_native::anim_controller::STATES;
use serde_json::Value;

use crate::app::{self, spawn, App};
use crate::loc::{cursor_name, t};
use crate::theme::{self, argb, W};
use crate::ui_kit::{self as k, Btn};
use crate::views::KeyRec;

#[derive(Default)]
pub struct AnimState {
    loaded_gen: u64,
    cfg: JObj,
    shared: JObj,
    follow: f64,
    fps_text: String,
    hot_x: String,
    hot_y: String,
    shared_due: Option<Instant>,
    follow_due: Option<Instant>,
    preview_until: HashMap<String, Instant>,
    key: KeyRec,
}

const SHARED_KEYS: [&str; 6] = ["scale", "speed", "fps", "centerAuto", "hotspotX", "hotspotY"];

fn shared_defaults() -> JObj {
    let mut o = JObj::new();
    o.insert("scale".into(), json::num(1.0));
    o.insert("speed".into(), json::num(1.0));
    o.insert("fps".into(), json::num(0.0));
    o.insert("centerAuto".into(), Value::Bool(true));
    o.insert("hotspotX".into(), json::num(-1.0));
    o.insert("hotspotY".into(), json::num(-1.0));
    o
}

fn pick_shared(cfg: Option<&JObj>) -> JObj {
    let mut o = shared_defaults();
    if let Some(c) = cfg {
        for k in SHARED_KEYS {
            if let Some(v) = c.get(k) {
                o.insert(k.into(), v.clone());
            }
        }
    }
    o
}

fn ani_of(cfg: &JObj, kind: &str) -> String {
    cfg.obj(kind).map(|o| o.str_or("ani", "").to_string()).unwrap_or_default()
}

/// Motora gitmeden önce: mutlak yol, .ani uzantısı, makul boyut ve RIFF/ACON imzası.
fn validate_ani_path(path: &Path) -> Result<(), String> {
    let ext_ok = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ani"));
    if !path.is_absolute() || !ext_ok {
        return Err("Geçersiz ANI dosyası yolu.".into());
    }
    let meta = std::fs::metadata(path).map_err(|_| "ANI dosyası bulunamadı.".to_string())?;
    if meta.len() < 12 || meta.len() > 16 * 1024 * 1024 {
        return Err("ANI dosyası geçersiz veya çok büyük (en fazla 16 MB).".into());
    }
    let mut head = [0u8; 12];
    use std::io::Read;
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).map_err(|e| e.to_string())?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"ACON" {
        return Err("Geçersiz ANI dosyası (RIFF/ACON değil).".into());
    }
    Ok(())
}

fn fmt_int(v: f64) -> String {
    format!("{}", v as i64)
}

/// Aç/kapa kısayolunu değiştirir; kaydedilemezse eskisine döner.
fn set_toggle_key(acc: &str) -> Result<(), String> {
    let key = acc.trim().to_string();
    if key.is_empty() {
        return Err("Kısayol boş olamaz.".into());
    }
    let previous = config::with(|c| c.get("animToggleKey").cloned());
    config::with(|c| {
        c.insert("animToggleKey".into(), Value::String(key.clone()));
    });
    app::register_shortcuts();
    if !app::hotkeys().is_registered(&key) {
        config::with(|c| match previous {
            Some(v) => {
                c.insert("animToggleKey".into(), v);
            }
            None => {
                c.shift_remove("animToggleKey");
            }
        });
        app::register_shortcuts();
        return Err(format!("Bu kısayol kaydedilemedi (geçersiz ya da başka bir uygulama kullanıyor): {key}"));
    }
    config::save();
    Ok(())
}

impl App {
    fn anim_reload(&mut self) {
        let cfg = app::anim().get_config();
        let source = STATES.iter().find(|k| !ani_of(&cfg, k).is_empty()).copied().unwrap_or(STATES[0]);
        let shared = pick_shared(cfg.obj(source));
        let out_of_sync = STATES.iter().any(|k| pick_shared(cfg.obj(k)) != shared);
        let s = &mut self.anim;
        s.shared = shared;
        if out_of_sync {
            Self::apply_shared_now(&s.shared);
        }
        s.follow = cfg.obj("__global").map(|g| g.num_or("followMs", 8.0)).unwrap_or(8.0);
        s.fps_text = fmt_int(s.shared.num_or("fps", 0.0));
        s.hot_x = fmt_int(s.shared.num_or("hotspotX", -1.0));
        s.hot_y = fmt_int(s.shared.num_or("hotspotY", -1.0));
        s.cfg = cfg;
        s.loaded_gen = self.gen;
    }

    fn apply_shared_now(shared: &JObj) {
        for k in STATES {
            if let Err(e) = app::anim().set_state_config(k, shared) {
                config::log_error(&e.to_string());
            }
        }
    }

    fn schedule_shared(&mut self) {
        self.anim.shared_due = Some(Instant::now() + Duration::from_millis(120));
    }

    fn anim_timers(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if let Some(d) = self.anim.shared_due {
            if now >= d {
                self.anim.shared_due = None;
                Self::apply_shared_now(&self.anim.shared);
            } else {
                ctx.request_repaint_after(d - now);
            }
        }
        if let Some(d) = self.anim.follow_due {
            if now >= d {
                self.anim.follow_due = None;
                let mut o = JObj::new();
                o.insert("followMs".into(), json::num(self.anim.follow.round()));
                app::anim().set_global_settings(&o);
            } else {
                ctx.request_repaint_after(d - now);
            }
        }
    }

    pub fn anim_ui(&mut self, ui: &mut Ui) {
        if self.anim.loaded_gen != self.gen {
            self.anim_reload();
        }
        self.ensure_active_info();
        self.anim_timers(ui.ctx());
        ui.ctx().request_repaint_after(Duration::from_millis(250));

        // --- başlık
        ui.add_space(6.0);
        k::header_row(
            ui,
            |ui| {
                ui.label(theme::title(t("animcursor_title"), 28.0)).on_hover_text(t("animcursor_desc"));
            },
            |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if k::flat_icon(ui, "close", &t("close")).clicked() {
                    self.navigate(app::View::Home);
                }
                let on = app::anim().enabled();
                let (style, label) = if on { (Btn::Primary, t("animcursor_toggle_on")) } else { (Btn::Ghost, t("animcursor_toggle_off")) };
                if k::button(ui, style, &label).clicked() {
                    std::thread::spawn(|| {
                        app::anim().toggle_enabled();
                    });
                }
            },
        );
        ui.add_space(16.0);

        egui::ScrollArea::vertical().id_salt("page-anim").auto_shrink([false, false]).show(ui, |ui| {
            let cfg = self.anim.cfg.clone();
            let assigned = STATES.iter().filter(|k| !ani_of(&cfg, k).is_empty()).count();
            k::panel(ui, 22.0, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::title(t("animcursor_states_title"), 18.0));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    k::dot(ui, if assigned > 0 { theme::OK } else { theme::MUTED }, 7.0);
                    ui.label(theme::muted(crate::loc::tf("animcursor_states_sub", &[("n", &assigned)]), 12.0));
                });
                ui.add_space(14.0);
                k::uniform_grid(ui, &STATES, 4, 12.0, |ui, _, kind| self.anim_card(ui, kind, &cfg));
            });
            ui.add_space(16.0);
            k::panel(ui, 22.0, |ui| {
                ui.set_width(ui.available_width());
                self.anim_settings(ui);
            });
            ui.add_space(16.0);
        });
    }

    fn anim_card(&mut self, ui: &mut Ui, kind: &str, cfg: &JObj) {
        let ani = ani_of(cfg, kind);
        let has = !ani.is_empty();
        let img = self.home.info.as_ref().and_then(|i| i.files.get(kind).cloned().flatten());
        let live = app::anim().enabled() && app::anim().last_state() == kind;
        k::card(ui, 12.0, theme::R_CARD, has.then(theme::accent), |ui| {
            ui.set_width(ui.available_width());
            let (stage, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(stage, theme::R_INNER, if has { theme::accent_faint() } else { argb(0x40, 0, 0, 0) });
            p.rect_stroke(stage, theme::R_INNER, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
            // Atanmış .ani varsa o oynatılır; yoksa Roblox'taki mevcut PNG gösterilir.
            let ani_tex = if has { self.tex.ani(ui.ctx(), Path::new(&ani), 256) } else { None };
            match ani_tex.or_else(|| img.as_ref().and_then(|f| self.tex.file(ui.ctx(), f, 256, true))) {
                Some((tex, size)) => k::paint_fit(ui.painter(), tex, size, stage, Vec2::splat(80.0)),
                None => app::paint_center_text(ui, stage, "—", 22.0, theme::MUTED),
            }
            let (chip, bg) = if has { (t("animcursor_assigned"), theme::accent()) } else { (t("animcursor_unassigned"), argb(0x30, 0xFF, 0xFF, 0xFF)) };
            k::paint_chip(ui, stage.right_top() + vec2(-8.0, 8.0), Align2::RIGHT_TOP, &chip, bg, Color32::WHITE);
            if live {
                let c = stage.left_top() + vec2(15.0, 15.0);
                ui.painter().circle_filled(c, 5.0, theme::OK);
                let r = egui::Rect::from_center_size(c, Vec2::splat(14.0));
                if ui.rect_contains_pointer(r) {
                    egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique(("live", kind)), egui::PopupAnchor::Pointer)
                        .show(|ui| ui.label(t("animcursor_live_title")));
                }
            }
            ui.add_space(12.0);
            ui.label(theme::text(cursor_name(kind), 15.0, W::Bold, theme::TEXT));
            ui.add_space(2.0);
            let file = if has { Path::new(&ani).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default() } else { t("animcursor_none") };
            let r = k::label_trunc(ui, theme::muted(file, 11.0));
            if has {
                r.on_hover_text(&ani);
            }
            ui.add_space(10.0);
            let w = ui.available_width();
            let size = vec2(w, 28.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            if k::button_ex(ui, Btn::PrimarySmall, None, &t("animcursor_pick_btn"), None, size).clicked() {
                if let Some(path) = rfd::FileDialog::new().set_title("ANI Dosyası Seç").add_filter("Animasyonlu İmleç", &["ani"]).pick_file() {
                    match validate_ani_path(&path) {
                        Err(e) => self.error("error", e),
                        Ok(()) => {
                            let kind = kind.to_string();
                            let shared = self.anim.shared.clone();
                            spawn(
                                move || app::anim().set_state_ani(&kind, &path.to_string_lossy(), &shared),
                                |app, r| {
                                    match r {
                                        Ok(_) => app.ok(t("animcursor_applied")),
                                        Err(e) => app.error("error", e),
                                    }
                                    app.invalidate();
                                },
                            );
                        }
                    }
                }
            }
            let running = self.anim.preview_until.get(kind).is_some_and(|u| Instant::now() < *u);
            let label = if running { t("animcursor_preview_running") } else { t("animcursor_preview_btn") };
            if ui.add_enabled_ui(has, |ui| k::button_ex(ui, Btn::Small, None, &label, None, size)).inner.clicked() {
                match app::anim().preview_state(kind, 6000) {
                    Ok(()) => {
                        self.anim.preview_until.insert(kind.to_string(), Instant::now() + Duration::from_millis(6200));
                    }
                    Err(e) => self.error("error", e),
                }
            }
            if ui.add_enabled_ui(has, |ui| k::button_ex(ui, Btn::Danger, None, &t("animcursor_clear_btn"), None, size)).inner.clicked() {
                let kind = kind.to_string();
                spawn(
                    move || app::anim().set_state_ani(&kind, "", &JObj::new()),
                    |app, r| {
                        match r {
                            Ok(_) => app.ok(t("animcursor_removed")),
                            Err(e) => app.error("error", e),
                        }
                        app.invalidate();
                    },
                );
            }
        });
    }

    fn anim_settings(&mut self, ui: &mut Ui) {
        ui.label(theme::title(t("animcursor_shared_title"), 18.0));
        ui.add(egui::Label::new(theme::muted(t("animcursor_shared_hint"), 12.0)).wrap());
        ui.add_space(14.0);

        fn field_head(ui: &mut Ui, label: &str, value: Option<String>) {
            ui.horizontal(|ui| {
                ui.label(theme::muted(label, 13.0));
                if let Some(v) = value {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(theme::text(v, 13.0, W::Bold, theme::TEXT)));
                }
            });
        }

        let mut changed = false;
        ui.columns(3, |cols| {
            // boyut
            let ui = &mut cols[0];
            let mut scale = self.anim.shared.num_or("scale", 1.0);
            field_head(ui, &t("animcursor_size_label"), Some(format!("{scale:.2}")));
            let w = ui.available_width() - 18.0;
            if k::slider(ui, &mut scale, 0.25..=3.0, 0.05, w).changed() {
                self.anim.shared.insert("scale".into(), json::num((scale * 100.0).round() / 100.0));
                changed = true;
            }
            // hız
            let ui = &mut cols[1];
            let mut speed = self.anim.shared.num_or("speed", 1.0);
            field_head(ui, &t("animcursor_speed_label"), Some(format!("{speed:.2}")));
            let w = ui.available_width() - 18.0;
            if k::slider(ui, &mut speed, 0.02..=4.0, 0.01, w).changed() {
                self.anim.shared.insert("speed".into(), json::num((speed * 100.0).round() / 100.0));
                changed = true;
            }
            // FPS
            let ui = &mut cols[2];
            field_head(ui, &t("animcursor_fps_label"), None);
            ui.horizontal(|ui| {
                let mut fps = self.anim.shared.num_or("fps", 0.0).min(240.0);
                let w = ui.available_width() - 18.0 - 80.0;
                if k::slider(ui, &mut fps, 0.0..=240.0, 1.0, w).changed() {
                    self.anim.shared.insert("fps".into(), json::num(fps.trunc()));
                    self.anim.fps_text = fmt_int(fps);
                    changed = true;
                }
                let r = k::input(ui, &mut self.anim.fps_text, 70.0, "");
                if r.changed() {
                    if let Ok(v) = self.anim.fps_text.trim().parse::<i64>() {
                        self.anim.shared.insert("fps".into(), json::num(v.clamp(0, 240) as f64));
                        changed = true;
                    }
                }
                if r.lost_focus() {
                    self.anim.fps_text = fmt_int(self.anim.shared.num_or("fps", 0.0));
                }
            });
        });
        ui.add_space(12.0);
        let mut center = self.anim.shared.get("centerAuto") != Some(&Value::Bool(false));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.label(theme::text(t("animcursor_center_auto"), 13.0, W::Regular, theme::TEXT));
            if k::switch(ui, &mut center) {
                self.anim.shared.insert("centerAuto".into(), Value::Bool(center));
                changed = true;
            }
        });
        if !center {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for (label, key, is_x) in [("animcursor_hotspot_x", "hotspotX", true), ("animcursor_hotspot_y", "hotspotY", false)] {
                    ui.vertical(|ui| {
                        ui.label(theme::muted(t(label), 12.0));
                        let text = if is_x { &mut self.anim.hot_x } else { &mut self.anim.hot_y };
                        if k::input(ui, text, 80.0, "").lost_focus() {
                            let v = text.trim();
                            let n = if v.is_empty() { -1.0 } else { v.parse::<f64>().unwrap_or(-1.0) };
                            self.anim.shared.insert(key.into(), json::num(n));
                            changed = true;
                        }
                    });
                }
                ui.label(theme::muted(t("animcursor_hotspot_hint"), 12.0));
            });
        }
        if changed {
            self.schedule_shared();
        }
        ui.add_space(12.0);

        // --- iki kutucuk: takip aralığı + aç/kapa kısayolu
        let anim_key = config::with(|c| c.str_or("animToggleKey", "Control+Alt+0").to_string());
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            k::card(ui, 16.0, theme::R_CARD, None, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(theme::text(t("animcursor_global_title"), 14.0, W::Bold, theme::TEXT)).on_hover_text(t("animcursor_global_desc"));
                let ms = self.anim.follow.max(1.0);
                field_head(ui, &t("animcursor_track_interval"), Some(format!("{} ms (~{} Hz)", ms as i64, (1000.0 / ms).round() as i64)));
                let w = ui.available_width();
                if k::slider(ui, &mut self.anim.follow, 1.0..=33.0, 1.0, w).changed() {
                    self.anim.follow_due = Some(Instant::now() + Duration::from_millis(120));
                }
                ui.add(egui::Label::new(theme::muted(t("animcursor_track_hint"), 12.0)).wrap());
            });
            let ui = &mut cols[1];
            k::card(ui, 16.0, theme::R_CARD, None, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(theme::text(t("animcursor_toggle_title"), 14.0, W::Bold, theme::TEXT)).on_hover_text(t("animcursor_toggle_desc"));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let label = rbxcs_native::hotkeys::label(&anim_key);
                    ui.allocate_ui(vec2(110.0, 24.0), |ui| k::chip(ui, if label.is_empty() { "—" } else { &label }, argb(0x26, 0xFF, 0xFF, 0xFF), theme::TEXT));
                    let mut rec = std::mem::take(&mut self.anim.key);
                    if let Some(acc) = rec.ui(ui, self, true) {
                        match set_toggle_key(&acc) {
                            Ok(()) => self.ok(t("quickswitch_saved")),
                            Err(e) => self.error("error", e),
                        }
                    }
                    self.anim.key = rec;
                });
            });
        });
        ui.add_space(14.0);
        ui.add(egui::Label::new(theme::text(t("animcursor_fullscreen_warning"), 12.0, W::Regular, theme::AMBER)).wrap());
    }
}
