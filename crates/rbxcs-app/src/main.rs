//! Giriş noktası (C# `App.cs`): tek örnek denetimi, servislerin başlatılması ve ana pencere.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use rbxcs_app::app::{self, Msg};
use rbxcs_app::loc::t;
use rbxcs_app::{imaging, loc, theme};
use rbxcs_core::config;
use rbxcs_core::json::{self, JObjExt};
use rbxcs_native::{click_sound, discord, system, trail};

fn find_pack_arg() -> Option<PathBuf> {
    std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("rbxcursor")) && p.is_file())
}

/// Bildirimdeki `PerMonitorV2` ayarının çalışma anı karşılığı (bildirimsiz GNU derlemeleri için;
/// bildirim zaten ayarladıysa çağrı sessizce başarısız olur). İmleç overlay'i fiziksel piksellerle
/// çalıştığı için herhangi bir pencere oluşturulmadan önce yapılmalı.
#[cfg(windows)]
fn enable_dpi_awareness() {
    use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    // SAFETY: parametresiz süreç ayarı; başka bir durumu etkilemez.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

fn main() {
    #[cfg(windows)]
    enable_dpi_awareness();
    let _ = config::paths().ensure_dirs();
    let pack_arg = find_pack_arg();

    let mut single = system::SingleInstance::new();
    if !single.is_first() {
        // Zaten açık: dosya yolunu (ya da öne gelme isteğini) ilk örneğe ilet.
        let msg = pack_arg.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "ACTIVATE".into());
        single.send_to_first(&msg);
        return;
    }

    std::panic::set_hook(Box::new(|info| config::log_error(&format!("panic: {info}"))));

    config::extract_bundled_assets();
    let cfg = config::snapshot();
    loc::set_language(config::language());
    theme::apply(&config::theme());

    // Kayıtlı "başlangıçta aç" tercihini işletim sistemiyle eşitle.
    if let Err(e) = system::startup_set(cfg.truthy("startOnBoot")) {
        config::log_error(&e.to_string());
    }

    app::init_channel();
    app::register_shortcuts();
    app::configure_tray();

    let anim = app::anim();
    anim.set_click_sound_enabled(cfg.truthy("clickSoundEnabled"));
    click_sound::set_volume(json::to_number(cfg.get("clickSoundVolume"), 0.6));
    click_sound::reload_custom();
    anim.on_click_sound(Arc::new(click_sound::play));
    anim.on_enabled_changed(Arc::new(|on| {
        app::run_ui(move |a| {
            a.ok(t(if on { "animcursor_toggled_on" } else { "animcursor_toggled_off" }));
            a.invalidate();
        })
    }));
    std::thread::spawn(move || anim.init_from_config());

    trail::apply_from_config(&cfg);
    discord::start();
    app::start_scheduler();

    single.listen(|msg| {
        app::post(Msg::ShowWindow);
        if !msg.is_empty() && msg != "ACTIVATE" {
            app::run_ui(move |a| a.offer_external_pack(PathBuf::from(msg)));
        }
    });
    std::thread::spawn(system::ensure_file_association);

    let bounds = cfg.obj("windowBounds").cloned().unwrap_or_default();
    let size = egui::vec2(bounds.num_or("width", 1180.0).max(1040.0) as f32, bounds.num_or("height", 760.0).max(660.0) as f32);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("RBX Cursor Studio")
        .with_inner_size(size)
        .with_min_inner_size([1040.0, 660.0])
        .with_decorations(false)
        .with_transparent(false)
        .with_maximized(bounds.truthy("maximized"));
    if let Ok(img) = imaging::decode(config::LOGO_PNG) {
        viewport = viewport.with_icon(egui::IconData { rgba: img.px, width: img.w as u32, height: img.h as u32 });
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let result = eframe::run_native("RBX Cursor Studio", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, pack_arg)))));
    if let Err(e) = result {
        config::log_error(&format!("Pencere açılamadı: {e}"));
    }
    app::cleanup();
    drop(single);
}
