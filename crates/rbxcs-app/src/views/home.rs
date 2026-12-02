//! Ana sayfa (C# `UI/HomeView.cs`): karşılama başlığı, Roblox'taki etkin imleçler (4 kart:
//! seç / düzenle / kaldır) ve hızlı araçlar (bağlamda önizleme, renk değiştirici, geri yükle).

use eframe::egui::{self, vec2, Align2, Sense, Stroke, StrokeKind, Ui, Vec2};
use rbxcs_core::cursor_manager::{self, ActiveCursorInfo};
use rbxcs_core::{detector, pack_manager};

use crate::app::{spawn, App, ToastKind};
use crate::editors;
use crate::loc::{cursor_name, t, tf};
use crate::theme::{self, argb, W};
use crate::ui_kit::{self as k, Btn};

#[derive(Default)]
pub struct HomeState {
    loaded_gen: u64,
    loading: bool,
    /// `None`: henüz yüklenmedi.
    pub info: Option<ActiveCursorInfo>,
}

pub const IMAGE_FILTER: [&str; 7] = ["png", "jpg", "jpeg", "webp", "cur", "ico", "bmp"];

pub fn pick_image() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().set_title(t("choose_image")).add_filter("Görseller (png, jpg, webp, cur, ico, bmp)", &IMAGE_FILTER).pick_file()
}

impl App {
    /// Etkin imleç bilgisini (gerekirse) arka planda yeniler.
    pub fn ensure_active_info(&mut self) {
        if self.home.loading || self.home.loaded_gen == self.gen {
            return;
        }
        self.home.loading = true;
        let gen = self.gen;
        spawn(
            || cursor_manager::active_info(&pack_manager::list_packs()),
            move |app, info| {
                app.home.loading = false;
                app.home.loaded_gen = gen;
                app.home.info = Some(info);
            },
        );
    }

    pub fn home_ui(&mut self, ui: &mut Ui) {
        self.ensure_active_info();
        // --- başlık
        ui.add_space(6.0);
        k::header_row(
            ui,
            |ui| {
                ui.label(theme::title(t("welcome"), 28.0));
                ui.label(theme::muted(t("welcome_sub"), 14.0));
            },
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if k::button_ex(ui, Btn::Ghost, Some("restore"), &t("restore"), Some(theme::AMBER), Vec2::ZERO).on_hover_text(t("restore_tooltip")).clicked() {
                    spawn(cursor_manager::restore_defaults, |app, r| {
                        match r {
                            Ok(n) if n > 0 => app.ok(tf("restore_done_count", &[("count", &n)])),
                            Ok(_) => app.info(t("no_backup")),
                            Err(e) => app.error("error", e),
                        }
                        app.tex.clear();
                        app.refresh_all();
                    });
                }
                if k::icon_button(ui, Btn::Ghost, "palette", &t("color_changer")).on_hover_text(t("color_changer_tooltip")).clicked() {
                    editors::ColorChanger::open(self);
                }
                if k::icon_button(ui, Btn::Ghost, "preview", &t("context_preview")).on_hover_text(t("context_preview_tooltip")).clicked() {
                    editors::ContextPreview::open(self);
                }
            },
        );
        ui.add_space(18.0);

        egui::ScrollArea::vertical().id_salt("page-home").auto_shrink([false, false]).show(ui, |ui| {
            k::panel(ui, 22.0, |ui| {
                ui.set_width(ui.available_width());
                self.active_panel(ui);
            });
            ui.add_space(16.0);
        });
    }

    fn active_panel(&mut self, ui: &mut Ui) {
        let info = self.home.info.clone();
        let loading = self.home.loading;
        k::header_row(
            ui,
            |ui| {
                ui.label(theme::title(t("active_title"), 18.0));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (dot_c, txt) = match &info {
                        None => (theme::MUTED, if loading { t("checking") } else { t("status_error") }),
                        Some(i) if !i.found => (theme::MUTED, String::new()),
                        Some(i) => match &i.active_pack_name {
                            Some(n) => (theme::OK, format!("\"{n}\" {}", t("pack_applied"))),
                            None => (theme::MUTED, t("not_registered")),
                        },
                    };
                    k::dot(ui, dot_c, 7.0);
                    ui.label(theme::muted(txt, 12.0));
                });
            },
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if k::flat_icon(ui, "refresh", &t("refresh")).clicked() {
                    self.tex.clear();
                    self.refresh_all();
                    self.ok(format!("{} ✓", t("refresh")));
                }
                if k::icon_button(ui, Btn::PrimarySmall, "pack", &t("pack_from_active_short")).on_hover_text(t("pack_from_active_tooltip")).clicked() {
                    self.open(crate::dialogs::NewPack::new(true));
                }
            },
        );
        ui.add_space(14.0);
        let Some(info) = info else { return };
        if !info.found {
            k::card(ui, 24.0, 16, None, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::text(t("active_empty_title"), 15.0, W::Semi, theme::TEXT));
                ui.add(egui::Label::new(theme::muted(t("active_empty_desc"), 13.0)).wrap());
            });
            return;
        }
        let kinds = detector::KINDS;
        k::uniform_grid(ui, &kinds, 4, 12.0, |ui, _, kind| self.cursor_card(ui, kind, &info));
    }

    fn cursor_card(&mut self, ui: &mut Ui, kind: &str, info: &ActiveCursorInfo) {
        let path = info.files.get(kind).cloned().flatten();
        let original = info.originals.get(kind).copied().unwrap_or(false);
        let custom = path.is_some() && !original;
        k::card(ui, 12.0, 16, custom.then(theme::accent), |ui| {
            ui.set_width(ui.available_width());
            // --- sahne
            let (stage, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(stage, 12, if custom { theme::accent_faint() } else { argb(0x40, 0, 0, 0) });
            p.rect_stroke(stage, 12, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
            match path.as_ref().and_then(|pp| self.tex.file(ui.ctx(), pp, 256, true)) {
                Some((tex, size)) => k::paint_fit(ui.painter(), tex, size, stage, Vec2::splat(96.0)),
                None => crate::app::paint_center_text(ui, stage, "—", 22.0, theme::MUTED),
            }
            let (chip, bg) = if path.is_none() {
                (t("chip_missing"), argb(0x40, 0xF4, 0x3F, 0x5E))
            } else if original {
                (t("chip_original"), argb(0x30, 0xFF, 0xFF, 0xFF))
            } else {
                (t("chip_custom"), theme::accent())
            };
            k::paint_chip(ui, stage.right_top() + vec2(-8.0, 8.0), Align2::RIGHT_TOP, &chip, bg, egui::Color32::WHITE);
            // --- ad
            ui.add_space(12.0);
            ui.label(theme::text(cursor_name(kind), 15.0, W::Bold, theme::TEXT));
            ui.add_space(2.0);
            ui.label(theme::muted(detector::target_file(kind).unwrap_or(""), 11.0)).on_hover_text(t("roblox_file"));
            ui.add_space(12.0);
            // --- düğmeler
            let w = ((ui.available_width() - 12.0) / 3.0).floor();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let size = vec2(w, 28.0);
                if k::button_ex(ui, Btn::Small, None, &t("btn_pick"), None, size).clicked() {
                    if let Some(file) = pick_image() {
                        editors::Editor::open(self, kind, &file, true);
                    }
                }
                let has = path.as_ref().is_some_and(|p| p.is_file());
                if ui.add_enabled_ui(has, |ui| k::button_ex(ui, Btn::Small, None, &t("btn_edit"), None, size)).inner.clicked() {
                    match &path {
                        Some(p) if p.is_file() => editors::Editor::open(self, kind, p, false),
                        _ => self.toast(t("cursor_edit_missing"), ToastKind::Error),
                    }
                }
                if ui.add_enabled_ui(has && !original, |ui| k::button_ex(ui, Btn::Danger, None, &t("btn_remove"), None, size)).inner.clicked() {
                    let name = cursor_name(kind);
                    let kind = kind.to_string();
                    self.confirm(tf("cursor_remove_confirm", &[("name", &name)]), move |_app| {
                        spawn(
                            move || cursor_manager::restore_one(&kind),
                            move |app, r| {
                                match r {
                                    Ok(_) => app.ok(tf("cursor_removed", &[("name", &name)])),
                                    Err(e) => app.error("error", e),
                                }
                                app.tex.clear();
                                app.refresh_all();
                            },
                        );
                    });
                }
            });
        });
    }
}
