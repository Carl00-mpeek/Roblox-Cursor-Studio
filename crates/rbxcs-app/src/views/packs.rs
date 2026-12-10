//! Paketler sayfası (C# `UI/PacksView.cs`): normal / animasyonlu sekmeleri, arama, favori
//! süzgeci, etiketler, paylaşım, içe/dışa aktarma ve sürükle-bırak ile içe aktarma.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, vec2, Align2, Color32, Key, Sense, Ui, Vec2};
use rbxcs_core::json::JObj;
use rbxcs_core::pack_manager::{self, PackInfo};
use rbxcs_core::{config, cursor_manager, detector};
use rbxcs_native::discord;
use serde_json::Value;

use crate::app::{self, spawn, App, ToastKind};
use crate::dialogs::{self, BulkExport, NewAnimPack, NewPack};
use crate::loc::{cursor_name, t, tf};
use crate::theme::{self, argb, W};
use crate::ui_kit::{self as k, Btn};

pub struct PacksState {
    pub tab: String,
    search: String,
    search_applied: String,
    search_due: Option<Instant>,
    fav_only: bool,
    loaded_gen: u64,
    loading: bool,
    packs: Option<Result<Vec<PackInfo>, String>>,
    active: Option<String>,
    /// (paket adı, düzenlenen metin, odak verildi mi)
    editing_tags: Option<(String, String, bool)>,
}

impl PacksState {
    pub fn new() -> Self {
        PacksState {
            tab: "normal".into(),
            search: String::new(),
            search_applied: String::new(),
            search_due: None,
            fav_only: config::with(|c| rbxcs_core::json::truthy(c.get("packFavOnly"))),
            loaded_gen: 0,
            loading: false,
            packs: None,
            active: None,
            editing_tags: None,
        }
    }
}

impl Default for PacksState {
    fn default() -> Self {
        Self::new()
    }
}

fn url_escape(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn is_pack_file(p: &std::path::Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| e == "rbxcursor" || e == "zip")
}

impl App {
    fn load_packs(&mut self) {
        if self.packs.loading || self.packs.loaded_gen == self.gen {
            return;
        }
        self.packs.loading = true;
        let gen = self.gen;
        spawn(
            || {
                let packs = pack_manager::list_packs();
                let active = cursor_manager::active_info(&packs).active_pack_name;
                (packs, active)
            },
            move |app, (packs, active)| {
                app.packs.loading = false;
                app.packs.loaded_gen = gen;
                app.packs.packs = Some(Ok(packs));
                app.packs.active = active;
            },
        );
    }

    /// Paket dosyalarını (güvenlik onayından sonra) içe aktarır.
    pub fn import_pack_paths(&mut self, paths: Vec<PathBuf>) {
        let paths: Vec<PathBuf> = paths.into_iter().filter(|p| is_pack_file(p)).collect();
        if paths.is_empty() {
            return;
        }
        dialogs::with_pack_trust(self, move |_| {
            if paths.len() == 1 {
                let p = paths[0].clone();
                spawn(
                    move || pack_manager::import_pack_from_path(&p),
                    |app, r| match r {
                        Ok(r) => {
                            if r.animated {
                                app.packs.tab = "animated".into();
                            }
                            app.ok(tf("pack_imported", &[("name", &r.name)]));
                            app.invalidate();
                        }
                        Err(e) => app.error("pack_import_error", e),
                    },
                );
            } else {
                spawn(
                    move || pack_manager::import_packs_from_paths(&paths),
                    |app, (ok, failed)| {
                        for (p, e) in &failed {
                            config::log_error(&format!("{}: {e}", p.display()));
                        }
                        if !ok.is_empty() {
                            app.ok(tf("packs_imported_bulk", &[("n", &ok.len())]));
                        }
                        if !failed.is_empty() {
                            app.toast(tf("packs_import_partial", &[("n", &failed.len())]), ToastKind::Error);
                        }
                        app.invalidate();
                    },
                );
            }
        });
    }

    pub fn apply_pack_ui(&mut self, name: String) {
        spawn(
            move || app::apply_pack(&name, true),
            |app, r| match r {
                Ok(r) => {
                    discord::refresh();
                    app.ok(format!("\"{}\" {}", r.name, t("pack_applied_toast")));
                    app.tex.clear();
                    app.refresh_all();
                }
                Err(e) => app.error("pack_apply_error", e),
            },
        );
    }

    pub fn packs_ui(&mut self, ui: &mut Ui) {
        self.load_packs();
        // sürükle-bırak
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            self.import_pack_paths(dropped);
        }
        if let Some(due) = self.packs.search_due {
            if Instant::now() >= due {
                self.packs.search_applied = self.packs.search.trim().to_lowercase();
                self.packs.search_due = None;
            } else {
                ui.ctx().request_repaint_after(due - Instant::now());
            }
        }
        let animated_tab = self.packs.tab == "animated";
        crate::app::overlay_header(self, ui, &t("saved_packs"), |app, ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if animated_tab {
                if k::button(ui, Btn::PrimarySmall, &t("new_anim_pack")).clicked() {
                    NewAnimPack::open(app);
                }
            } else if k::button(ui, Btn::PrimarySmall, &t("new_pack")).clicked() {
                app.open(NewPack::new(false));
            }
            if k::icon_button(ui, Btn::Small, "export", &t("export_packs_bulk")).clicked() {
                BulkExport::open(app);
            }
            if k::icon_button(ui, Btn::Small, "import", &t("import_pack")).clicked() {
                dialogs::with_pack_trust(app, |app| {
                    if let Some(files) = rfd::FileDialog::new().set_title("Paket İçe Aktar").add_filter("RBX Cursor Paketi / ZIP", &["rbxcursor", "zip"]).pick_files() {
                        app.import_pack_paths(files);
                    }
                });
            }
        });
        // sekmeler
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (id, key) in [("normal", "packs_tab_normal"), ("animated", "packs_tab_animated")] {
                if k::button(ui, Btn::Tab(self.packs.tab == id), &t(key)).clicked() {
                    self.packs.tab = id.into();
                }
            }
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if k::input(ui, &mut self.packs.search, 320.0, &t("pack_search_placeholder")).changed() {
                self.packs.search_due = Some(Instant::now() + Duration::from_millis(150));
            }
            if k::icon_button(ui, Btn::Tab(self.packs.fav_only), "star", &t("pack_filter_fav")).clicked() {
                self.packs.fav_only = !self.packs.fav_only;
                config::set_key("packFavOnly", Value::Bool(self.packs.fav_only));
            }
            ui.label(theme::muted(t("pack_dropzone_hint"), 12.0));
        });
        ui.add_space(12.0);

        let list = match &self.packs.packs {
            None => return,
            Some(Err(_)) => {
                ui.label(theme::muted(t("packs_load_error"), 13.0));
                return;
            }
            Some(Ok(l)) => l.clone(),
        };
        let q = self.packs.search_applied.clone();
        let mut items: Vec<PackInfo> = list
            .into_iter()
            .filter(|p| p.animated == animated_tab)
            .filter(|p| !self.packs.fav_only || p.favorite)
            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.tags.iter().any(|t| t.to_lowercase().contains(&q)))
            .collect();
        items.sort_by(|a, b| b.favorite.cmp(&a.favorite).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        egui::ScrollArea::vertical().id_salt("page-packs").auto_shrink([false, false]).show(ui, |ui| {
            if items.is_empty() {
                ui.label(theme::muted(if animated_tab { t("no_anim_packs") } else { t("no_packs") }, 13.0));
                return;
            }
            // Sabit sütunlu, üste hizalı ızgara: farklı yükseklikteki kartlar kaymasın.
            const GAP: f32 = 14.0;
            const MIN_W: f32 = 240.0;
            let avail = ui.available_width();
            let cols = (((avail + GAP) / (MIN_W + GAP)).floor() as usize).max(1);
            let card_w = ((avail - GAP * (cols - 1) as f32) / cols as f32).floor();
            ui.spacing_mut().item_spacing.y = GAP;
            for row in items.chunks(cols) {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for p in row {
                        ui.allocate_ui_with_layout(vec2(card_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(card_w);
                            self.pack_card(ui, p);
                        });
                    }
                });
            }
            ui.add_space(16.0);
        });
    }

    /// Bir imleç türünün önizleme dokusu: animasyonlu pakette .ani (oynatılır), yoksa PNG.
    fn kind_preview(&mut self, ctx: &egui::Context, p: &PackInfo, kind: &str) -> Option<(egui::TextureId, Vec2)> {
        if let Some(f) = p.anis.get(kind) {
            if let Some(t) = self.tex.ani(ctx, f, 128) {
                return Some(t);
            }
        }
        p.thumbs.get(kind).and_then(|f| self.tex.file(ctx, f, 128, true))
    }

    fn pack_kinds(p: &PackInfo) -> Vec<&'static str> {
        detector::KINDS.iter().copied().filter(|k| p.anis.contains_key(*k) || p.thumbs.contains_key(*k)).collect()
    }

    fn pack_thumb_hover(&mut self, ui: &mut Ui, p: &PackInfo) {
        egui::Grid::new(("thumbs", &p.name)).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
            for (i, kind) in detector::KINDS.iter().enumerate() {
                ui.vertical(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
                    k::checker(ui.painter(), r, 6.0, 8);
                    if let Some((tex, size)) = self.kind_preview(ui.ctx(), p, kind) {
                        k::paint_fit(ui.painter(), tex, size, r, Vec2::splat(64.0));
                    }
                    ui.label(theme::muted(cursor_name(kind), 11.0));
                });
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    }

    fn pack_card(&mut self, ui: &mut Ui, p: &PackInfo) {
        let is_active = self.packs.active.as_deref() == Some(p.name.as_str());
        k::card(ui, 12.0, theme::R_CARD, is_active.then(theme::accent), |ui| {
            ui.set_width(ui.available_width());
            let (thumb, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 110.0), Sense::hover());
            ui.painter().rect_filled(thumb, 12, argb(0x40, 0, 0, 0));
            // Paketteki tüm imleçler yan yana (en fazla 4); .ani olanlar oynatılır.
            let kinds = Self::pack_kinds(p);
            if kinds.is_empty() {
                app::paint_center_text(ui, thumb, "—", 22.0, theme::MUTED);
            } else {
                let slot_w = thumb.width() / kinds.len() as f32;
                let icon = (slot_w - 16.0).clamp(28.0, 64.0);
                for (i, kind) in kinds.iter().enumerate() {
                    let slot = egui::Rect::from_min_size(thumb.left_top() + vec2(slot_w * i as f32, 0.0), vec2(slot_w, thumb.height()));
                    if let Some((tex, size)) = self.kind_preview(ui.ctx(), p, kind) {
                        k::paint_fit(ui.painter(), tex, size, slot, Vec2::splat(icon));
                    }
                }
            }
            if p.animated {
                let r = k::paint_icon_chip(ui, thumb.left_top() + vec2(8.0, 8.0), Align2::LEFT_TOP, "film", theme::accent(), 13.0);
                if ui.rect_contains_pointer(r) {
                    egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique(("anim-badge", &p.name)), egui::PopupAnchor::Pointer)
                        .show(|ui| ui.label(t("pack_anim_badge")));
                }
            }
            if !p.thumbs.is_empty() || !p.anis.is_empty() {
                resp.on_hover_ui(|ui| self.pack_thumb_hover(ui, p));
            }
            ui.add_space(10.0);
            k::label_trunc(ui, theme::text(&p.name, 14.0, W::Bold, theme::TEXT)).on_hover_text(&p.name);
            ui.add_space(4.0);
            // --- etiketler
            let editing = self.packs.editing_tags.as_ref().is_some_and(|e| e.0 == p.name);
            if editing {
                let (_, text, focused) = self.packs.editing_tags.as_mut().expect("düzenleme");
                let r = k::input(ui, text, 200.0, &t("pack_tags_placeholder"));
                if !*focused {
                    r.request_focus();
                    *focused = true;
                }
                let esc = ui.input(|i| i.key_pressed(Key::Escape));
                if esc {
                    self.packs.editing_tags = None;
                } else if r.lost_focus() {
                    let text = self.packs.editing_tags.take().map(|e| e.1).unwrap_or_default();
                    let mut tags: Vec<String> = Vec::new();
                    for tg in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                        if !tags.iter().any(|x| x.eq_ignore_ascii_case(tg)) {
                            tags.push(tg.to_string());
                        }
                    }
                    tags.truncate(12);
                    self.update_meta(&p.name, serde_json::json!({ "tags": tags }));
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    let (icon, color) = if p.favorite { ("star:fill", Color32::from_rgb(0xFA, 0xCC, 0x15)) } else { ("star", theme::MUTED) };
                    if k::button_ex(ui, Btn::Flat, Some(icon), "", Some(color), Vec2::ZERO).on_hover_text(t("pack_fav")).clicked() {
                        self.update_meta(&p.name, serde_json::json!({ "favorite": !p.favorite }));
                    }
                    for tg in &p.tags {
                        k::chip(ui, tg, argb(0x26, 0xFF, 0xFF, 0xFF), theme::TEXT);
                    }
                    if k::flat_icon(ui, "tag", &t("pack_tags_edit")).clicked() {
                        self.packs.editing_tags = Some((p.name.clone(), p.tags.join(", "), false));
                    }
                    if k::flat_icon(ui, "link", &t("pack_share")).clicked() && dialogs::export_pack(self, &p.name).is_some() {
                        let title: String = format!("Paylaşım: {}", p.name).chars().take(100).collect();
                        let body = format!(
                            "\"{}\" adlı cursor paketimi paylaşıyorum!\n\n(Az önce dışa aktardığın .rbxcursor dosyasını buraya sürükleyip bırak.)",
                            p.name
                        );
                        app::open_url(&format!(
                            "https://github.com/Carl00-mpeek/Roblox-Cursor-Studio/discussions/new?category=paylasimlar&title={}&body={}",
                            url_escape(&title),
                            url_escape(&body)
                        ));
                        self.info(t("pack_share_hint"));
                    }
                });
            }
            ui.add_space(10.0);
            // --- düğmeler
            let w = ((ui.available_width() - 12.0) / 3.0).floor();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let size = vec2(w, 28.0);
                let (style, label) = if is_active { (Btn::PrimarySmall, t("applied")) } else { (Btn::Small, t("pack_apply")) };
                if k::button_ex(ui, style, None, &label, None, size).clicked() {
                    self.apply_pack_ui(p.name.clone());
                }
                if k::button_ex(ui, Btn::Small, None, &t("pack_export"), None, size).clicked() && dialogs::export_pack(self, &p.name).is_some() {
                    self.ok(tf("pack_exported", &[("name", &p.name)]));
                }
                if k::button_ex(ui, Btn::Danger, None, &t("pack_remove"), None, size).clicked() {
                    let name = p.name.clone();
                    spawn(
                        {
                            let name = name.clone();
                            move || pack_manager::delete_pack(&name)
                        },
                        move |app, r| {
                            match r {
                                Ok(()) => app.ok(format!("\"{name}\" {}", t("pack_removed"))),
                                Err(e) => app.error("error", e),
                            }
                            app.invalidate();
                        },
                    );
                }
            });
        });
    }

    fn update_meta(&mut self, name: &str, partial: Value) {
        let Value::Object(partial) = partial else { return };
        let partial: JObj = partial;
        match pack_manager::update_meta(name, &partial) {
            Ok(_) => self.invalidate(),
            Err(e) => self.error("error", e),
        }
    }
}
