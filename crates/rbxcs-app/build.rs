//! Exe'ye Windows kaynaklarını gömer: simge (Gezgin, görev çubuğu, kurulum), uygulama bildirimi
//! (DPI farkındalığı, Common Controls v6, `asInvoker`) ve sürüm bilgisi (Özellikler > Ayrıntılar).
//!
//! MSVC araç zincirinde Windows SDK'daki `rc.exe`, GNU araç zincirinde `windres` kullanılır.
//! GNU'da bildirim gömülmez: MinGW kendi varsayılan bildirimini (asInvoker + longPathAware) her
//! exe'ye ekler ve ikinci bir bildirim çakışır. Bu derlemelerde DPI farkındalığı `main.rs`
//! içinde çalışma anında açılır. Yayımlanan exe CI'da MSVC ile derlenir ve tam bildirimi taşır.
//! Derleyici bulunamazsa yerel derleme yine de tamamlanır (yalnızca uyarı verilir); CI'da
//! (`CI` ortam değişkeni tanımlıyken) bu durum hata sayılır ki simgesiz exe yayımlanmasın.

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=../../assets/backgrounds/logo.ico");
    println!("cargo:rerun-if-env-changed=CI");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        res.set_manifest_file("app.manifest");
    }
    res.set_icon("../../assets/backgrounds/logo.ico")
        .set("ProductName", "RBX Cursor Studio")
        .set("FileDescription", "RBX Cursor Studio")
        .set("CompanyName", "Demhat Dayan")
        .set("LegalCopyright", "Copyright (c) 2026 Demhat Dayan")
        .set("OriginalFilename", "RBXCursorStudio.exe")
        .set("InternalName", "RBXCursorStudio");
    if let Err(e) = res.compile() {
        if std::env::var_os("CI").is_some() {
            panic!("Windows kaynakları gömülemedi: {e}");
        }
        println!("cargo:warning=Windows kaynakları (simge/bildirim) gömülemedi: {e}");
    }
}
