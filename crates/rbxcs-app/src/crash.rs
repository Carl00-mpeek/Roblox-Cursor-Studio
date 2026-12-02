//! Çökme kaydı. Release derlemede panik anında süreç hemen sonlanır (`panic = "abort"`) ve
//! Windows'un kendi hataları (erişim ihlali gibi) hiç iz bırakmaz. Burada ikisi de
//! `error.log`'a sürüm bilgisiyle yazılır ve bir işaret dosyası bırakılır; uygulama bir sonraki
//! açılışta kullanıcıya önceki oturumun beklenmedik şekilde kapandığını söyler.

use std::io::Write;

use rbxcs_core::config;

const MARKER: &str = "last-crash.txt";

fn marker_path() -> std::path::PathBuf {
    config::paths().base.join(MARKER)
}

/// Kayıt; `config::log_error`'un kilidini kullanmaz (çökme o kilit tutulurken olmuş olabilir).
fn record(what: &str) {
    let line = format!("[{}] ÇÖKME v{} — {what}\n", config::now_iso(), env!("CARGO_PKG_VERSION"));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&config::paths().error_log) {
        let _ = f.write_all(line.as_bytes());
    }
    let _ = std::fs::write(marker_path(), line.trim_end());
}

/// Panik ve (Windows'ta) yakalanmamış yerel hata kaydını kurar.
pub fn install() {
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        record(&format!("panik ({}): {info}", thread.name().unwrap_or("?")));
    }));
    #[cfg(windows)]
    // SAFETY: süreç genelinde tek bir filtre kurulur; filtre yalnızca okuma yapar.
    unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(native_crash));
    }
}

#[cfg(windows)]
unsafe extern "system" fn native_crash(info: *const windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS) -> i32 {
    let (code, addr) = match info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
        Some(r) => (r.ExceptionCode as u32, r.ExceptionAddress as usize),
        None => (0, 0),
    };
    let base = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) as usize;
    record(&format!("Windows hatası 0x{code:08X}, adres exe+0x{:X}", addr.wrapping_sub(base)));
    0 // EXCEPTION_CONTINUE_SEARCH: Windows'un olağan davranışı sürsün.
}

/// Önceki oturum çöktüyse kaydı döndürür ve işareti siler.
pub fn take_previous() -> Option<String> {
    let p = marker_path();
    let s = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(p);
    Some(s)
}
