//! Animasyon motoru için elle deneme aracı. Bir .ani dosyasını yükler ve Roblox'tan bağımsız
//! olarak masaüstünde imlecin üzerinde önizler (C#'taki "Önizle" düğmesiyle aynı yol).
//!
//! Kullanım: cargo run -p rbxcs-native --bin anim-demo -- [dosya.ani] [ms] [ölçek]

#[cfg(windows)]
fn main() {
    use rbxcs_native::{AnimEngine, AnimSettings};
    use std::time::{Duration, Instant};

    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| r"C:\Windows\Cursors\aero_busy.ani".into());
    let ms: i32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(4000);
    let scale: f64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2.0);

    let engine = AnimEngine::new();
    let settings = AnimSettings { scale, ..AnimSettings::default() };
    let t = Instant::now();
    match engine.set_ani("arrow", std::path::Path::new(&path), settings) {
        Ok(n) => println!("{path}: {n} kare yüklendi ({:?})", t.elapsed()),
        Err(e) => {
            eprintln!("HATA: {e}");
            std::process::exit(1);
        }
    }
    // Roblox ön planda olmadığından overlay yalnızca önizleme sırasında çizilir.
    assert!(engine.preview("arrow", ms), "önizleme başlatılamadı");
    println!("{ms} ms boyunca imlecin üzerinde önizleniyor...");
    std::thread::sleep(Duration::from_millis(800));
    report_overlay("önizleme sırasında");
    let until = Instant::now() + Duration::from_millis(ms as u64 + 300);
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    report_overlay("önizleme bitince");
    // Önizleme bittiğinde Roblox ön planda değilse iş parçacığı 200 ms'lik bekleme döngüsünde kalır.
    println!("iş parçacığı canlı: {}", engine.is_thread_alive());
    engine.clear("arrow");
    let until = Instant::now() + Duration::from_millis(600);
    while engine.is_thread_alive() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("temizlendikten sonra iş parçacığı canlı: {} (beklenen: false)", engine.is_thread_alive());
    engine.shutdown();
}

/// Overlay penceresinin görünürlüğünü ve konumunu yazdırır (çizimin gerçekten yapıldığını doğrulamak için).
#[cfg(windows)]
fn report_overlay(when: &str) {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetCursorPos, GetWindowRect, IsWindowVisible};
    let class = rbxcs_native::win32::wide("RBXCursorStudioOverlay");
    unsafe {
        let h = FindWindowW(class.as_ptr(), std::ptr::null());
        if h.is_null() {
            println!("[{when}] overlay penceresi yok");
            return;
        }
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetWindowRect(h, &mut r);
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        println!(
            "[{when}] overlay görünür: {}, dikdörtgen: ({},{})-({},{}) {}x{}, imleç: ({},{})",
            IsWindowVisible(h) != 0,
            r.left,
            r.top,
            r.right,
            r.bottom,
            r.right - r.left,
            r.bottom - r.top,
            pt.x,
            pt.y
        );
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("anim-demo yalnızca Windows'ta çalışır.");
}
