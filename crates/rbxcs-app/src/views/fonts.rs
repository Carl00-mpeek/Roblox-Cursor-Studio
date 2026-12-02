//! Roblox oyun içi font değiştirici sayfası: önizleme, seçim (normal yazı, kalın yazı, hangi
//! Roblox yazı ailelerinde kullanılacağı) ve font kütüphanesi. Dosya işleri `font_manager`'dadır.
//!
//! Sayfadaki seçim bir taslaktır; "Uygula" ile Roblox'a yazılır.

use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui::{self, vec2, Align2, Color32, FontData, FontFamily, FontId, Sense, Stroke, StrokeKind, Ui};
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use rbxcs_core::font_manager::{self, FontChoice, FontInfo, RobloxFamily};

use crate::app::{self, spawn, App};
use crate::loc::{t, tf};
use crate::theme::{self, argb, W};
use crate::ui_kit::{self as k, Btn};

const FIND_FONTS_URL: &str = "https://fonts.google.com";

#[derive(Default)]
pub struct FontsState {
    loaded_gen: u64,
    loading: bool,
    list: Vec<FontInfo>,
    families: Vec<RobloxFamily>,
    /// Roblox'ta şu an uygulanmış seçim.
    applied: Option<FontChoice>,
    /// Sayfada düzenlenen seçim (henüz uygulanmamış olabilir).
    draft: Option<FontChoice>,
    touched: bool,
    busy: bool,
    /// egui'ye yüklenmesi istenmiş önizleme fontları.
    requested: HashSet<String>,
}

const SAMPLE_BIG: &str = "Aa Bb Cc 123";
const SAMPLE_LINE: &str = "Hızlı kahverengi tilki tembel köpeğin üzerinden atlar · ĞÜŞİÖÇ ğüşıöç";

fn family_key(file: &str) -> String {
    format!("rbxcs-font:{file}")
}

fn is_font_file(p: &std::path::Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| font_manager::EXTENSIONS.contains(&e.as_str()))
}

fn combo(ui: &mut Ui, id: &str, width: f32, items: &[(String, String)], current: &str) -> Option<String> {
    let shown = items.iter().find(|(v, _)| v == current).map(|(_, l)| l.clone()).unwrap_or_default();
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

impl App {
    fn fonts_reload(&mut self) {
        self.fonts.loaded_gen = self.gen;
        self.fonts.applied = font_manager::current_choice();
        if self.fonts.loading {
            return;
        }
        self.fonts.loading = true;
        spawn(
            || (font_manager::list_fonts(), font_manager::roblox_families()),
            |app, (list, families)| {
                let s = &mut app.fonts;
                s.loading = false;
                s.list = list;
                s.families = families;
                let exists = |f: &str| s.list.iter().any(|i| i.file == f);
                if !s.touched {
                    s.draft = s.applied.clone().or_else(|| s.list.first().map(|f| FontChoice { regular: f.file.clone(), ..Default::default() }));
                }
                // Silinen dosyalar taslaktan düşer.
                if let Some(d) = &mut s.draft {
                    if d.bold.as_deref().is_some_and(|b| !exists(b)) {
                        d.bold = None;
                    }
                    if !exists(&d.regular) {
                        s.draft = s.list.first().map(|f| FontChoice { regular: f.file.clone(), ..Default::default() });
                    }
                }
            },
        );
    }

    /// Fontun egui ailesi; henüz yüklenmediyse yüklemeyi başlatır ve bu karede uygulama
    /// fontunu döndürür (yeni fontlar bir sonraki karede etkin olur).
    fn font_family(&mut self, ctx: &egui::Context, file: &str) -> FontFamily {
        let key = family_key(file);
        let fam = FontFamily::Name(key.clone().into());
        if ctx.fonts(|f| f.families().contains(&fam)) {
            return fam;
        }
        if self.fonts.requested.insert(key.clone()) {
            if let Some(info) = self.fonts.list.iter().find(|i| i.file == file) {
                if let Ok(bytes) = std::fs::read(&info.path) {
                    ctx.add_font(FontInsert::new(&key, FontData::from_owned(bytes), vec![InsertFontFamily { family: fam, priority: FontPriority::Highest }]));
                    ctx.request_repaint();
                }
            }
        }
        FontFamily::Proportional
    }

    fn font_name(&self, file: &str) -> String {
        self.fonts.list.iter().find(|i| i.file == file).map(|i| i.name.clone()).unwrap_or_else(|| file.to_string())
    }

    fn set_draft(&mut self, f: impl FnOnce(&mut FontChoice)) {
        if let Some(d) = &mut self.fonts.draft {
            f(d);
            self.fonts.touched = true;
        }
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
                    // İlk font eklendiyse taslak onunla başlasın.
                    if app.fonts.draft.is_none() {
                        app.fonts.draft = Some(FontChoice { regular: info.file, ..Default::default() });
                        app.fonts.touched = true;
                    }
                }
                app.invalidate();
            },
        );
    }

    fn apply_draft(&mut self) {
        let Some(choice) = self.fonts.draft.clone() else { return };
        if self.fonts.busy {
            return;
        }
        self.fonts.busy = true;
        let name = self.font_name(&choice.regular);
        spawn(
            move || font_manager::apply_choice(&choice),
            move |app, r| {
                app.fonts.busy = false;
                match r {
                    Ok(_) => {
                        app.ok(tf("font_applied", &[("name", &name)]));
                        app.fonts.touched = false;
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
            app.fonts.touched = false;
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
        let (mut add, mut find) = (false, false);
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
                find = k::button(ui, Btn::Ghost, &t("font_find")).on_hover_text(t("font_find_tip")).clicked();
            },
        );
        if add {
            if let Some(files) = rfd::FileDialog::new().set_title(t("font_add")).add_filter("Font", &font_manager::EXTENSIONS).pick_files() {
                self.import_font_paths(files);
            }
        }
        if find {
            app::open_url(FIND_FONTS_URL);
        }
        ui.add_space(16.0);

        egui::ScrollArea::vertical().id_salt("page-fonts").auto_shrink([false, false]).show(ui, |ui| {
            k::panel(ui, 22.0, |ui| self.font_preview(ui));
            ui.add_space(14.0);
            if self.fonts.draft.is_some() {
                k::panel(ui, 22.0, |ui| self.font_options(ui));
                ui.add_space(14.0);
            }
            k::panel(ui, 22.0, |ui| self.font_library(ui));
            ui.add_space(16.0);
        });
    }

    fn font_preview(&mut self, ui: &mut Ui) {
        ui.label(theme::title(t("font_preview_title"), 18.0));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (dot, text) = match &self.fonts.applied {
                Some(a) if self.fonts.list.iter().any(|i| i.file == a.regular) => (theme::OK, tf("font_active", &[("name", &self.font_name(&a.regular))])),
                Some(_) => (theme::WARN, t("font_active_missing")),
                None => (theme::MUTED, t("font_default_active")),
            };
            k::dot(ui, dot, 7.0);
            ui.label(theme::muted(text, 12.0));
        });
        ui.add_space(14.0);

        let draft = self.fonts.draft.clone();
        let regular = match &draft {
            Some(d) => self.font_family(ui.ctx(), &d.regular),
            None => FontFamily::Proportional,
        };
        let bold = match draft.as_ref().and_then(|d| d.bold.clone()) {
            Some(b) => self.font_family(ui.ctx(), &b),
            None => regular.clone(),
        };
        let w = ui.available_width();
        let (stage, _) = ui.allocate_exact_size(vec2(w, 170.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(stage, 14, argb(0x40, 0, 0, 0));
        p.rect_stroke(stage, 14, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
        let c = stage.center();
        p.text(c - vec2(0.0, 38.0), Align2::CENTER_CENTER, SAMPLE_BIG, FontId::new(44.0, regular.clone()), theme::TEXT);
        p.text(c + vec2(0.0, 16.0), Align2::CENTER_CENTER, SAMPLE_LINE, FontId::new(17.0, regular), argb(0xD0, 0xFF, 0xFF, 0xFF));
        p.text(c + vec2(0.0, 50.0), Align2::CENTER_CENTER, t("font_sample_bold"), FontId::new(18.0, bold), theme::TEXT);
        ui.add_space(10.0);
        ui.add(egui::Label::new(theme::muted(t("font_note"), 12.0)).wrap());
    }

    fn font_options(&mut self, ui: &mut Ui) {
        let Some(draft) = self.fonts.draft.clone() else { return };
        ui.label(theme::title(t("font_options_title"), 18.0));
        let fonts: Vec<(String, String)> = self.fonts.list.iter().map(|f| (f.file.clone(), f.name.clone())).collect();

        // normal yazı
        let mut pick_regular = None;
        k::settings_row(ui, &t("font_regular"), &t("font_regular_desc"), |ui| {
            pick_regular = combo(ui, "font-regular", 220.0, &fonts, &draft.regular);
        });
        if let Some(v) = pick_regular {
            self.set_draft(|d| d.regular = v);
        }

        // kalın yazı
        let mut bold_items = vec![(String::new(), t("font_bold_same"))];
        bold_items.extend(fonts.iter().cloned());
        let mut pick_bold = None;
        k::settings_row(ui, &t("font_bold"), &t("font_bold_desc"), |ui| {
            pick_bold = combo(ui, "font-bold", 220.0, &bold_items, draft.bold.as_deref().unwrap_or(""));
        });
        if let Some(v) = pick_bold {
            self.set_draft(|d| d.bold = Some(v).filter(|v| !v.is_empty()));
        }

        // nerede
        let (all, mine) = (t("font_scope_all"), t("font_scope_custom"));
        let mut scope = usize::from(draft.families.is_some());
        let mut scope_changed = false;
        let families = self.fonts.families.clone();
        let mut toggled: Option<(String, bool)> = None;
        let selected: Vec<String> = draft.families.clone().unwrap_or_default();
        let control = |ui: &mut Ui| scope_changed = k::segments(ui, "font-scope", &[all.as_str(), mine.as_str()], &mut scope, 240.0);
        if draft.families.is_some() {
            k::settings_block(ui, &t("font_scope"), &t("font_scope_desc"), control, |ui| {
                if families.is_empty() {
                    ui.label(theme::muted(t("font_families_missing"), 12.0));
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(16.0, 8.0);
                    for f in &families {
                        let mut on = selected.iter().any(|s| s.eq_ignore_ascii_case(&f.id));
                        if k::checkbox(ui, &mut on, f.name.as_str()) {
                            toggled = Some((f.id.clone(), on));
                        }
                    }
                });
            });
        } else {
            k::settings_row(ui, &t("font_scope"), &t("font_scope_desc"), control);
        }
        if scope_changed {
            // Seçtiklerim'e geçince en yaygın Roblox arayüz aileleri hazır işaretli gelsin.
            let defaults: Vec<String> = families
                .iter()
                .filter(|f| ["buildersans", "gothamssm", "gotham"].contains(&f.id.to_lowercase().as_str()))
                .map(|f| f.id.clone())
                .collect();
            self.set_draft(|d| d.families = (scope == 1).then_some(defaults));
        }
        if let Some((id, on)) = toggled {
            self.set_draft(|d| {
                let list = d.families.get_or_insert_with(Vec::new);
                list.retain(|x| !x.eq_ignore_ascii_case(&id));
                if on {
                    list.push(id);
                }
            });
        }

        // eylemler
        let draft = self.fonts.draft.clone();
        let pending = draft != self.fonts.applied;
        let invalid = draft.as_ref().is_some_and(|d| d.families.as_ref().is_some_and(|f| f.is_empty()));
        let busy = self.fonts.busy;
        let has_applied = self.fonts.applied.is_some();
        let (mut apply, mut restore) = (false, false);
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let text = if invalid {
                Some((t("font_pick_family"), theme::WARN))
            } else if pending {
                Some((t("font_pending"), theme::MUTED))
            } else {
                None
            };
            if let Some((s, c)) = text {
                ui.label(theme::text(s, 12.0, W::Regular, c));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if has_applied && !pending { t("font_reapply") } else { t("font_apply") };
                apply = ui.add_enabled_ui(!busy && !invalid, |ui| k::button(ui, Btn::Primary, &label)).inner.clicked();
                if has_applied {
                    restore = ui.add_enabled_ui(!busy, |ui| k::button(ui, Btn::Ghost, &t("font_restore"))).inner.clicked();
                }
            });
        });
        ui.add_space(4.0);
        if apply {
            self.apply_draft();
        }
        if restore {
            self.confirm(t("font_restore_confirm"), |app| app.restore_font());
        }
    }

    fn font_library(&mut self, ui: &mut Ui) {
        ui.label(theme::title(t("font_library_title"), 18.0));
        ui.label(theme::muted(tf("font_library_sub", &[("n", &self.fonts.list.len())]), 12.0));
        ui.add_space(14.0);
        if self.fonts.list.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 110.0), Sense::hover());
            ui.painter().rect_stroke(r, 14, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
            let text = if self.fonts.loading { t("checking") } else { t("font_empty") };
            app::paint_center_text(ui, r, &text, 13.0, theme::MUTED);
            return;
        }
        let list = self.fonts.list.clone();
        let cols = k::grid_columns(ui.available_width(), 220.0, 4);
        k::uniform_grid(ui, &list, cols, 12.0, |ui, _, info| self.font_card(ui, info));
    }

    fn font_card(&mut self, ui: &mut Ui, info: &FontInfo) {
        let draft = self.fonts.draft.clone();
        let is_regular = draft.as_ref().is_some_and(|d| d.regular == info.file);
        let is_bold = draft.as_ref().is_some_and(|d| d.bold.as_deref() == Some(info.file.as_str()));
        let fam = self.font_family(ui.ctx(), &info.file);
        k::card(ui, 12.0, 16, is_regular.then(theme::accent), |ui| {
            ui.set_width(ui.available_width());
            let (stage, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::click());
            let p = ui.painter();
            p.rect_filled(stage, 12, if is_regular { theme::accent_faint() } else { argb(0x40, 0, 0, 0) });
            p.rect_stroke(stage, 12, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
            p.text(stage.center(), Align2::CENTER_CENTER, "Aa", FontId::new(40.0, fam), theme::TEXT);
            let chip = if is_regular {
                Some(t("font_chip_regular"))
            } else if is_bold {
                Some(t("font_chip_bold"))
            } else {
                None
            };
            if let Some(c) = chip {
                k::paint_chip(ui, stage.right_top() + vec2(-8.0, 8.0), Align2::RIGHT_TOP, &c, argb(0x33, 0xFF, 0xFF, 0xFF), Color32::WHITE);
            }
            if resp.on_hover_text(t("font_click_select")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !is_regular {
                let file = info.file.clone();
                if self.fonts.draft.is_none() {
                    self.fonts.draft = Some(FontChoice { regular: file, ..Default::default() });
                    self.fonts.touched = true;
                } else {
                    self.set_draft(|d| d.regular = file);
                }
            }
            ui.add_space(10.0);
            k::label_trunc(ui, theme::text(&info.name, 14.0, W::Semi, theme::TEXT)).on_hover_text(&info.name);
            k::label_trunc(ui, theme::muted(&info.file, 11.0));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if k::button_ex(ui, Btn::Flat, None, &t("delete"), Some(theme::BAD), vec2(0.0, 0.0)).clicked() {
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
