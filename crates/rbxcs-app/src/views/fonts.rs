//! Roblox oyun içi font değiştirici sayfası: font kütüphanesi (.ttf/.otf ekle, sil), canlı
//! önizleme ve Roblox'a uygulama / varsayılana dönme. Dosya işleri `font_manager`'dadır.

use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui::{self, vec2, Align2, Color32, FontData, FontFamily, FontId, Sense, Stroke, StrokeKind, Ui};
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use rbxcs_core::font_manager::{self, FontInfo};

use crate::app::{self, spawn, App};
use crate::loc::{t, tf};
use crate::theme::{self, argb, W};
use crate::ui_kit::{self as k, Btn};

#[derive(Default)]
pub struct FontsState {
    loaded_gen: u64,
    loading: bool,
    list: Vec<FontInfo>,
    active: Option<String>,
    /// Önizlemede gösterilen font (kütüphanedeki dosya adı); `None` = etkin font.
    preview: Option<String>,
    busy: bool,
    /// egui'ye yüklenmesi istenmiş önizleme fontları.
    requested: HashSet<String>,
}

const SAMPLE_BIG: &str = "Aa Bb Cc 123";
const SAMPLE_LINE: &str = "Hızlı kahverengi tilki tembel köpeğin üzerinden atlar — ĞÜŞİÖÇ ğüşıöç";

fn family_key(file: &str) -> String {
    format!("rbxcs-font:{file}")
}

fn is_font_file(p: &std::path::Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| font_manager::EXTENSIONS.contains(&e.as_str()))
}

impl App {
    fn fonts_reload(&mut self) {
        self.fonts.loaded_gen = self.gen;
        self.fonts.active = font_manager::active_font();
        if self.fonts.loading {
            return;
        }
        self.fonts.loading = true;
        spawn(font_manager::list_fonts, |app, list| {
            app.fonts.loading = false;
            if app.fonts.preview.as_ref().is_some_and(|p| !list.iter().any(|f| &f.file == p)) {
                app.fonts.preview = None;
            }
            app.fonts.list = list;
        });
    }

    /// Fontun egui ailesi; henüz yüklenmediyse yüklemeyi başlatır ve bu karede uygulama
    /// fontunu döndürür (yeni fontlar bir sonraki karede etkin olur).
    fn font_family(&mut self, ctx: &egui::Context, info: &FontInfo) -> FontFamily {
        let key = family_key(&info.file);
        let fam = FontFamily::Name(key.clone().into());
        if ctx.fonts(|f| f.families().contains(&fam)) {
            return fam;
        }
        if self.fonts.requested.insert(key.clone()) {
            if let Ok(bytes) = std::fs::read(&info.path) {
                ctx.add_font(FontInsert::new(&key, FontData::from_owned(bytes), vec![InsertFontFamily { family: fam, priority: FontPriority::Highest }]));
                ctx.request_repaint();
            }
        }
        FontFamily::Proportional
    }

    pub fn import_font_paths(&mut self, paths: Vec<PathBuf>) {
        let paths: Vec<PathBuf> = paths.into_iter().filter(|p| is_font_file(p)).collect();
        if paths.is_empty() {
            self.toast(t("font_only_ttf_otf"), app::ToastKind::Error);
            return;
        }
        spawn(
            move || paths.iter().map(|p| font_manager::import_font(p).map_err(|e| (p.clone(), e))).collect::<Vec<_>>(),
            |app, results| {
                let mut last = None;
                for r in results {
                    match r {
                        Ok(info) => last = Some(info),
                        Err((p, e)) => app.error("font_import_error", format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy())),
                    }
                }
                if let Some(info) = last {
                    app.ok(tf("font_imported", &[("name", &info.name)]));
                    app.fonts.preview = Some(info.file);
                }
                app.invalidate();
            },
        );
    }

    fn apply_font(&mut self, info: &FontInfo) {
        if self.fonts.busy {
            return;
        }
        self.fonts.busy = true;
        let (file, name) = (info.file.clone(), info.name.clone());
        spawn(
            move || font_manager::apply_font(&file),
            move |app, r| {
                app.fonts.busy = false;
                match r {
                    Ok(_) => {
                        app.ok(tf("font_applied", &[("name", &name)]));
                        app.fonts.preview = None;
                    }
                    Err(e) => app.error("font_apply_error", e),
                }
                app.invalidate();
            },
        );
    }

    fn restore_font(&mut self) {
        if self.fonts.busy {
            return;
        }
        self.fonts.busy = true;
        spawn(font_manager::restore_default, |app, r| {
            app.fonts.busy = false;
            match r {
                Ok(_) => app.ok(t("font_restored")),
                Err(e) => app.error("font_restore_error", e),
            }
            app.invalidate();
        });
    }

    pub fn fonts_ui(&mut self, ui: &mut Ui) {
        if self.fonts.loaded_gen != self.gen {
            self.fonts_reload();
        }
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            self.import_font_paths(dropped);
        }

        // --- başlık
        ui.add_space(6.0);
        let has_active = self.fonts.active.is_some();
        let busy = self.fonts.busy;
        let (mut add, mut restore) = (false, false);
        k::header_row(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(theme::title(t("font_title"), 28.0));
                ui.set_max_width(760.0);
                ui.add(egui::Label::new(theme::muted(t("font_desc"), 13.0)).wrap());
            },
            |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if k::flat_icon(ui, "close", &t("close")).clicked() {
                    self.navigate(app::View::Home);
                }
                add = k::button(ui, Btn::Primary, &t("font_add")).clicked();
                if has_active {
                    restore = ui.add_enabled_ui(!busy, |ui| k::button(ui, Btn::Ghost, &t("font_restore"))).inner.clicked();
                }
            },
        );
        if add {
            if let Some(files) = rfd::FileDialog::new().set_title(t("font_add")).add_filter("Font", &font_manager::EXTENSIONS).pick_files() {
                self.import_font_paths(files);
            }
        }
        if restore {
            self.confirm(t("font_restore_confirm"), |app| app.restore_font());
        }
        ui.add_space(16.0);

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            k::panel(ui, 22.0, |ui| self.font_preview(ui));
            ui.add_space(16.0);
            k::panel(ui, 22.0, |ui| self.font_library(ui));
            ui.add_space(16.0);
        });
    }

    fn font_preview(&mut self, ui: &mut Ui) {
        let active = self.fonts.active.clone().and_then(|f| self.fonts.list.iter().find(|i| i.file == f).cloned());
        let shown = self.fonts.preview.clone().and_then(|f| self.fonts.list.iter().find(|i| i.file == f).cloned()).or_else(|| active.clone());

        ui.label(theme::title(t("font_preview_title"), 18.0));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (dot, text) = match &active {
                Some(a) => (theme::OK, tf("font_active", &[("name", &a.name)])),
                None if self.fonts.active.is_some() => (theme::WARN, t("font_active_missing")),
                None => (theme::MUTED, t("font_default_active")),
            };
            k::dot(ui, dot, 7.0);
            ui.label(theme::muted(text, 12.0));
        });
        ui.add_space(14.0);

        let fam = match &shown {
            Some(info) => self.font_family(ui.ctx(), info),
            None => FontFamily::Proportional,
        };
        let w = ui.available_width();
        let (stage, _) = ui.allocate_exact_size(vec2(w, 150.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(stage, 14, argb(0x40, 0, 0, 0));
        p.rect_stroke(stage, 14, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
        p.text(stage.center() - vec2(0.0, 22.0), Align2::CENTER_CENTER, SAMPLE_BIG, FontId::new(46.0, fam.clone()), theme::TEXT);
        p.text(stage.center() + vec2(0.0, 36.0), Align2::CENTER_CENTER, SAMPLE_LINE, FontId::new(17.0, fam), theme::MUTED);
        if let Some(info) = &shown {
            let label = if Some(&info.file) == self.fonts.active.as_ref() { t("font_chip_active") } else { t("font_chip_preview") };
            k::paint_chip(ui, stage.right_top() + vec2(-10.0, 10.0), Align2::RIGHT_TOP, &format!("{label} · {}", info.name), argb(0x30, 0xFF, 0xFF, 0xFF), Color32::WHITE);
        }
        ui.add_space(10.0);
        ui.add(egui::Label::new(theme::muted(t("font_note"), 12.0)).wrap());
    }

    fn font_library(&mut self, ui: &mut Ui) {
        ui.label(theme::title(t("font_library_title"), 18.0));
        ui.label(theme::muted(tf("font_library_sub", &[("n", &self.fonts.list.len())]), 12.0));
        ui.add_space(14.0);
        if self.fonts.list.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 110.0), Sense::hover());
            let p = ui.painter();
            p.rect_stroke(r, 14, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
            let text = if self.fonts.loading { t("checking") } else { t("font_empty") };
            app::paint_center_text(ui, r, &text, 13.0, theme::MUTED);
            return;
        }
        let list = self.fonts.list.clone();
        let cols = k::grid_columns(ui.available_width(), 230.0, 4);
        k::uniform_grid(ui, &list, cols, 12.0, |ui, _, info| self.font_card(ui, info));
    }

    fn font_card(&mut self, ui: &mut Ui, info: &FontInfo) {
        let is_active = self.fonts.active.as_deref() == Some(info.file.as_str());
        let is_preview = self.fonts.preview.as_deref() == Some(info.file.as_str());
        let fam = self.font_family(ui.ctx(), info);
        let border = if is_active { Some(theme::accent()) } else if is_preview { Some(argb(0x66, 0xFF, 0xFF, 0xFF)) } else { None };
        k::card(ui, 12.0, 16, border, |ui| {
            ui.set_width(ui.available_width());
            let (stage, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::click());
            let p = ui.painter();
            p.rect_filled(stage, 12, if is_active { theme::accent_faint() } else { argb(0x40, 0, 0, 0) });
            p.rect_stroke(stage, 12, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
            p.text(stage.center(), Align2::CENTER_CENTER, "Aa", FontId::new(40.0, fam), theme::TEXT);
            if is_active {
                k::paint_icon_chip(ui, stage.right_top() + vec2(-8.0, 8.0), Align2::RIGHT_TOP, "check", theme::accent(), 24.0);
            }
            if resp.on_hover_text(t("font_click_preview")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.fonts.preview = if is_preview { None } else { Some(info.file.clone()) };
            }
            ui.add_space(10.0);
            k::label_trunc(ui, theme::text(&info.name, 14.0, W::Bold, theme::TEXT)).on_hover_text(&info.name);
            k::label_trunc(ui, theme::muted(&info.file, 11.0));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let half = vec2((ui.available_width() - 6.0) / 2.0, 28.0);
                if is_active {
                    ui.add_enabled_ui(false, |ui| k::button_ex(ui, Btn::Small, None, &t("font_in_use"), None, half));
                } else if ui.add_enabled_ui(!self.fonts.busy, |ui| k::button_ex(ui, Btn::PrimarySmall, None, &t("font_apply"), None, half)).inner.clicked() {
                    self.apply_font(info);
                }
                if k::button_ex(ui, Btn::Danger, None, &t("delete"), None, half).clicked() {
                    let (file, name) = (info.file.clone(), info.name.clone());
                    self.confirm(tf("font_delete_confirm", &[("name", &name)]), move |_| {
                        spawn(
                            move || font_manager::delete_font(&file),
                            |app, r| {
                                match r {
                                    Ok(()) => app.info(t("font_deleted")),
                                    Err(e) => app.error("error", e),
                                }
                                app.invalidate();
                            },
                        );
                    });
                }
            });
        });
    }
}
