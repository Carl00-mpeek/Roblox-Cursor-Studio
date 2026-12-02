//! Ana pencere (C# `UI/MainWindow.cs` + `Shell`): arkaplan, üst çubuk, alt gezinme çubuğu,
//! Roblox durum rozeti, bildirimler (toast), modal pencereler, durum yenileme ve güncelleme
//! denetimi. Arka plan işleri `spawn` ile iş parçacığında yürür; sonuçları `run_ui` ile arayüze
//! döner (egui her karede `logic` içinde kuyruktaki işleri uygular).

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use eframe::egui::{self, pos2, vec2, Align2, Color32, Id, Key, Margin, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportCommand};
use rbxcs_core::json::JObjExt;
use rbxcs_core::{config, cursor_manager, detector, pack_manager};
use rbxcs_native::{anim_controller::AnimController, discord, hotkeys::HotkeyManager, tray::TrayIcon, updates};
use serde_json::Value;

use crate::loc::{t, tf};
use crate::textures::{self, TexCache};
use crate::theme::{self, argb, W};
use crate::ui_kit::{self as k, Btn};
use crate::{dialogs, imaging, views};

// ---------------------------------------------------------------- mesaj kuyruğu

pub type UiJob = Box<dyn FnOnce(&mut App) + Send>;

pub enum Msg {
    Run(UiJob),
    ShowWindow,
}

static TX: OnceLock<Sender<Msg>> = OnceLock::new();
static CTX: OnceLock<egui::Context> = OnceLock::new();
static RX: std::sync::Mutex<Option<Receiver<Msg>>> = std::sync::Mutex::new(None);

/// Kuyruğu hazırlar (pencere açılmadan önce bir kez).
pub fn init_channel() {
    let (tx, rx) = channel();
    let _ = TX.set(tx);
    *RX.lock().unwrap_or_else(|e| e.into_inner()) = Some(rx);
}

pub fn post(m: Msg) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(m);
    }
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

/// Arayüz iş parçacığında çalıştır.
pub fn run_ui(f: impl FnOnce(&mut App) + Send + 'static) {
    post(Msg::Run(Box::new(f)));
}

/// `work` arka planda çalışır, sonucu `done` ile arayüzde işlenir.
pub fn spawn<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut App, T) + Send + 'static) {
    let _ = std::thread::Builder::new().name("ui-job".into()).spawn(move || {
        let r = work();
        run_ui(move |app| done(app, r));
    });
}

pub fn toast_async(msg: String, kind: ToastKind) {
    run_ui(move |app| app.toast(msg, kind));
}

// ---------------------------------------------------------------- küreseller

pub fn hotkeys() -> &'static HotkeyManager {
    static H: OnceLock<HotkeyManager> = OnceLock::new();
    H.get_or_init(HotkeyManager::new)
}

pub fn tray() -> &'static TrayIcon {
    static T: OnceLock<TrayIcon> = OnceLock::new();
    T.get_or_init(|| {
        TrayIcon::new(
            std::sync::Arc::new(|| post(Msg::ShowWindow)),
            std::sync::Arc::new(|| {
                cleanup();
                std::process::exit(0);
            }),
        )
    })
}

pub fn anim() -> &'static AnimController {
    AnimController::instance()
}

pub fn configure_tray() {
    let on = config::with(|c| c.truthy("closeToTray"));
    tray().configure(on, Some(&t("tray_open")), Some(&t("tray_quit")), None);
}

/// Paket uygular; animasyonlu paketlerde `.ani` atamalarını da yapar.
pub fn apply_pack(name: &str, keep_last: bool) -> rbxcs_core::Result<pack_manager::ApplyResult> {
    let r = pack_manager::apply_pack_instant(name, keep_last)?;
    anim().apply_result(&r);
    Ok(r)
}

/// Kısayolları (hızlı paket geçişi + animasyon aç/kapa) yeniden kaydeder.
pub fn register_shortcuts() {
    let hk = hotkeys();
    hk.unregister_all();
    let (map, keys, anim_key) = config::with(|c| {
        (c.obj("quickSwitch").cloned().unwrap_or_default(), c.obj("quickSwitchKeys").cloned().unwrap_or_default(), c.str_or("animToggleKey", "").to_string())
    });
    for slot in ["1", "2", "3"] {
        let name = map.str_or(slot, "").to_string();
        if name.is_empty() {
            continue;
        }
        let mut acc = keys.str_or(slot, "").to_string();
        if acc.is_empty() {
            acc = format!("Control+Alt+{slot}");
        }
        let acc2 = acc.clone();
        let ok = hk.register(
            &acc,
            std::sync::Arc::new(move || {
                let name = name.clone();
                match apply_pack(&name, true) {
                    Ok(_) => {
                        let msg = tf("quickswitch_applied_toast", &[("slot", &slot), ("name", &name)])
                            .replace(&format!("Ctrl+Alt+{slot}"), &rbxcs_native::hotkeys::label(&acc2));
                        discord::refresh();
                        run_ui(move |app| {
                            app.toast(msg, ToastKind::Success);
                            app.refresh_all();
                        });
                    }
                    Err(e) => toast_async(format!("{} {}", t("quickswitch_error_toast"), e), ToastKind::Error),
                }
            }),
        );
        if !ok {
            config::log_error(&format!("Kısayol kaydedilemedi: {acc}"));
        }
    }
    let acc = if anim_key.is_empty() { "Control+Alt+0".to_string() } else { anim_key };
    if !hk.register(&acc, std::sync::Arc::new(|| {
        anim().toggle_enabled();
    })) {
        config::log_error(&format!("Kısayol kaydedilemedi: {acc}"));
    }
}

/// Çıkışta temizlik.
pub fn cleanup() {
    hotkeys().unregister_all();
    anim().shutdown();
    pack_manager::scheduler_stop();
    rbxcs_native::trail::stop();
    discord::stop();
    tray().configure(false, None, None, None);
}

pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // rundll32 ile varsayılan tarayıcı; kabuk yorumlaması yok.
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).creation_flags(0x0800_0000).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = url;
    }
}

pub fn short_version(v: &str) -> String {
    let v = if v.len() >= 8 && v[..8].eq_ignore_ascii_case("version-") { &v[8..] } else { v };
    v.chars().take(8).collect()
}

// ---------------------------------------------------------------- türler

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Normal,
    Success,
    Error,
}

/// "Sade" arkaplan: görsel yok, düz koyu zemin.
pub const BG_NONE: &str = "none";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Home,
    Packs,
    Anim,
    Fonts,
    Settings,
}

impl View {
    /// Alt menüdeki sırası (geçiş animasyonunun yönü için).
    fn order(self) -> i32 {
        match self {
            View::Home => 0,
            View::Packs => 1,
            View::Anim => 2,
            View::Fonts => 3,
            View::Settings => 4,
        }
    }
}

/// Sayfa geçişi: içerik kayarak ve belirginleşerek gelir.
const PAGE_ANIM_SECS: f32 = 0.24;
const PAGE_SLIDE_PX: f32 = 28.0;
/// Alt menüdeki vurgu hapının yeni sekmeye kayma süresi.
const NAV_ANIM_SECS: f32 = 0.28;

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(a.min + (b.min - a.min) * t, a.max + (b.max - a.max) * t)
}

/// Alt menü göstergesinin animasyon durumu.
struct NavAnim {
    index: usize,
    from: Rect,
    to: Rect,
    start: Instant,
}

impl NavAnim {
    fn current(&self, now: Instant) -> (Rect, bool) {
        let t = now.duration_since(self.start).as_secs_f32() / NAV_ANIM_SECS;
        if t >= 1.0 {
            (self.to, true)
        } else {
            (lerp_rect(self.from, self.to, ease_out_cubic(t)), false)
        }
    }
}

pub enum DlgResult {
    Keep,
    Close,
}

pub trait Dialog: Send {
    fn title(&self) -> String;
    fn width(&self) -> f32 {
        480.0
    }
    fn body(&mut self, ui: &mut Ui, app: &mut App) -> DlgResult;
    /// Kaydırılan gövdenin altında sabit duran eylem satırı (uzun diyaloglarda düğmeler hep
    /// görünür kalsın). `has_footer` true ise çağrılır.
    fn has_footer(&self) -> bool {
        false
    }
    fn footer(&mut self, _ui: &mut Ui, _app: &mut App) -> DlgResult {
        DlgResult::Keep
    }
}

#[derive(Default)]
pub struct RobloxStatus {
    pub checked: bool,
    pub found: bool,
    pub error: bool,
    pub version: String,
}

pub struct App {
    pub ctx: egui::Context,
    pub view: View,
    pub gen: u64,
    toast: Option<(String, ToastKind, Instant)>,
    modals: Vec<(u64, Box<dyn Dialog>)>,
    next_modal: u64,
    /// Gövdesi şu an çizilen modalın kimliği.
    pub current_modal: u64,
    pub tex: TexCache,
    bg: Option<(PathBuf, egui::TextureHandle)>,
    logo: Option<egui::TextureHandle>,
    pub roblox: RobloxStatus,
    was_running: bool,
    status_busy: bool,
    next_status: Instant,
    pub latest_update: Option<updates::ReleaseInfo>,
    pub trust_acked: bool,
    /// Bu karede bir kısayol kaydedici dinliyor mu (Esc modalı kapatmasın).
    pub recording: bool,
    last_size: Vec2,
    bounds_due: Option<Instant>,
    lang_seen: String,
    pub home: views::home::HomeState,
    pub packs: views::packs::PacksState,
    pub anim: views::anim::AnimState,
    pub fonts: views::fonts::FontsState,
    pub settings: views::settings::SettingsState,
    /// Alt menü düğmelerinin bir önceki karedeki yerleri (gösterge bunlara göre çizilir).
    dock_rects: Vec<Rect>,
    nav_anim: Option<NavAnim>,
    /// Sayfa geçişi: (başlangıç, yön: +1 sağdan, -1 soldan).
    page_anim: Option<(Instant, f32)>,
    rx: Receiver<Msg>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, launch_pack: Option<PathBuf>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let _ = CTX.set(ctx.clone());
        theme::install_fonts(&ctx);
        theme::install_style(&ctx);
        k::set_reduced_motion(&ctx, config::with(|c| c.truthy("reduceMotion")));
        let rx = RX.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_else(|| channel().1);
        let logo = imaging::decode(config::LOGO_PNG)
            .ok()
            .map(|img| ctx.load_texture("logo", textures::to_color_image(&img), textures::opts(false)));
        let mut app = App {
            ctx: ctx.clone(),
            view: View::Home,
            gen: 1,
            toast: None,
            modals: Vec::new(),
            next_modal: 1,
            current_modal: 0,
            tex: TexCache::default(),
            bg: None,
            logo,
            roblox: RobloxStatus::default(),
            was_running: false,
            status_busy: false,
            next_status: Instant::now() + Duration::from_secs(5),
            latest_update: None,
            trust_acked: false,
            recording: false,
            last_size: Vec2::ZERO,
            bounds_due: None,
            lang_seen: crate::loc::lang(),
            home: Default::default(),
            packs: views::packs::PacksState::new(),
            anim: Default::default(),
            fonts: Default::default(),
            settings: views::settings::SettingsState::new(),
            dock_rects: Vec::new(),
            nav_anim: None,
            page_anim: None,
            rx,
        };
        app.apply_background_from_config();
        app.refresh_status();
        if crate::crash::take_previous().is_some() {
            app.toast(t("crash_previous"), ToastKind::Error);
        }
        app.open_start_view();
        if let Some(p) = launch_pack {
            app.offer_external_pack(p);
        }
        app.check_for_updates(false, |_, _| {});
        std::thread::spawn(imaging::load_reference_profiles);
        app
    }

    // ------------------------------------------------------------ genel yardımcılar

    pub fn toast(&mut self, msg: impl Into<String>, kind: ToastKind) {
        self.toast = Some((msg.into(), kind, Instant::now()));
        self.ctx.request_repaint();
    }

    pub fn info(&mut self, msg: impl Into<String>) {
        self.toast(msg, ToastKind::Normal);
    }

    pub fn ok(&mut self, msg: impl Into<String>) {
        self.toast(msg, ToastKind::Success);
    }

    /// Hata bildirimi: `t(prefix) + " " + mesaj` (ve günlüğe yazar).
    pub fn error(&mut self, prefix_key: &str, e: impl std::fmt::Display) {
        let m = e.to_string();
        config::log_error(&m);
        self.toast(format!("{} {}", t(prefix_key), m), ToastKind::Error);
    }

    /// Tüm görünümler verilerini yeniden yüklesin.
    pub fn invalidate(&mut self) {
        self.gen += 1;
        self.ctx.request_repaint();
    }

    pub fn refresh_all(&mut self) {
        self.invalidate();
        self.refresh_status();
    }

    /// `RBXCS_START_VIEW` ortam değişkeniyle bir sayfa ya da diyalogla açılır (ekran görüntüsü
    /// testleri için): `home`, `packs`, `anim`, `fonts`, `settings[:general|appearance|effects|automation]`,
    /// `color` (renk değiştirici), `editor` (normal imleç düzenleyicisi).
    fn open_start_view(&mut self) {
        let Ok(v) = std::env::var("RBXCS_START_VIEW") else { return };
        let (page, sub) = v.split_once(':').map_or((v.as_str(), ""), |(a, b)| (a, b));
        match page {
            "packs" => self.view = View::Packs,
            "anim" => self.view = View::Anim,
            "fonts" => self.view = View::Fonts,
            "settings" => {
                self.view = View::Settings;
                if !sub.is_empty() {
                    self.settings.tab = sub.to_string();
                }
            }
            "color" => crate::editors::ColorChanger::open(self),
            "editor" => {
                let p = detector::current().and_then(|d| detector::cursor_path(&d, "arrow")).filter(|p| p.is_file());
                if let Some(p) = p {
                    crate::editors::Editor::open(self, "arrow", &p, false);
                }
            }
            _ => {}
        }
    }

    pub fn navigate(&mut self, v: View) {
        if v != self.view {
            let dir = if v.order() > self.view.order() { 1.0 } else { -1.0 };
            self.page_anim = Some((Instant::now(), dir));
            self.ctx.request_repaint();
        }
        self.view = v;
        self.invalidate();
    }

    /// Sayfa geçişinin bu karedeki (yatay kayma, opaklık) değeri.
    fn page_transition(&mut self) -> (f32, f32) {
        let Some((start, dir)) = self.page_anim else { return (0.0, 1.0) };
        if k::reduced_motion() {
            self.page_anim = None;
            return (0.0, 1.0);
        }
        let t = start.elapsed().as_secs_f32() / PAGE_ANIM_SECS;
        if t >= 1.0 {
            self.page_anim = None;
            return (0.0, 1.0);
        }
        self.ctx.request_repaint();
        let e = ease_out_cubic(t);
        (dir * PAGE_SLIDE_PX * (1.0 - e), 0.2 + 0.8 * e)
    }

    /// Alt menü göstergesinin bu karedeki yeri. Sekme değişince eski yerden yenisine kayar;
    /// aynı sekmede düğme yeri değişirse (pencere boyutu, dil) bekletmeden oraya oturur.
    fn nav_indicator(&mut self, index: usize, to: Rect) -> Rect {
        if k::reduced_motion() {
            self.nav_anim = None;
            return to;
        }
        let now = Instant::now();
        let next = match self.nav_anim.take() {
            Some(a) if a.index == index => NavAnim { to, from: if a.to == to { a.from } else { to }, ..a },
            Some(a) => NavAnim { index, from: a.current(now).0, to, start: now },
            None => NavAnim { index, from: to, to, start: now },
        };
        let (rect, done) = next.current(now);
        if !done {
            self.ctx.request_repaint();
        }
        self.nav_anim = Some(next);
        rect
    }

    pub fn open(&mut self, d: impl Dialog + 'static) -> u64 {
        let id = self.next_modal;
        self.next_modal += 1;
        self.modals.push((id, Box::new(d)));
        id
    }

    pub fn close_modal(&mut self, id: u64) {
        self.modals.retain(|m| m.0 != id);
    }

    pub fn confirm(&mut self, message: String, on_yes: impl FnOnce(&mut App) + Send + 'static) {
        self.open(dialogs::Confirm::new(message, on_yes));
    }

    // ------------------------------------------------------------ arkaplan

    pub fn list_backgrounds() -> Vec<(String, PathBuf, &'static str)> {
        let p = config::paths();
        let mut items = Vec::new();
        for (dir, src) in [(&p.bundled_bg, "bundled"), (&p.user_bg, "user")] {
            let Ok(rd) = std::fs::read_dir(dir) else { continue };
            let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
            files.sort_by_key(|p| p.to_string_lossy().to_lowercase());
            for f in files {
                let ext = f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                if ["png", "jpg", "jpeg", "webp"].contains(&ext.as_str()) {
                    items.push((f.file_name().unwrap_or_default().to_string_lossy().into_owned(), f, src));
                }
            }
        }
        items
    }

    pub fn apply_background_from_config(&mut self) {
        let list = Self::list_backgrounds();
        let chosen = config::get_str("background");
        if chosen == BG_NONE {
            self.bg = None;
            return;
        }
        let bg = list
            .iter()
            .find(|b| b.0 == chosen)
            .or_else(|| list.iter().find(|b| b.0 == "background.png"))
            .or_else(|| list.first());
        let Some((file, path, _)) = bg.cloned() else { return };
        if file != chosen {
            config::set_key("background", Value::String(file));
        }
        self.apply_background(&path);
    }

    pub fn apply_background(&mut self, path: &std::path::Path) {
        let w = self.ctx.input(|i| i.viewport().monitor_size.map(|s| s.x).unwrap_or(1920.0)).clamp(1280.0, 2560.0) as u32;
        let path = path.to_path_buf();
        let blur = config::with(|c| c.truthy("backgroundBlur"));
        spawn(
            {
                let path = path.clone();
                // Bulanık arkaplan küçük çözülüp bulanıklaştırılır; doku büyütülürken yumuşar.
                move || if blur { imaging::load_for_display(&path, 480).map(|i| imaging::blurred(&i, 4.0)) } else { imaging::load_for_display(&path, w) }
            },
            move |app, img| {
                if let Some(img) = img {
                    let tex = app.ctx.load_texture("background", textures::to_color_image(&img), textures::opts(false));
                    app.bg = Some((path, tex));
                }
            },
        );
    }

    fn paint_background(&self, ui: &Ui, rect: Rect) {
        let p = ui.painter();
        p.rect_filled(rect, 0, theme::WINDOW_BG);
        if let Some((_, tex)) = &self.bg {
            k::paint_fill(p, tex.id(), tex.size_vec2(), rect, 0);
            // Kullanıcının karartma ayarı (0–100): okunurluk için görselin üstüne siyah perde.
            let dim = config::with(|c| c.num_or("backgroundDim", 0.0)).clamp(0.0, 100.0);
            if dim > 0.0 {
                p.rect_filled(rect, 0, argb((dim * 2.2) as u8, 0, 0, 0));
            }
        }
        p.rect_filled(rect, 0, argb(0x2E, 0, 0, 0));
        let stops = [(0.0, argb(0xC7, 0, 0, 0)), (0.30, argb(0x66, 0, 0, 0)), (0.55, argb(0x38, 0, 0, 0)), (1.0, argb(0xB8, 0, 0, 0))];
        k::grid_overlay(p, rect, 1, 24, |_, v| k::stops(&stops, v));
        k::grid_overlay(p, rect, 32, 24, |u, v| {
            let (w, h) = (rect.width(), rect.height());
            let dx = (u - 0.5) * w / (0.6 * w);
            let dy = (v - 0.45) * h / (0.45 * h);
            let d = (dx * dx + dy * dy).sqrt();
            let a = if d <= 0.5 { 0.0 } else { ((d - 0.5) / 0.5).min(1.0) * 140.0 };
            argb(a as u8, 0, 0, 0)
        });
    }

    // ------------------------------------------------------------ durum / güncelleme

    pub fn refresh_status(&mut self) {
        if self.status_busy {
            return;
        }
        self.status_busy = true;
        self.next_status = Instant::now() + Duration::from_secs(5);
        let was_running = self.was_running;
        spawn(
            move || {
                let dirs = detector::roblox_dirs();
                let auto = cursor_manager::maybe_reinstall(&dirs);
                let font = rbxcs_core::font_manager::maybe_reapply(&dirs);
                let running = dirs.first().is_some_and(|d| d.is_running);
                let mut auto_applied = None;
                if running && !was_running {
                    let (on, last) = config::with(|c| (c.truthy("applyLastPackOnLaunch"), c.str_or("lastPack", "").to_string()));
                    if on && !last.is_empty() {
                        match apply_pack(&last, true) {
                            Ok(_) => {
                                auto_applied = Some(last);
                                discord::refresh();
                            }
                            Err(e) => config::log_error(&e.to_string()),
                        }
                    }
                }
                discord::set_roblox_running(running);
                (dirs.first().map(|d| d.version.clone()), running, auto, auto_applied, font)
            },
            |app, (version, running, auto, auto_applied, font)| {
                if let Some(Ok(_)) = font {
                    app.info(t("font_reapplied"));
                }
                app.status_busy = false;
                app.was_running = running;
                app.roblox = RobloxStatus { checked: true, found: version.is_some(), error: false, version: version.unwrap_or_default() };
                if let Some(e) = &auto.error {
                    config::log_error(e);
                }
                if auto.performed {
                    app.ok(tf("roblox_updated", &[("count", &auto.count)]));
                    app.invalidate();
                }
                if auto_applied.is_some() {
                    app.invalidate();
                }
            },
        );
    }

    /// Güncelleme denetimi (zorlanmadıysa yalnızca süresi geldiyse).
    pub fn check_for_updates(&mut self, force: bool, done: impl FnOnce(&mut App, Option<Result<updates::ReleaseInfo, String>>) + Send + 'static) {
        let last = config::with(|c| c.num_or("lastUpdateCheck", 0.0));
        let now = chrono::Utc::now().timestamp() as f64;
        if !force && now - last < updates::CHECK_INTERVAL.as_secs_f64() {
            done(self, None);
            return;
        }
        spawn(
            move || {
                let r = updates::fetch_latest().map_err(|e| e.to_string());
                config::set_key("lastUpdateCheck", rbxcs_core::json::num(chrono::Utc::now().timestamp() as f64));
                r
            },
            move |app, r| {
                match &r {
                    Ok(info) => app.latest_update = Some(info.clone()),
                    Err(e) => config::log_error(&format!("Güncelleme denetimi: {e}")),
                }
                done(app, Some(r));
            },
        );
    }

    pub fn offer_external_pack(&mut self, path: PathBuf) {
        if !path.is_file() {
            self.toast(format!("{} Dosya bulunamadı.", t("pack_import_error")), ToastKind::Error);
            return;
        }
        self.open(dialogs::ExternalPack::new(path));
    }

    // ------------------------------------------------------------ kare mantığı

    fn handle_messages(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Run(f) => f(self),
                Msg::ShowWindow => {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
            }
        }
    }

    fn window_logic(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && config::with(|c| c.truthy("closeToTray")) && tray().is_visible() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        // pencere boyutu (400 ms gecikmeyle kaydedilir)
        let (size, maximized) = ctx.input(|i| (i.viewport().inner_rect.map(|r| r.size()), i.viewport().maximized.unwrap_or(false)));
        if let Some(s) = size {
            if (s - self.last_size).length() > 0.5 {
                if self.last_size != Vec2::ZERO && !maximized {
                    self.bounds_due = Some(Instant::now() + Duration::from_millis(400));
                }
                self.last_size = s;
            }
        }
        if let Some(due) = self.bounds_due {
            if Instant::now() >= due {
                self.bounds_due = None;
                let s = self.last_size;
                config::set_key("windowBounds", serde_json::json!({ "width": s.x.round(), "height": s.y.round() }));
            } else {
                ctx.request_repaint_after(due - Instant::now());
            }
        }
        if Instant::now() >= self.next_status {
            self.refresh_status();
        }
        ctx.request_repaint_after(self.next_status.saturating_duration_since(Instant::now()).max(Duration::from_millis(100)));
        // dil değişimi
        let lang = crate::loc::lang();
        if lang != self.lang_seen {
            self.lang_seen = lang;
            configure_tray();
            self.invalidate();
        }
    }

    // ------------------------------------------------------------ çizim

    fn top_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        // boş alan: pencereyi sürükle / çift tıkla büyüt
        let drag = ui.interact(rect, Id::unique("titlebar-drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let m = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!m));
        }
        ui.horizontal_centered(|ui| {
            // --- marka
            let brand = ui
                .horizontal(|ui| {
                    if let Some(l) = &self.logo {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                        k::paint_fit(ui.painter(), l.id(), l.size_vec2(), r, Vec2::splat(36.0));
                    }
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(2.0);
                        ui.label(theme::text("RBX Cursor Studio", 15.0, W::Bold, theme::TEXT));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (dot, txt) = if !self.roblox.checked {
                                (theme::MUTED, t("checking"))
                            } else if self.roblox.error {
                                (theme::BAD, t("status_error"))
                            } else if self.roblox.found {
                                (theme::OK, t("ready"))
                            } else {
                                (theme::BAD, t("roblox_not_found"))
                            };
                            k::dot(ui, dot, 7.0);
                            ui.label(theme::muted(txt, 12.0));
                            ui.label(theme::muted(format!("v{}", updates::current_version()), 12.0));
                            if let Some(u) = self.latest_update.as_ref().filter(|u| u.available) {
                                let label = tf("update_available_badge", &[("version", &u.version.clone().unwrap_or_default())]);
                                if k::button(ui, Btn::PrimarySmall, &label).clicked() {
                                    self.settings.tab = "general".into();
                                    self.navigate(View::Settings);
                                }
                            }
                        });
                    });
                })
                .response;
            brand.on_hover_text(t("app_tagline_tooltip"));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let size = vec2(44.0, 32.0);
                if k::button_ex(ui, Btn::Close, Some("close"), "", None, size).on_hover_text(t("close")).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                if k::button_ex(ui, Btn::Flat, Some("maximize"), "", None, size).on_hover_text(t("maximize")).clicked() {
                    let m = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                    ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!m));
                }
                if k::button_ex(ui, Btn::Flat, Some("minimize"), "", None, size).on_hover_text(t("minimize")).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                ui.add_space(14.0);
                if k::icon_button(ui, Btn::Donate, "coffee", &t("donate")).on_hover_text(t("donate_tooltip")).clicked() {
                    open_url("https://buymeacoffee.com/carl00");
                }
                ui.add_space(6.0);
                if k::icon_button(ui, Btn::Discord, "discord", &t("discord_join")).on_hover_text(t("discord_join_tooltip")).clicked() {
                    open_url("https://discord.gg/T2fqjr57Ep");
                }
            });
        });
    }

    fn dock(&mut self, ui: &mut Ui) {
        let items = [(View::Home, "home", "home"), (View::Packs, "pack", "packs"), (View::Anim, "anim", "nav_animation"), (View::Fonts, "font", "nav_font"), (View::Settings, "settings", "settings")];
        // önce genişliği ölç
        let widths: Vec<f32> = items
            .iter()
            .map(|(_, _, key)| ui.painter().layout_no_wrap(t(key), theme::font(13.0, W::Semi), theme::TEXT).size().x + 16.0 + 7.0 + 36.0)
            .collect();
        let total = widths.iter().sum::<f32>() + 6.0 * (items.len() as f32 - 1.0) + 16.0;
        let h = 34.0 + 16.0;
        let area = ui.max_rect();
        let pill = Rect::from_center_size(pos2(area.center().x, area.center().y - 4.0), vec2(total, h));
        let p = ui.painter();
        p.rect_filled(pill, 24, k::glass_fill());
        p.rect_stroke(pill, 24, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(pill.shrink(8.0)).layout(egui::Layout::left_to_right(egui::Align::Center)));
        child.spacing_mut().item_spacing.x = 6.0;
        // Kayan vurgu: önceki karedeki düğme yerlerine göre, düğmelerin altına çizilir.
        let active = items.iter().position(|(v, _, _)| *v == self.view);
        let target = active.and_then(|i| self.dock_rects.get(i).copied().map(|r| (i, r)));
        let indicator = target.map(|(i, r)| self.nav_indicator(i, r));
        if let Some(r) = indicator {
            k::paint_accent_pill(child.painter(), r);
        }
        let mut rects = Vec::with_capacity(items.len());
        for (v, icon, key) in items {
            // Gösterge çizildiyse düğmeler saydam kalır; ilk karede klasik vurgulu düğme.
            let style = Btn::Nav(indicator.is_none() && self.view == v);
            let resp = k::icon_button(&mut child, style, icon, &t(key));
            rects.push(resp.rect);
            if resp.clicked() && self.view != v {
                self.navigate(v);
            }
        }
        self.dock_rects = rects;
        // sağ alt Roblox rozeti
        let (dot, text) = if !self.roblox.checked {
            (theme::MUTED, t("checking"))
        } else if self.roblox.found {
            let sv = short_version(&self.roblox.version);
            (theme::OK, if sv.is_empty() { t("roblox_active") } else { format!("{} • {}", t("roblox_active"), sv) })
        } else {
            (theme::BAD, t("roblox_not_found"))
        };
        let g = ui.painter().layout_no_wrap(text, theme::font(12.0, W::Semi), theme::TEXT);
        let size = vec2(g.size().x + 14.0 + 24.0, 30.0);
        let r = Rect::from_min_size(pos2(area.right() - 20.0 - size.x, area.bottom() - 26.0 - size.y), size);
        let p = ui.painter();
        p.rect_filled(r, 15, k::glass_fill());
        p.rect_stroke(r, 15, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
        p.circle_filled(pos2(r.left() + 15.0, r.center().y), 4.0, dot);
        p.galley(pos2(r.left() + 26.0, r.center().y - g.size().y / 2.0), g, theme::TEXT);
    }

    fn paint_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, kind, at)) = &self.toast else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 2.6 {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let (bg, border, fg) = match kind {
            ToastKind::Success => (argb(0xF2, 0x05, 0x2E, 0x16), theme::hex_color("#22C55E").unwrap_or(theme::OK), theme::hex_color("#BBF7D0").unwrap_or(theme::TEXT)),
            ToastKind::Error => (argb(0xF2, 0x4C, 0x05, 0x19), theme::BAD, theme::hex_color("#FECDD3").unwrap_or(theme::TEXT)),
            ToastKind::Normal => (argb(0xF2, 0x10, 0x10, 0x14), theme::LINE, theme::TEXT),
        };
        let alpha = if age > 2.3 { (2.6 - age) / 0.3 } else { (age / 0.15).min(1.0) };
        let screen = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("toast")));
        let g = p.layout(msg.clone(), theme::font(13.0, W::Semi), fg, 560.0 - 32.0);
        let size = g.size() + vec2(32.0, 20.0);
        let r = Rect::from_min_size(pos2(screen.center().x - size.x / 2.0, screen.bottom() - 110.0 - size.y), size);
        p.rect_filled(r, 12, bg.gamma_multiply(alpha));
        p.rect_stroke(r, 12, Stroke::new(1.0, border.gamma_multiply(alpha)), StrokeKind::Inside);
        p.galley(r.min + vec2(16.0, 10.0), g, fg.gamma_multiply(alpha));
    }

    fn show_modals(&mut self, ctx: &egui::Context) {
        let Some((id, mut d)) = self.modals.pop() else { return };
        self.current_modal = id;
        let n = self.modals.len();
        let title = d.title();
        let w = d.width();
        let mut close = false;
        let frame = egui::Frame::new()
            .fill(theme::MODAL_BG)
            .stroke(Stroke::new(1.0, theme::LINE))
            .corner_radius(theme::R_PANEL)
            .inner_margin(22)
            .shadow(egui::epaint::Shadow { offset: [0, 12], blur: 40, spread: 0, color: argb(0x99, 0, 0, 0) });
        let max_h = ctx.content_rect().height() - 60.0;
        egui::Modal::new(Id::unique(("modal", n))).backdrop_color(argb(0xB3, 0, 0, 0)).frame(frame).show(ctx, |ui| {
            let inner_w = (w - 44.0).min(ctx.content_rect().width() - 100.0);
            ui.set_width(inner_w);
            ui.horizontal(|ui| {
                ui.label(theme::text(title, 17.0, W::Bold, theme::TEXT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if k::flat_icon(ui, "close", &t("close")).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(12.0);
            // Taşan içerik fark edilsin: kaydırma çubuğu gerektiğinde hep görünür.
            // Ortalanmış modal alanı başta ekranın yarısı kadar yükseklik verir; en küçük
            // kaydırma yüksekliği olmadan uzun diyaloglar gereksiz yere kaydırmalı açılır.
            let footer_h = if d.has_footer() { 60.0 } else { 0.0 };
            egui::ScrollArea::vertical()
                .max_height(max_h - 120.0 - footer_h)
                .min_scrolled_height(max_h - 120.0 - footer_h)
                .auto_shrink([false, true])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .show(ui, |ui| {
                ui.set_width(inner_w);
                if let DlgResult::Close = d.body(ui, self) {
                    close = true;
                }
            });
            if d.has_footer() {
                if let DlgResult::Close = d.footer(ui, self) {
                    close = true;
                }
            }
        });
        if !self.recording && ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if !close {
            self.modals.insert(n.min(self.modals.len()), (id, d));
        }
    }

    /// Kenarlıksız pencerede kenarlardan yeniden boyutlandırma.
    fn resize_edges(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let r = ctx.content_rect();
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        let m = 6.0;
        let (l, rr, tp, b) = (pos.x - r.left() < m, r.right() - pos.x < m, pos.y - r.top() < m, r.bottom() - pos.y < m);
        use egui::viewport::ResizeDirection as D;
        let dir = match (l, rr, tp, b) {
            (true, _, true, _) => Some(D::NorthWest),
            (_, true, true, _) => Some(D::NorthEast),
            (true, _, _, true) => Some(D::SouthWest),
            (_, true, _, true) => Some(D::SouthEast),
            (true, ..) => Some(D::West),
            (_, true, ..) => Some(D::East),
            (_, _, true, _) => Some(D::North),
            (_, _, _, true) => Some(D::South),
            _ => None,
        };
        let Some(dir) = dir else { return };
        let icon = match dir {
            D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
            D::NorthEast | D::SouthWest => egui::CursorIcon::ResizeNeSw,
            D::West | D::East => egui::CursorIcon::ResizeHorizontal,
            _ => egui::CursorIcon::ResizeVertical,
        };
        ctx.set_cursor_icon(icon);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_messages(ctx);
        self.window_logic(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.recording = false;
        let full = ui.max_rect();
        self.paint_background(ui, full);

        egui::Panel::top("top")
            .show_separator_line(false)
            .exact_size(64.0)
            .frame(egui::Frame::NONE.inner_margin(Margin { left: 20, right: 10, top: 0, bottom: 0 }))
            .show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("dock").show_separator_line(false).exact_size(92.0).frame(egui::Frame::NONE).show(ui, |ui| self.dock(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(Margin { left: 28, right: 28, top: 6, bottom: 0 }))
            .show(ui, |ui| {
                let (dx, alpha) = self.page_transition();
                if alpha < 1.0 {
                    ui.multiply_opacity(alpha);
                }
                let rect = ui.max_rect().translate(vec2(dx, 0.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| match self.view {
                    View::Home => self.home_ui(ui),
                    View::Packs => self.packs_ui(ui),
                    View::Anim => self.anim_ui(ui),
                    View::Fonts => self.fonts_ui(ui),
                    View::Settings => self.settings_ui(ui),
                });
            });

        self.show_modals(&ctx);
        self.paint_toast(&ctx);
        self.resize_edges(&ctx);
        // ince pencere kenarı
        ui.painter().rect_stroke(full, 0, Stroke::new(1.0, argb(0x26, 0xFF, 0xFF, 0xFF)), StrokeKind::Inside);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.02, 0.008, 0.012, 1.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        cleanup();
    }
}

/// Başlık satırı: solda başlık, sağda eylemler + kapat (görünüm "tam ekran panel" başlığı).
pub fn overlay_header(app: &mut App, ui: &mut Ui, title: &str, actions: impl FnOnce(&mut App, &mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(theme::title(title, 22.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if k::flat_icon(ui, "close", &t("close")).clicked() {
                app.navigate(View::Home);
            }
            ui.add_space(4.0);
            actions(app, ui);
        });
    });
    ui.add_space(14.0);
}

/// Satır sonuna hizalı modal eylemleri (sağdan sola eklenir: önce birincil).
/// Satır yüksekliği sabittir: aksi halde sağdan sola düzen kalan bütün yüksekliği alıp
/// düğmeleri ortalar ve uzun diyaloglarda düğmeler pencerenin altından taşar.
pub fn dialog_actions(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(18.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        add(ui)
    });
}

pub fn paint_center_text(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, theme::font(size, W::Regular), color);
}

/// Paket zamanlayıcısını config'e göre (yeniden) başlatır.
pub fn start_scheduler() {
    pack_manager::scheduler_start(std::sync::Arc::new(|r: &pack_manager::ApplyResult| {
        anim().apply_result(r);
        discord::refresh();
        let name = r.name.clone();
        run_ui(move |app| {
            app.ok(tf("scheduler_applied", &[("name", &name)]));
            app.refresh_all();
        });
    }));
}

/// Uygulamadan tamamen çıkar.
pub fn quit() -> ! {
    cleanup();
    std::process::exit(0)
}
