//! Ayarlar (C# `UI/SettingsView.cs`): Genel, Arkaplan ve Otomasyon & Efektler sekmeleri.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, vec2, Align2, Color32, Sense, Stroke, StrokeKind, Ui, Vec2};
use rbxcs_core::config;
use rbxcs_core::cursor_manager::{self, HistoryEntry};
use rbxcs_core::json::{self, JObj, JObjExt};
use rbxcs_core::pack_manager;
use rbxcs_native::{click_sound, hotkeys, system, trail, updates};
use serde_json::Value;

use crate::app::{self, spawn, App, ToastKind};
use crate::loc::{self, cursor_name, t, tf};
use crate::theme::{self, argb, W};
use crate::ui_kit::{self as k, Btn};
use crate::views::KeyRec;

pub struct SettingsState {
    pub tab: String,
    loaded_gen: u64,
    loading: bool,
    pack_names: Vec<String>,
    history: Option<Result<Vec<HistoryEntry>, String>>,
    keys: [KeyRec; 3],
    upd_status: Option<String>,
    upd_checking: bool,
    downloading: bool,
    progress: Option<(i32, String)>,
    interval: String,
    trail_due: Option<Instant>,
    volume: f64,
}

impl SettingsState {
    pub fn new() -> Self {
        let tab = match config::get_str("uiSettingsTab").as_str() {
            "backgrounds" | "appearance" => "appearance",
            "extras" | "effects" => "effects",
            "automation" => "automation",
            _ => "general",
        }
        .to_string();
        Self {
            tab,
            loaded_gen: u64::MAX,
            loading: false,
            pack_names: Vec::new(),
            history: None,
            keys: Default::default(),
            upd_status: None,
            upd_checking: false,
            downloading: false,
            progress: None,
            interval: String::new(),
            trail_due: None,
            volume: 60.0,
        }
    }
}

impl Default for SettingsState {
    fn default() -> Self {
        Self::new()
    }
}

fn cfg_bool(key: &str, def: bool) -> bool {
    config::with(|c| match c.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(v) => json::truthy(Some(v)),
        None => def,
    })
}

fn combo(ui: &mut Ui, id: &str, width: f32, items: &[(String, String)], current: &str) -> Option<String> {
    let shown = items.iter().find(|(v, _)| v == current).map(|(_, l)| l.clone()).unwrap_or_else(|| current.to_string());
    let mut out = None;
    egui::ComboBox::from_id_salt(id).width(width).selected_text(shown).show_ui(ui, |ui| {
        for (v, l) in items {
            if ui.selectable_label(v == current, l).clicked() && v != current {
                out = Some(v.clone());
            }
        }
    });
    out
}

fn field(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.label(theme::muted(label, 12.0));
        add(ui);
    });
}

fn sanitize_bg_name(stem: &str) -> String {
    let kept: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || "ğüşöçıİĞÜŞÖÇ _-".contains(*c)).collect();
    let mut out = String::new();
    for part in kept.split_whitespace() {
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(part);
    }
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    let out: String = out.chars().take(80).collect();
    if out.is_empty() { "background".into() } else { out }
}

fn import_background() -> Result<Option<(String, PathBuf)>, String> {
    let Some(src) = rfd::FileDialog::new().set_title("Arkaplan görseli seç").add_filter("Görseller", &["png", "jpg", "jpeg", "webp"]).pick_file() else {
        return Ok(None);
    };
    let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
    let base = sanitize_bg_name(&src.file_stem().unwrap_or_default().to_string_lossy());
    let dir = &config::paths().user_bg;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut name = format!("{base}{ext}");
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{base}-{n}{ext}");
        n += 1;
    }
    let dst = dir.join(&name);
    std::fs::copy(&src, &dst).map_err(|e| e.to_string())?;
    Ok(Some((name, dst)))
}

fn delete_background(file: &str) -> Result<(), String> {
    let safe = Path::new(file).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    if safe.is_empty() {
        return Err("Geçersiz arkaplan.".into());
    }
    let p = config::paths();
    if p.bundled_bg.join(&safe).exists() {
        return Err("Varsayılan arkaplanlar silinemez.".into());
    }
    let target = p.user_bg.join(&safe);
    if target.exists() {
        std::fs::remove_file(&target).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn clear_custom_sounds() {
    if let Ok(rd) = std::fs::read_dir(&config::paths().sounds) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("click-custom.") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn pick_click_sound() -> Result<Option<String>, String> {
    let exts: Vec<&str> = click_sound::EXTENSIONS.iter().map(|e| e.trim_start_matches('.')).collect();
    let Some(src) = rfd::FileDialog::new().set_title("Tıklama sesi seç").add_filter("Ses dosyaları", &exts).pick_file() else {
        return Ok(None);
    };
    let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
    if !click_sound::EXTENSIONS.contains(&ext.as_str()) {
        return Err("Desteklenmeyen ses biçimi.".into());
    }
    if std::fs::metadata(&src).map(|m| m.len()).unwrap_or(u64::MAX) > click_sound::MAX_BYTES {
        return Err("Ses dosyası çok büyük (en fazla 3 MB).".into());
    }
    clear_custom_sounds();
    let fname = format!("click-custom{ext}");
    let dir = &config::paths().sounds;
    let _ = std::fs::create_dir_all(dir);
    std::fs::copy(&src, dir.join(&fname)).map_err(|e| e.to_string())?;
    config::set_key("clickSoundFile", Value::String(fname));
    if !click_sound::reload_custom() {
        config::set_key("clickSoundFile", Value::String(String::new()));
        return Err(t("clicksound_bad_file"));
    }
    Ok(Some(src.file_name().unwrap_or_default().to_string_lossy().into_owned()))
}

fn color_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

impl App {
    fn settings_reload(&mut self) {
        let s = &mut self.settings;
        s.loaded_gen = self.gen;
        s.interval = format!("{}", config::with(|c| c.num_or("schedulerIntervalMin", 30.0)).max(1.0) as i64);
        s.volume = (click_sound::volume() * 100.0).round();
        if s.loading {
            return;
        }
        s.loading = true;
        spawn(
            || {
                let names: Vec<String> = pack_manager::list_packs().into_iter().map(|p| p.name).collect();
                (names, cursor_manager::list_history())
            },
            |app, (names, hist)| {
                app.settings.loading = false;
                app.settings.pack_names = names;
                app.settings.history = Some(Ok(hist));
            },
        );
    }

    pub fn settings_ui(&mut self, ui: &mut Ui) {
        if self.settings.loaded_gen != self.gen {
            self.settings_reload();
        }
        if let Some(d) = self.settings.trail_due {
            if Instant::now() >= d {
                self.settings.trail_due = None;
                trail::apply_from_config(&config::snapshot());
            } else {
                ui.ctx().request_repaint_after(d - Instant::now());
            }
        }
        app::overlay_header(self, ui, &t("settings_title"), |_, _| {});
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (id, key) in TABS {
                if k::button(ui, Btn::Tab(self.settings.tab == id), &t(key)).clicked() && self.settings.tab != id {
                    self.settings.tab = id.into();
                    config::set_key("uiSettingsTab", Value::String(id.into()));
                }
            }
        });
        ui.add_space(14.0);
        egui::ScrollArea::vertical().id_salt(("page-settings", self.settings.tab.clone())).auto_shrink([false, false]).show(ui, |ui| {
            match self.settings.tab.as_str() {
                "appearance" => self.appearance_tab(ui),
                "effects" => self.effects_tab(ui),
                "automation" => self.automation_tab(ui),
                _ => self.general_tab(ui),
            }
            ui.add_space(16.0);
        });
    }

    // =================================================================== GENEL

    fn general_tab(&mut self, ui: &mut Ui) {
        section(ui, &t("settings_sec_app"), |ui| {
            k::settings_row(ui, &t("language"), "", |ui| {
                let items = [("tr".to_string(), t("turkish")), ("en".to_string(), t("english"))];
                if let Some(v) = combo(ui, "lang", 140.0, &items, &loc::lang()) {
                    config::set_key("language", Value::String(v.clone()));
                    loc::set_language(&v);
                }
            });
            k::settings_row(ui, &t("start_boot"), &t("start_boot_desc"), |ui| {
                let mut on = system::startup_is_enabled();
                if k::switch(ui, &mut on) {
                    match system::startup_set(on) {
                        Ok(()) => {
                            config::set_key("startOnBoot", Value::Bool(on));
                            self.info(t(if on { "boot_on" } else { "boot_off" }));
                        }
                        Err(e) => self.error("error", e),
                    }
                }
            });
            k::settings_row(ui, &t("close_tray_title"), &t("close_tray_desc"), |ui| {
                let mut on = cfg_bool("closeToTray", false);
                if k::switch(ui, &mut on) {
                    config::set_key("closeToTray", Value::Bool(on));
                    app::configure_tray();
                    self.info(t(if on { "close_tray_on" } else { "close_tray_off" }));
                }
            });
        });
        ui.add_space(14.0);
        section(ui, &t("settings_sec_roblox"), |ui| {
            k::settings_row(ui, &t("auto_reinstall"), &t("auto_reinstall_desc"), |ui| {
                let mut on = cfg_bool("autoReinstall", true);
                if k::switch(ui, &mut on) {
                    config::set_key("autoReinstall", Value::Bool(on));
                    self.info(t(if on { "auto_on" } else { "auto_off" }));
                }
            });
            k::settings_row(ui, &t("autolaunch_title"), &t("autolaunch_desc"), |ui| {
                let mut on = cfg_bool("applyLastPackOnLaunch", true);
                if k::switch(ui, &mut on) {
                    config::set_key("applyLastPackOnLaunch", Value::Bool(on));
                    self.info(t(if on { "autolaunch_on" } else { "autolaunch_off" }));
                }
            });
        });
        ui.add_space(14.0);
        section(ui, &t("about"), |ui| {
            let checking = self.settings.upd_checking;
            let mut check_clicked = false;
            let title = format!("RBX Cursor Studio v{}", updates::current_version());
            let controls = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                check_clicked = ui.add_enabled_ui(!checking, |ui| k::button(ui, Btn::Small, &t("update_check_btn"))).inner.clicked();
                if k::button(ui, Btn::Small, &t("changelog_btn")).clicked() {
                    crate::dialogs::open_changelog();
                }
            };
            let has_update_info = self.settings.upd_status.is_some() || self.latest_update.as_ref().is_some_and(|u| u.available);
            if has_update_info {
                k::settings_block(ui, &title, &t("about_text"), controls, |ui| self.update_area(ui));
            } else {
                k::settings_row(ui, &title, &t("about_text"), controls);
            }
            if check_clicked {
                self.start_update_check();
            }
            k::settings_row(ui, &t("backup_title"), &t("backup_desc"), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if k::button(ui, Btn::Small, &t("backup_import")).clicked() {
                    self.import_settings();
                }
                if k::button(ui, Btn::Small, &t("backup_export")).clicked() {
                    export_settings(self);
                }
            });
        });
    }

    fn start_update_check(&mut self) {
        self.settings.upd_checking = true;
        self.check_for_updates(true, |app, r| {
            app.settings.upd_checking = false;
            let msg = match r {
                Some(Ok(info)) if info.available => {
                    let m = tf("update_available_status", &[("version", &info.version.clone().unwrap_or_default())]);
                    app.ok(m.clone());
                    m
                }
                Some(Err(_)) => {
                    app.toast(t("update_check_error"), ToastKind::Error);
                    t("update_check_error")
                }
                _ => {
                    app.ok(t("update_up_to_date"));
                    t("update_up_to_date")
                }
            };
            app.settings.upd_status = Some(msg);
        });
    }

    fn quick_switch(&mut self, ui: &mut Ui) {
        let (map, keys) = config::with(|c| (c.obj("quickSwitch").cloned().unwrap_or_default(), c.obj("quickSwitchKeys").cloned().unwrap_or_default()));
        let mut items = vec![(String::new(), t("quickswitch_none"))];
        items.extend(self.settings.pack_names.iter().map(|n| (n.clone(), n.clone())));
        for (i, slot) in ["1", "2", "3"].into_iter().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let mut acc = keys.str_or(slot, "").to_string();
                if acc.is_empty() {
                    acc = format!("Control+Alt+{slot}");
                }
                ui.allocate_ui(vec2(110.0, 26.0), |ui| k::chip(ui, &hotkeys::label(&acc), argb(0x26, 0xFF, 0xFF, 0xFF), theme::TEXT));
                let mut rec = std::mem::take(&mut self.settings.keys[i]);
                if let Some(a) = rec.ui(ui, self, false) {
                    config::with(|c| {
                        let mut k = c.obj("quickSwitchKeys").cloned().unwrap_or_default();
                        k.insert(slot.into(), Value::String(a));
                        c.insert("quickSwitchKeys".into(), Value::Object(k));
                    });
                    config::save();
                    app::register_shortcuts();
                    self.ok(t("quickswitch_saved"));
                }
                self.settings.keys[i] = rec;
                if let Some(v) = combo(ui, &format!("qs{slot}"), 220.0, &items, map.str_or(slot, "")) {
                    config::with(|c| {
                        let mut m = c.obj("quickSwitch").cloned().unwrap_or_default();
                        m.insert(slot.into(), Value::String(v));
                        c.insert("quickSwitch".into(), Value::Object(m));
                    });
                    config::save();
                    app::register_shortcuts();
                    self.ok(t("quickswitch_saved"));
                }
            });
            ui.add_space(8.0);
        }
    }

    fn update_area(&mut self, ui: &mut Ui) {
        let available = self.latest_update.as_ref().filter(|u| u.available).cloned();
        let status = self.settings.upd_status.clone().or_else(|| available.as_ref().map(|u| tf("update_available_status", &[("version", &u.version.clone().unwrap_or_default())])));
        if let Some(s) = status {
            ui.label(theme::muted(s, 13.0));
        }
        if available.is_none() {
            return;
        }
        ui.add_space(8.0);
        let busy = self.settings.downloading;
        if ui.add_enabled_ui(!busy, |ui| k::button(ui, Btn::PrimarySmall, &t("update_download_btn"))).inner.clicked() {
            self.settings.downloading = true;
            self.settings.progress = Some((0, tf("update_downloading", &[("percent", &0)])));
            spawn(
                || {
                    updates::download_and_install(|pct| {
                        app::run_ui(move |app| {
                            if app.settings.downloading {
                                app.settings.progress = Some((pct, tf("update_downloading", &[("percent", &pct)])));
                            }
                        });
                    })
                },
                |app, r| match r {
                    Ok(_) => {
                        app.settings.progress = Some((100, t("update_download_done")));
                        app.ok(t("update_download_done"));
                        std::thread::spawn(|| {
                            std::thread::sleep(Duration::from_millis(800));
                            app::quit();
                        });
                    }
                    Err(e) => {
                        config::log_error(&e.to_string());
                        let msg = tf("update_download_error", &[("error", &e)]);
                        app.settings.progress = Some((0, msg.clone()));
                        app.toast(msg, ToastKind::Error);
                        app.settings.downloading = false;
                    }
                },
            );
        }
        if let Some((pct, text)) = &self.settings.progress {
            ui.add_space(8.0);
            let (r, _) = ui.allocate_exact_size(vec2(320.0, 6.0), Sense::hover());
            ui.painter().rect_filled(r, 3, argb(0x14, 0xFF, 0xFF, 0xFF));
            let mut fill = r;
            fill.set_width(320.0 * (*pct).clamp(0, 100) as f32 / 100.0);
            ui.painter().rect_filled(fill, 3, theme::accent());
            ui.add_space(4.0);
            ui.label(theme::muted(text.clone(), 12.0));
        }
    }

    fn history_grid(&mut self, ui: &mut Ui) {
        let items = match &self.settings.history {
            None => {
                ui.label(theme::muted(t("checking"), 13.0));
                return;
            }
            Some(Err(_)) => {
                ui.label(theme::muted(t("history_load_error"), 13.0));
                return;
            }
            Some(Ok(v)) if v.is_empty() => {
                ui.label(theme::muted(t("no_history"), 13.0));
                return;
            }
            Some(Ok(v)) => v.clone(),
        };
        let fmt = if loc::lang() == "en" { "%-m/%-d/%y %-I:%M %p" } else { "%d.%m.%Y %H:%M" };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for item in &items {
                ui.allocate_ui(vec2(160.0, 200.0), |ui| {
                    k::card(ui, 12.0, theme::R_CARD, None, |ui| {
                        ui.set_width(136.0);
                        let (thumb, _) = ui.allocate_exact_size(vec2(136.0, 72.0), Sense::hover());
                        k::checker(ui.painter(), thumb, 6.0, 10);
                        if let Some((tex, size)) = self.tex.file(ui.ctx(), &item.full_path(), 128, true) {
                            k::paint_fit(ui.painter(), tex, size, thumb, Vec2::splat(64.0));
                        }
                        ui.add_space(6.0);
                        ui.vertical_centered(|ui| {
                            ui.label(theme::text(cursor_name(&item.kind), 13.0, W::Semi, theme::TEXT));
                            let date = chrono::DateTime::from_timestamp_millis(item.saved_at as i64)
                                .map(|d| d.with_timezone(&chrono::Local).format(fmt).to_string())
                                .unwrap_or_default();
                            ui.label(theme::muted(date, 11.0));
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let sz = vec2(65.0, 26.0);
                            if k::button_ex(ui, Btn::Small, None, &t("use"), None, sz).clicked() {
                                let id = item.id.clone();
                                let kind = item.kind.clone();
                                spawn(
                                    move || cursor_manager::apply_history_item_to_current(&id).and_then(|_| cursor_manager::apply_current_to_roblox()),
                                    move |app, r| {
                                        match r {
                                            Ok(_) => app.ok(format!("{} {}", cursor_name(&kind), t("history_applied"))),
                                            Err(e) => app.error("error", e),
                                        }
                                        app.tex.clear();
                                        app.refresh_all();
                                    },
                                );
                            }
                            if k::button_ex(ui, Btn::Danger, None, &t("delete"), None, sz).clicked() {
                                let id = item.id.clone();
                                spawn(
                                    move || cursor_manager::delete_history_item(&id),
                                    |app, r| {
                                        match r {
                                            Ok(_) => app.info(t("history_deleted")),
                                            Err(e) => app.error("error", e),
                                        }
                                        app.invalidate();
                                    },
                                );
                            }
                        });
                    });
                });
            }
        });
    }

    // =================================================================== GÖRÜNÜM

    fn appearance_tab(&mut self, ui: &mut Ui) {
        section(ui, &t("settings_sec_theme"), |ui| {
            k::settings_row(ui, &t("ui_theme"), &t("ui_theme_desc"), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let system = theme::system_palette().map(|p| (theme::SYSTEM, p));
                for (name, pal) in system.iter().chain(theme::PALETTES.iter().rev()) {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    let active = *name == theme::current_name();
                    k::vgradient_rounded(ui.painter(), r, 15.0, pal.accent, pal.lo);
                    let (w, c) = if active { (3.0, Color32::WHITE) } else { (1.0, argb(0x40, 0xFF, 0xFF, 0xFF)) };
                    ui.painter().circle_stroke(r.center(), 15.0 - w / 2.0, Stroke::new(w, c));
                    if *name == theme::SYSTEM {
                        crate::icons::paint(ui, "settings", r.shrink(8.0), Color32::WHITE);
                    }
                    let tip = if *name == theme::SYSTEM { t("theme_system") } else { (*name).to_string() };
                    let resp = resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        theme::apply(name);
                        theme::refresh_accent(ui.ctx());
                        config::set_key("theme", Value::String((*name).into()));
                        self.ok(t("theme_applied"));
                    }
                }
            });
        });
        ui.add_space(14.0);
        section(ui, &t("settings_sec_motion"), |ui| {
            k::settings_row(ui, &t("reduce_motion"), &t("reduce_motion_desc"), |ui| {
                let mut on = cfg_bool("reduceMotion", false);
                if k::switch(ui, &mut on) {
                    config::set_key("reduceMotion", Value::Bool(on));
                    k::set_reduced_motion(ui.ctx(), on);
                }
            });
        });
        ui.add_space(14.0);
        section(ui, &t("backgrounds"), |ui| {
            if config::get_str("background") != app::BG_NONE {
                k::settings_row(ui, &t("background_dim"), &t("background_dim_desc"), |ui| {
                    let mut dim = config::with(|c| c.num_or("backgroundDim", 0.0)).clamp(0.0, 100.0);
                    let r = k::slider(ui, &mut dim, 0.0..=100.0, 5.0, 220.0);
                    if r.changed() {
                        config::with(|c| {
                            c.insert("backgroundDim".into(), json::num(dim.round()));
                        });
                    }
                    if r.drag_stopped() || r.lost_focus() {
                        config::save();
                    }
                });
                k::settings_row(ui, &t("background_blur"), &t("background_blur_desc"), |ui| {
                    let mut on = cfg_bool("backgroundBlur", false);
                    if k::switch(ui, &mut on) {
                        config::set_key("backgroundBlur", Value::Bool(on));
                        self.apply_background_from_config();
                    }
                });
            }
            ui.add_space(12.0);
            self.backgrounds_grid(ui);
            ui.add_space(8.0);
        });
    }

    fn backgrounds_grid(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if k::button(ui, Btn::Small, &t("background_default")).clicked() {
                let list = Self::list_backgrounds();
                match list.iter().find(|b| b.0 == "background.png").or(list.first()).cloned() {
                    None => self.info(t("default_bg_missing")),
                    Some((file, path, _)) => {
                        config::set_key("background", Value::String(file));
                        self.apply_background(&path);
                        self.info(t("default_bg_restored"));
                    }
                }
            }
            if k::button(ui, Btn::Small, &t("import")).clicked() {
                match import_background() {
                    Ok(Some((file, path))) => {
                        config::set_key("background", Value::String(file));
                        self.apply_background(&path);
                        self.info(t("background_imported"));
                    }
                    Ok(None) => {}
                    Err(e) => self.error("error", e),
                }
            }
        });
        ui.add_space(14.0);
        let selected = config::get_str("background");
        let list = Self::list_backgrounds();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(14.0, 14.0);
            // Sade: görselsiz düz koyu zemin.
            {
                let (r, resp) = ui.allocate_exact_size(vec2(220.0, 124.0), Sense::click());
                let is_sel = selected == app::BG_NONE;
                ui.painter().rect_filled(r, theme::R_CARD, theme::WINDOW_BG);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, t("background_none"), theme::font(14.0, W::Semi), theme::MUTED);
                let (w, c) = if is_sel { (3.0, theme::accent()) } else { (1.0, theme::LINE) };
                ui.painter().rect_stroke(r, theme::R_CARD, Stroke::new(w, c), StrokeKind::Inside);
                if is_sel {
                    k::paint_icon_chip(ui, r.right_top() + vec2(-8.0, 8.0), Align2::RIGHT_TOP, "check", theme::accent(), 26.0);
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !is_sel {
                    config::set_key("background", Value::String(app::BG_NONE.into()));
                    self.apply_background_from_config();
                }
            }
            for (file, path, src) in list {
                let (r, resp) = ui.allocate_exact_size(vec2(220.0, 124.0), Sense::click());
                let is_sel = file == selected;
                if let Some((tex, size)) = self.tex.file(ui.ctx(), &path, 240, false) {
                    k::paint_fill(ui.painter(), tex, size, r, theme::R_CARD);
                } else {
                    ui.painter().rect_filled(r, theme::R_CARD, theme::CARD);
                }
                let (w, c) = if is_sel { (3.0, theme::accent()) } else { (1.0, theme::LINE) };
                ui.painter().rect_stroke(r, theme::R_CARD, Stroke::new(w, c), StrokeKind::Inside);
                if is_sel {
                    k::paint_icon_chip(ui, r.right_top() + vec2(-8.0, 8.0), Align2::RIGHT_TOP, "check", theme::accent(), 26.0);
                }
                let mut del_hit = false;
                if src == "user" {
                    let dr = egui::Rect::from_min_size(r.left_top() + vec2(8.0, 8.0), Vec2::splat(28.0));
                    let dresp = ui.interact(dr, egui::Id::unique(("bgdel", &file)), Sense::click()).on_hover_text(t("background_delete"));
                    ui.painter().rect_filled(dr, 8, argb(0xB3, 0, 0, 0));
                    crate::icons::paint(ui, "trash", dr.shrink(6.0), if dresp.hovered() { theme::BAD } else { theme::TEXT });
                    if dresp.clicked() {
                        del_hit = true;
                        let f = file.clone();
                        self.confirm(t("background_delete_confirm").replace("{name}", &file), move |app| match delete_background(&f) {
                            Ok(()) => {
                                app.tex.forget(&config::paths().user_bg.join(&f));
                                if config::get_str("background") == f {
                                    let list = App::list_backgrounds();
                                    if let Some((df, dp, _)) = list.iter().find(|x| x.0 == "background.png").or_else(|| list.iter().find(|x| x.2 == "bundled")).cloned() {
                                        config::set_key("background", Value::String(df));
                                        app.apply_background(&dp);
                                    }
                                }
                                app.info(t("background_deleted"));
                            }
                            Err(e) => app.error("error", e),
                        });
                    }
                }
                let resp = resp.on_hover_text(&file).on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() && !del_hit && !is_sel {
                    config::set_key("background", Value::String(file.clone()));
                    self.apply_background(&path);
                }
            }
        });
    }

    // =================================================================== EFEKTLER

    fn push_trail(&mut self) {
        self.settings.trail_due = Some(Instant::now() + Duration::from_millis(150));
    }

    fn effects_tab(&mut self, ui: &mut Ui) {
        section(ui, &t("settings_sec_cursor_fx"), |ui| {
            if let Some(on) = toggle_block(ui, &t("trail_title"), &t("trail_desc"), "trailEnabled", false, |ui| self.trail_fields(ui)) {
                config::set_key("trailEnabled", Value::Bool(on));
                self.push_trail();
                self.info(t(if on { "trail_on" } else { "trail_off" }));
            }
            if let Some(on) = toggle_block(ui, &t("clicksound_title"), &t("clicksound_desc"), "clickSoundEnabled", false, |ui| self.click_fields(ui)) {
                config::set_key("clickSoundEnabled", Value::Bool(on));
                app::anim().set_click_sound_enabled(on);
                self.info(t(if on { "clicksound_on" } else { "clicksound_off" }));
            }
        });
    }

    // =================================================================== OTOMASYON

    fn automation_tab(&mut self, ui: &mut Ui) {
        section(ui, &t("settings_sec_packs"), |ui| {
            k::settings_block(ui, &t("quickswitch_title"), &t("quickswitch_desc"), |_| {}, |ui| self.quick_switch(ui));
            if let Some(on) = toggle_block(ui, &t("scheduler_title"), &t("scheduler_desc"), "schedulerEnabled", false, |ui| self.scheduler_fields(ui)) {
                config::set_key("schedulerEnabled", Value::Bool(on));
                app::start_scheduler();
                self.info(t(if on { "scheduler_on" } else { "scheduler_off" }));
            }
        });
        ui.add_space(14.0);
        section(ui, &t("settings_sec_history"), |ui| {
            if let Some(on) = toggle_block(ui, &t("history_enabled"), &t("history_enabled_desc"), "historyEnabled", true, |ui| self.history_grid(ui)) {
                config::set_key("historyEnabled", Value::Bool(on));
                self.info(t(if on { "history_on" } else { "history_off" }));
            }
        });
    }

    fn scheduler_fields(&mut self, ui: &mut Ui) {
        let mode = config::with(|c| c.str_or("schedulerMode", "random").to_string());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            field(ui, &t("scheduler_mode"), |ui| {
                let items = [("random".to_string(), t("scheduler_mode_random")), ("sequential".to_string(), t("scheduler_mode_seq"))];
                if let Some(v) = combo(ui, "schedmode", 180.0, &items, &mode) {
                    config::set_key("schedulerMode", Value::String(v));
                    app::start_scheduler();
                }
            });
            field(ui, &t("scheduler_interval"), |ui| {
                if k::input(ui, &mut self.settings.interval, 90.0, "").lost_focus() {
                    let v = self.settings.interval.trim().parse::<i64>().unwrap_or(30).clamp(1, 1440);
                    self.settings.interval = v.to_string();
                    config::set_key("schedulerIntervalMin", json::num(v as f64));
                    app::start_scheduler();
                }
            });
        });
        ui.add_space(10.0);
        let mut selected: BTreeSet<String> = config::with(|c| json::string_list(c.get("schedulerPacks"))).into_iter().collect();
        let names = self.settings.pack_names.clone();
        field(ui, &t("scheduler_packs"), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(14.0, 6.0);
                for name in &names {
                    let mut on = selected.contains(name);
                    if k::checkbox(ui, &mut on, name.as_str()) {
                        if on {
                            selected.insert(name.clone());
                        } else {
                            selected.remove(name);
                        }
                        let arr = selected.iter().cloned().map(Value::String).collect();
                        config::set_key("schedulerPacks", Value::Array(arr));
                        app::start_scheduler();
                    }
                }
            });
        });
    }

    fn trail_fields(&mut self, ui: &mut Ui) {
        let (everywhere, style, color, length) = config::with(|c| {
            (c.truthy("trailEverywhere"), c.str_or("trailStyle", "classic").to_string(), c.str_or("trailColor", "#e11d48").to_string(), c.num_or("trailLength", 14.0))
        });
        let mut ev = everywhere;
        if k::checkbox(ui, &mut ev, t("trail_everywhere")) {
            config::set_key("trailEverywhere", Value::Bool(ev));
            self.push_trail();
            self.info(t(if ev { "trail_everywhere_on" } else { "trail_everywhere_off" }));
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            field(ui, &t("trail_style"), |ui| {
                let items: Vec<(String, String)> = trail::STYLES.iter().map(|s| (s.to_string(), t(&format!("trail_style_{s}")))).collect();
                if let Some(v) = combo(ui, "trailstyle", 160.0, &items, &style) {
                    config::set_key("trailStyle", Value::String(v));
                    self.push_trail();
                }
            });
            let own_colors = ["smoke", "fire", "rainbow"].contains(&style.as_str());
            field(ui, &t("trail_color"), |ui| {
                ui.add_enabled_ui(!own_colors, |ui| {
                    let mut c = theme::hex_color(&color).unwrap_or(Color32::from_rgb(0xE1, 0x1D, 0x48));
                    let resp = egui::widgets::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque);
                    if resp.changed() {
                        config::set_key("trailColor", Value::String(color_hex(c)));
                        self.push_trail();
                    }
                });
            });
            field(ui, &t("trail_length"), |ui| {
                let mut len = length.clamp(4.0, 40.0);
                let r = k::slider(ui, &mut len, 4.0..=40.0, 1.0, 200.0);
                if r.changed() {
                    config::with(|c| {
                        c.insert("trailLength".into(), json::num(len.round()));
                    });
                    self.push_trail();
                }
                if r.drag_stopped() || r.lost_focus() {
                    config::save();
                }
            });
        });
    }

    fn click_fields(&mut self, ui: &mut Ui) {
        let custom = click_sound::custom_path().and_then(|p| p.file_name().map(|f| f.to_string_lossy().into_owned()));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            field(ui, &t("clicksound_volume"), |ui| {
                let r = k::slider(ui, &mut self.settings.volume, 0.0..=100.0, 5.0, 180.0);
                if r.changed() {
                    click_sound::set_volume(self.settings.volume / 100.0);
                }
                if r.drag_stopped() {
                    config::set_key("clickSoundVolume", json::num(click_sound::volume()));
                }
            });
            if k::button(ui, Btn::Small, &t("clicksound_test")).clicked() {
                click_sound::play();
            }
            if k::button(ui, Btn::Small, &t("clicksound_pick")).clicked() {
                match pick_click_sound() {
                    Ok(Some(_)) => {
                        self.ok(t("clicksound_file_ok"));
                        click_sound::play();
                    }
                    Ok(None) => {}
                    Err(e) => self.toast(e, ToastKind::Error),
                }
            }
            if let Some(name) = &custom {
                if k::button(ui, Btn::Small, &t("clicksound_clear")).clicked() {
                    clear_custom_sounds();
                    config::set_key("clickSoundFile", Value::String(String::new()));
                    click_sound::reload_custom();
                    self.info(t("clicksound_file_cleared"));
                }
                ui.label(theme::muted(format!("♪ {name}"), 13.0));
            }
        });
    }

    fn import_settings(&mut self) {
        let Some(path) = rfd::FileDialog::new().set_title("Ayarları İçe Aktar").add_filter("JSON", &["json"]).pick_file() else { return };
        let parsed = std::fs::read_to_string(&path).ok().and_then(|s| json::parse_object(s.trim_start_matches('\u{feff}')));
        let Some(parsed) = parsed else {
            self.error("backup_error", "Geçersiz ayar dosyası.");
            return;
        };
        // Yalnızca bilinen anahtarlar: rastgele bir JSON config'e keyfi alan ekleyemesin.
        let mut clean = JObj::new();
        for k in config::defaults().keys() {
            if let Some(v) = parsed.get(k) {
                clean.insert(k.clone(), v.clone());
            }
        }
        config::set(&clean);
        let cfg = config::snapshot();
        app::register_shortcuts();
        app::start_scheduler();
        app::configure_tray();
        trail::apply_from_config(&cfg);
        app::anim().set_click_sound_enabled(cfg.truthy("clickSoundEnabled"));
        click_sound::set_volume(json::to_number(cfg.get("clickSoundVolume"), 0.6));
        click_sound::reload_custom();
        theme::apply(&config::theme());
        k::set_reduced_motion(&self.ctx, cfg.truthy("reduceMotion"));
        theme::refresh_accent(&self.ctx);
        self.apply_background_from_config();
        self.ok(t("backup_imported"));
        if config::language() != loc::lang() {
            loc::set_language(config::language());
        }
        self.invalidate();
    }
}

fn export_settings(app: &mut App) {
    let Some(path) = rfd::FileDialog::new().set_title("Ayarları Dışa Aktar").set_file_name("rbx-cursor-studio-ayarlar.json").add_filter("JSON", &["json"]).save_file() else {
        return;
    };
    match std::fs::write(&path, json::stringify_obj(&config::snapshot())) {
        Ok(()) => app.ok(t("backup_exported")),
        Err(e) => app.error("backup_error", e),
    }
}

const TABS: [(&str, &str); 4] = [
    ("general", "settings_tab_general"),
    ("appearance", "settings_tab_appearance"),
    ("effects", "settings_tab_effects"),
    ("automation", "settings_tab_automation"),
];

/// Başlıklı cam bölüm.
fn section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(k::glass_fill())
        .stroke(Stroke::new(1.0, theme::LINE))
        .corner_radius(theme::R_PANEL)
        .inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::text(title, 16.0, W::Bold, theme::TEXT));
            add(ui);
            ui.add_space(8.0);
        });
}

/// Açma/kapama anahtarlı ayar. Ayrıntılar (`body`) yalnızca özellik açıkken gösterilir.
/// Anahtar değiştiyse yeni değeri döndürür (kaydetmek çağırana kalır).
fn toggle_block(ui: &mut Ui, title: &str, desc: &str, key: &str, def: bool, body: impl FnOnce(&mut Ui)) -> Option<bool> {
    let mut on = cfg_bool(key, def);
    let show = on;
    let mut changed = None;
    let control = |ui: &mut Ui| {
        if k::switch(ui, &mut on) {
            changed = Some(on);
        }
    };
    if show {
        k::settings_block(ui, title, desc, control, body);
    } else {
        k::settings_row(ui, title, desc, control);
    }
    changed
}
