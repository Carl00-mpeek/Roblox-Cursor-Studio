//! Aşama 3 deneme programı: tıklama sesini çalar, imleç izini birkaç saniye her yerde gösterir,
//! kısayol ayrıştırmayı ve tepsi simgesini dener, güncelleme kontrolünü yapar.
//! Kullanım: `effects-demo [saniye]` (varsayılan 6).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rbxcs_core::json::parse_object;
use rbxcs_native::{click_sound, hotkeys, system, trail, updates, HotkeyManager, TrayIcon};

fn main() {
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(6);

    println!("Tıklama sesi çalınıyor (ses {:.1})...", click_sound::volume());
    click_sound::play();

    for combo in ["Control+Shift+F9", "Alt+K", "F23", "Control+Bilinmeyen"] {
        println!("Kısayol {combo:?} -> {:?} ({})", hotkeys::try_parse(combo), hotkeys::label(combo));
    }
    let hk = HotkeyManager::new();
    let pressed = Arc::new(AtomicBool::new(false));
    let p = pressed.clone();
    let ok = hk.register("Control+Alt+Shift+F12", Arc::new(move || p.store(true, Ordering::SeqCst)));
    println!("Ctrl+Alt+Shift+F12 kaydı: {ok}");

    let quit = Arc::new(AtomicBool::new(false));
    let q = quit.clone();
    let tray = TrayIcon::new(Arc::new(|| println!("Tepsi: aç")), Arc::new(move || q.store(true, Ordering::SeqCst)));
    tray.configure(true, Some("Aç"), Some("Çıkış"), Some("RBX Cursor Studio (demo)"));
    println!("Tepsi simgesi görünür: {}", tray.is_visible());

    println!("Başlangıçta çalıştırma kayıtlı mı: {}", system::startup_is_enabled());
    let inst = system::SingleInstance::new();
    println!("Tek örnek (ilk mi): {}", inst.is_first());

    let cfg = parse_object(
        r#"{"trailEnabled":true,"trailEverywhere":true,"trailColor":"rainbow","trailLength":24,"trailStyle":"star"}"#,
    )
    .unwrap();
    trail::apply_from_config(&cfg);
    println!("İmleç izi açık ({secs} sn) — fareyi gezdirin. Tepsi menüsündeki Çıkış ya da kısayol erken bitirir.");

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(secs) && !quit.load(Ordering::SeqCst) {
        if pressed.swap(false, Ordering::SeqCst) {
            println!("Kısayol basıldı!");
            click_sound::play();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    trail::stop();

    println!("Güncelleme kontrolü (şu an {})...", updates::current_version());
    match updates::fetch_latest() {
        Ok(r) => println!(
            "  en son: {:?}, yeni mi: {}, setup: {:?}, portable: {:?}",
            r.version,
            r.available,
            r.setup_asset.map(|a| a.name),
            r.portable_asset.map(|a| a.name)
        ),
        Err(e) => println!("  hata: {e}"),
    }
    drop(tray);
    drop(hk);
    println!("Bitti.");
}
