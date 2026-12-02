//! Modal pencereler (C# `UI/Dialogs.cs`): onay, yeni paket, yeni animasyonlu paket, toplu dışa
//! aktarma, dışarıdan açılan paket, paket güvenliği uyarısı, sürüm notları ve dışa aktarma.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{self, Key, Ui};
use rbxcs_core::json::JObjExt;
use rbxcs_core::{detector, pack_manager};
use rbxcs_native::updates;

use crate::app::{self, dialog_actions, spawn, App, DlgResult, Dialog, View};
use crate::loc::{cursor_name, t, tf};
use crate::theme::{self, W};
use crate::ui_kit::{self as k, Btn};

type Callback = Box<dyn FnOnce(&mut App) + Send>;

fn trim_title(s: String) -> String {
    s.trim_start_matches(['+', ' ']).to_string()
}

/// Ad kutusu (ilk karede odak alır); Enter'a basıldıysa `true`.
fn name_input(ui: &mut Ui, name: &mut String, focus: &mut bool) -> bool {
    let r = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY).char_limit(80).margin(egui::Margin::symmetric(10, 8)));
    if *focus {
        r.request_focus();
        *focus = false;
    }
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

// ---------------------------------------------------------------- onay

pub struct Confirm {
    message: String,
    on_yes: Option<Callback>,
}

impl Confirm {
    pub fn new(message: String, on_yes: impl FnOnce(&mut App) + Send + 'static) -> Self {
        Confirm { message, on_yes: Some(Box::new(on_yes)) }
    }
}

impl Dialog for Confirm {
    fn title(&self) -> String {
        t("confirm_title")
    }
    fn width(&self) -> f32 {
        440.0
    }
    fn body(&mut self, ui: &mut Ui, app: &mut App) -> DlgResult {
        ui.add(egui::Label::new(theme::muted(&self.message, 13.0)).wrap());
        let mut res = DlgResult::Keep;
        dialog_actions(ui, |ui| {
            if k::button(ui, Btn::Primary, &t("yes")).clicked() {
                res = DlgResult::Close;
                if let Some(f) = self.on_yes.take() {
                    f(app);
                }
            }
            if k::button(ui, Btn::Ghost, &t("cancel")).clicked() {
                res = DlgResult::Close;
            }
        });
        res
    }
}

// ---------------------------------------------------------------- yeni paket

pub struct NewPack {
    use_active: bool,
    name: String,
    checks: Vec<bool>,
    focus: bool,
    busy: Arc<AtomicBool>,
}

impl NewPack {
    pub fn new(use_active: bool) -> Self {
        NewPack { use_active, name: String::new(), checks: vec![true; detector::KINDS.len()], focus: true, busy: Arc::default() }
    }
}

fn cursor_list_card(ui: &mut Ui, title: &str, hint: &str, rows: &[(String, String)], checks: &mut [bool]) {
    ui.add_space(14.0);
    k::card(ui, 14.0, theme::R_CARD, None, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.label(theme::text(title, 13.0, W::Bold, theme::TEXT));
        ui.add(egui::Label::new(theme::muted(hint, 12.0)).wrap());
        for (i, (label, sub)) in rows.iter().enumerate() {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                k::checkbox(ui, &mut checks[i], theme::text(label, 13.0, W::Regular, theme::TEXT));
                ui.label(theme::muted(sub, 11.0));
            });
        }
    });
}

impl Dialog for NewPack {
    fn title(&self) -> String {
        trim_title(t("new_pack"))
    }
    fn body(&mut self, ui: &mut Ui, app: &mut App) -> DlgResult {
        ui.label(theme::muted(t("pack_name"), 12.0));
        let enter = name_input(ui, &mut self.name, &mut self.focus);
        let rows: Vec<(String, String)> = detector::TARGETS.iter().map(|(k, f)| (cursor_name(k), f.to_string())).collect();
        cursor_list_card(ui, &t("pack_cursor_selection_title"), &t("pack_cursor_selection_hint"), &rows, &mut self.checks);
        let mut res = DlgResult::Keep;
        let busy = self.busy.load(Ordering::Relaxed);
        dialog_actions(ui, |ui| {
            let create = ui.add_enabled_ui(!busy, |ui| k::button(ui, Btn::Primary, &t("create"))).inner.clicked();
            if (create || enter) && !busy {
                let n = self.name.trim().to_string();
                let kinds: Vec<String> = detector::KINDS.iter().zip(&self.checks).filter(|(_, c)| **c).map(|(k, _)| k.to_string()).collect();
                if n.is_empty() {
                    self.focus = true;
                    app.toast(t("pack_name_required"), app::ToastKind::Error);
                } else if kinds.is_empty() {
                    app.toast(t("select_one_cursor_required"), app::ToastKind::Error);
                } else {
                    let busy = self.busy.clone();
                    busy.store(true, Ordering::Relaxed);
                    let id = app.current_modal;
                    let use_active = self.use_active;
                    spawn(
                        move || if use_active { pack_manager::save_active_cursors_as_pack(&n) } else { pack_manager::save_pack_as(&n, &kinds) },
                        move |app, r| match r {
                            Ok(saved) => {
                                app.close_modal(id);
                                app.packs.tab = "normal".into();
                                app.navigate(View::Packs);
                                app.ok(tf("pack_saved_named", &[("name", &saved)]));
                            }
                            Err(e) => {
                                busy.store(false, Ordering::Relaxed);
                                app.error("error", e);
                            }
                        },
                    );
                }
            }
            if k::button(ui, Btn::Ghost, &t("cancel")).clicked() {
                res = DlgResult::Close;
            }
        });
        res
    }
}

// ---------------------------------------------------------------- yeni animasyonlu paket

pub struct NewAnimPack {
    kinds: Vec<(String, String)>,
    name: String,
    checks: Vec<bool>,
    focus: bool,
    busy: Arc<AtomicBool>,
}

impl NewAnimPack {
    /// Hiç .ani atanmamışsa hata bildirir ve açmaz.
    pub fn open(app: &mut App) {
        let cfg = app::anim().get_config();
        let kinds: Vec<(String, String)> = rbxcs_native::anim_controller::STATES
            .iter()
            .filter_map(|k| {
                let ani = cfg.obj(k).map(|o| o.str_or("ani", "").to_string()).unwrap_or_default();
                (!ani.is_empty()).then(|| (k.to_string(), Path::new(&ani).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or(ani)))
            })
            .collect();
        if kinds.is_empty() {
            app.toast(t("new_anim_pack_none_assigned"), app::ToastKind::Error);
            return;
        }
        let n = kinds.len();
        app.open(NewAnimPack { kinds, name: String::new(), checks: vec![true; n], focus: true, busy: Arc::default() });
    }
}

impl Dialog for NewAnimPack {
    fn title(&self) -> String {
        trim_title(t("new_anim_pack"))
    }
    fn body(&mut self, ui: &mut Ui, app: &mut App) -> DlgResult {
        ui.label(theme::muted(t("pack_name"), 12.0));
        let enter = name_input(ui, &mut self.name, &mut self.focus);
        let rows: Vec<(String, String)> = self.kinds.iter().map(|(k, f)| (cursor_name(k), f.clone())).collect();
        cursor_list_card(ui, &t("new_anim_pack_states_title"), &t("new_anim_pack_states_hint"), &rows, &mut self.checks);
        let mut res = DlgResult::Keep;
        let busy = self.busy.load(Ordering::Relaxed);
        dialog_actions(ui, |ui| {
            let create = ui.add_enabled_ui(!busy, |ui| k::button(ui, Btn::Primary, &t("create"))).inner.clicked();
            if (create || enter) && !busy {
                let n = self.name.trim().to_string();
                let kinds: Vec<String> = self.kinds.iter().zip(&self.checks).filter(|(_, c)| **c).map(|(k, _)| k.0.clone()).collect();
                if n.is_empty() {
                    self.focus = true;
                    app.toast(t("pack_name_required"), app::ToastKind::Error);
                } else if kinds.is_empty() {
                    app.toast(t("new_anim_pack_none_selected"), app::ToastKind::Error);
                } else {
                    let busy = self.busy.clone();
                    busy.store(true, Ordering::Relaxed);
                    let id = app.current_modal;
                    spawn(
                        move || match app::anim().snapshot_for_pack(&kinds) {
                            Some(snap) => pack_manager::save_anim_pack_as(&n, &snap),
                            None => Err(rbxcs_core::Error::new(t("new_anim_pack_none_selected"))),
                        },
                        move |app, r| match r {
                            Ok(saved) => {
                                app.close_modal(id);
                                app.packs.tab = "animated".into();
                                app.navigate(View::Packs);
                                app.ok(tf("pack_saved_named", &[("name", &saved)]));
                            }
                            Err(e) => {
                                busy.store(false, Ordering::Relaxed);
                                app.error("error", e);
                            }
                        },
                    );
                }
            }
            if k::button(ui, Btn::Ghost, &t("cancel")).clicked() {
                res = DlgResult::Close;
            }
        });
        res
    }
}

// ---------------------------------------------------------------- dışa aktarma

/// Kaydetme penceresi açıp paketi yazar; iptal edilirse `None`.
pub fn export_pack(app: &mut App, name: &str) -> Option<PathBuf> {
    let safe: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let path = rfd::FileDialog::new()
        .set_title("Paketi Dışa Aktar")
        .set_file_name(format!("{safe}.rbxcursor"))
        .add_filter("RBX Cursor Paketi", &["rbxcursor"])
        .add_filter("ZIP Arşivi", &["zip"])
        .save_file()?;
    match pack_manager::export_pack_to(name, &path) {
        Ok(()) => Some(path),
        Err(e) => {
            app.error("pack_export_error", e);
            None
        }
    }
}

pub struct BulkExport {
    packs: Vec<(String, bool)>,
    checks: Vec<bool>,
    all: bool,
}

impl BulkExport {
    pub fn open(app: &mut App) {
        let packs: Vec<(String, bool)> = pack_manager::list_packs().into_iter().map(|p| (p.name, p.animated)).collect();
        if packs.is_empty() {
            app.toast(t("export_packs_empty"), app::ToastKind::Error);
            return;
        }
        let n = packs.len();
        app.open(BulkExport { packs, checks: vec![true; n], all: true });
    }
}

impl Dialog for BulkExport {
    fn title(&self) -> String {
        t("export_packs_bulk_title")
    }
    fn body(&mut self, ui: &mut Ui, app: &mut App) -> DlgResult {
        ui.add(egui::Label::new(theme::muted(t("export_packs_bulk_desc"), 12.0)).wrap());
        ui.add_space(12.0);
        k::card(ui, 14.0, theme::R_CARD, None, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            if k::checkbox(ui, &mut self.all, theme::text(t("export_packs_select_all"), 13.0, W::Semi, theme::TEXT)) {
                self.checks.iter_mut().for_each(|c| *c = self.all);
            }
            for (i, (name, animated)) in self.packs.iter().enumerate() {
                ui.horizontal(|ui| {
                    k::checkbox(ui, &mut self.checks[i], theme::text(name, 13.0, W::Regular, theme::TEXT));
                    if *animated {
                        let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(14.0), egui::Sense::hover());
                        crate::icons::paint(ui, "film", r, theme::MUTED);
                    }
                });
            }
        });
        let mut res = DlgResult::Keep;
        dialog_actions(ui, |ui| {
            if k::button(ui, Btn::Primary, &t("export_packs_go")).clicked() {
                let names: Vec<String> = self.packs.iter().zip(&self.checks).filter(|(_, c)| **c).map(|(p, _)| p.0.clone()).collect();
                if names.is_empty() {
                    app.toast(t("export_packs_none"), app::ToastKind::Error);
                } else {
                    res = DlgResult::Close;
                    if let Some(dir) = rfd::FileDialog::new().set_title("Paketlerin kaydedileceği klasörü seç").pick_folder() {
                        spawn(
                            move || pack_manager::export_packs_bulk(&names, &dir),
                            |app, (ok, failed)| {
                                if !ok.is_empty() {
                                    app.ok(tf("packs_exported_bulk", &[("n", &ok.len())]));
                                }
                                if !failed.is_empty() {
                                    for (n, e) in &failed {
                                        rbxcs_core::config::log_error(&format!("{n}: {e}"));
                                    }
                                    app.toast(tf("packs_export_partial", &[("n", &failed.len())]), app::ToastKind::Error);
                                }
                            },
                        );
                    }
                }
            }
            if k::button(ui, Btn::Ghost, &t("cancel")).clicked() {
                res = DlgResult::Close;
            }
        });
        res
    }
}

// ---------------------------------------------------------------- dış paket (.rbxcursor çift tık)

pub struct ExternalPack {
    path: PathBuf,
}

impl ExternalPack {
    pub fn new(path: PathBuf) -> Self {
        ExternalPack { path }
    }
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

impl Dialog for ExternalPack {
    fn title(&self) -> String {
        t("external_pack_title")
    }
    fn width(&self) -> f32 {
        500.0
    }
    fn body(&mut self, ui: &mut Ui, _app: &mut App) -> DlgResult {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.add(egui::Label::new(theme::muted(t("external_pack_desc"), 12.0)).wrap());
        ui.label(theme::text(stem(&self.path), 14.0, W::Semi, theme::TEXT));
        ui.add(egui::Label::new(theme::muted(t("pack_trust_inline"), 12.0)).wrap());
        let mut res = DlgResult::Keep;
        dialog_actions(ui, |ui| {
            if k::button(ui, Btn::Primary, &t("external_pack_save")).clicked() {
                res = DlgResult::Close;
                let path = self.path.clone();
                spawn(
                    move || pack_manager::import_pack_from_path(&path),
                    |app, r| match r {
                        Ok(r) => {
                            app.packs.tab = if r.animated { "animated" } else { "normal" }.into();
                            app.navigate(View::Packs);
                            app.ok(tf("pack_imported", &[("name", &r.name)]));
                        }
                        Err(e) => app.error("pack_import_error", e),
                    },
                );
            }
            if k::button(ui, Btn::Ghost, &t("external_pack_apply")).clicked() {
                res = DlgResult::Close;
                let path = self.path.clone();
                spawn(
                    move || {
                        let buf = pack_manager::read_pack_file(&path)?;
                        pack_manager::apply_pack_from_buffer(&buf, &stem(&path), |r| {
                            app::anim().apply_result(r);
                            Ok(())
                        })
                    },
                    |app, r| match r {
                        Ok(r) => {
                            app.ok(tf("external_pack_applied", &[("name", &r.name)]));
                            app.refresh_all();
                        }
                        Err(e) => app.error("pack_apply_error", e),
                    },
                );
            }
            if k::button(ui, Btn::Ghost, &t("cancel")).clicked() {
                res = DlgResult::Close;
            }
        });
        res
    }
}

// ---------------------------------------------------------------- paket güvenliği

/// Oturumda bir kez paket güvenliği uyarısı gösterir; onaylanınca `then` çalışır.
pub fn with_pack_trust(app: &mut App, then: impl FnOnce(&mut App) + Send + 'static) {
    if app.trust_acked {
        then(app);
    } else {
        app.open(PackTrust { then: Some(Box::new(then)) });
    }
}

pub struct PackTrust {
    then: Option<Callback>,
}

impl Dialog for PackTrust {
    fn title(&self) -> String {
        t("pack_trust_title")
    }
    fn body(&mut self, ui: &mut Ui, app: &mut App) -> DlgResult {
        ui.add(egui::Label::new(theme::muted(t("pack_trust_body"), 13.0)).wrap());
        let mut res = DlgResult::Keep;
        dialog_actions(ui, |ui| {
            if k::button(ui, Btn::Primary, &t("pack_trust_continue")).clicked() {
                app.trust_acked = true;
                res = DlgResult::Close;
                if let Some(f) = self.then.take() {
                    f(app);
                }
            }
            if k::button(ui, Btn::Ghost, &t("pack_trust_discord")).clicked() {
                app::open_url("https://discord.gg/T2fqjr57Ep");
            }
            if k::button(ui, Btn::Ghost, &t("cancel")).clicked() {
                res = DlgResult::Close;
            }
        });
        res
    }
}

// ---------------------------------------------------------------- sürüm notları

pub fn open_changelog() {
    spawn(updates::fetch_latest, |app, r| match r {
        Ok(r) => {
            let notes = if r.notes.trim().is_empty() { t("changelog_empty") } else { r.notes.clone() };
            let version = r.version.clone().unwrap_or_else(|| updates::current_version().to_string());
            app.open(Changelog { title: format!("{} — v{}", t("changelog_title"), version), notes });
        }
        Err(e) => {
            rbxcs_core::config::log_error(&e.to_string());
            app.toast(t("changelog_error"), app::ToastKind::Error);
        }
    });
}

pub struct Changelog {
    title: String,
    notes: String,
}

impl Dialog for Changelog {
    fn title(&self) -> String {
        self.title.clone()
    }
    fn width(&self) -> f32 {
        640.0
    }
    fn body(&mut self, ui: &mut Ui, _app: &mut App) -> DlgResult {
        egui::Frame::new().fill(theme::FIELD).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::R_CONTROL).inner_margin(12).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(egui::RichText::new(&self.notes).font(egui::FontId::monospace(12.0)).color(theme::TEXT)).wrap().selectable(true));
            });
        });
        let mut res = DlgResult::Keep;
        dialog_actions(ui, |ui| {
            if k::button(ui, Btn::Primary, &t("changelog_close")).clicked() {
                res = DlgResult::Close;
            }
        });
        res
    }
}
