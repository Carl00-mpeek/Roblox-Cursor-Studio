//! Ana sayfa (C# `UI/HomeView.cs`): karşılama başlığı, Roblox'taki etkin imleçler (4 kart:
//! seç / düzenle / kaldır) ve hızlı araçlar (bağlamda önizleme, renk değiştirici, geri yükle).

use eframe::egui::{self, pos2, vec2, Align2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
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
                let name = rbxcs_native::system::greeting_name();
                let title = if name.is_empty() { t("welcome_anon") } else { tf("welcome", &[("name", &name)]) };
                ui.label(theme::title(title, 28.0));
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
                            None => (theme::MUTED, String::new()),
                        },
                    };
                    if !txt.is_empty() {
                        k::dot(ui, dot_c, 7.0);
                        ui.label(theme::muted(txt, 12.0));
                    }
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
            k::card(ui, 24.0, theme::R_CARD, None, |ui| {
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
        k::card(ui, 12.0, theme::R_CARD, custom.then(theme::accent), |ui| {
            ui.set_width(ui.available_width());
            // --- sahne
            let (stage, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(stage, theme::R_INNER, if custom { theme::accent_faint() } else { argb(0x40, 0, 0, 0) });
            p.rect_stroke(stage, theme::R_INNER, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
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
            ui.add_space(12.0);
            self.card_actions(ui, kind, custom, path.as_ref());
        });
    }

    /// Kart düğmeleri: özel imleç yoksa yalnızca "Seç" (tam genişlik). Seçilince "Seç" ortada
    /// daralır; "Düzenle" ve "Kaldır" onun altından sola ve sağa süzülerek çıkar (yan düğmeler
    /// "Seç"in kenarında kırpılır, böylece arkasından çıkıyormuş gibi görünür).
    fn card_actions(&mut self, ui: &mut Ui, kind: &str, custom: bool, path: Option<&std::path::PathBuf>) {
        let full = ui.available_width();
        let h = 30.0;
        let gap = 6.0;
        let t_ = k::tween(ui, egui::Id::unique(("card-actions", kind)), if custom { 100.0 } else { 0.0 }, 12.0) / 100.0;
        let third = (full - 2.0 * gap) / 3.0;
        let (row, _) = ui.allocate_exact_size(vec2(full, h), Sense::hover());
        let pick_w = egui::lerp(full..=third, t_);
        let pick_r = Rect::from_center_size(row.center(), vec2(pick_w, h));
        // Yan düğmeler sabit genişlikte; "Seç"in arkasındaki ortadan son yerlerine kayar.
        let hidden_x = row.center().x - third / 2.0;
        let edit_r = Rect::from_min_size(pos2(egui::lerp(hidden_x..=row.left(), t_), row.top()), vec2(third, h));
        let rem_r = Rect::from_min_size(pos2(egui::lerp(hidden_x..=row.right() - third, t_), row.top()), vec2(third, h));
        let edit_clip = Rect::from_min_max(row.min, pos2(pick_r.left() - gap * t_, row.bottom()));
        let rem_clip = Rect::from_min_max(pos2(pick_r.right() + gap * t_, row.top()), row.max);

        let button_at = |ui: &mut Ui, r: Rect, clip: Rect, style: Btn, label: &str, alpha: f32| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                if alpha < 1.0 {
                    ui.multiply_opacity(alpha);
                }
                ui.set_clip_rect(clip.intersect(ui.clip_rect()));
                k::button_ex(ui, style, None, label, None, r.size())
            })
            .inner
        };

        let show_sides = edit_clip.width() > 8.0;
        let alpha = (t_ * 1.6).min(1.0);
        let edit_clicked = show_sides && button_at(ui, edit_r, edit_clip, Btn::Small, &t("btn_edit"), alpha).clicked();
        let rem_clicked = show_sides && button_at(ui, rem_r, rem_clip, Btn::Danger, &t("btn_remove"), alpha).clicked();
        if button_at(ui, pick_r, row, Btn::Small, &t("btn_pick"), 1.0).clicked() {
            if let Some(file) = pick_image() {
                editors::Editor::open(self, kind, &file, true);
            }
        }
        if edit_clicked {
            match path {
                Some(p) if p.is_file() => editors::Editor::open(self, kind, p, false),
                _ => self.toast(t("cursor_edit_missing"), ToastKind::Error),
            }
        }
        if rem_clicked {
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
    }
}
