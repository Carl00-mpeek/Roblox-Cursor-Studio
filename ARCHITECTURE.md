# RBX Cursor Studio — mimari ve teknik notlar

Uygulama Rust ile yazılmış yerel (native) bir Windows programıdır. Arayüz [egui](https://github.com/emilk/egui)
(eframe + OpenGL) ile çizilir; animasyonlu imleç, imleç izi, tepsi simgesi ve global kısayollar doğrudan
Win32 API'leriyle çalışır. 5.0.0'a kadar Electron, 6.0.0'da .NET Framework 4.8 / WPF
kullanılıyordu; 6.1.0 ile gelen Rust sürümü bu C# sürümünün birebir karşılığıdır (aynı veri, aynı paket biçimi, aynı arayüz).

## Neden?

| | Electron sürümü | .NET 4.8 sürümü | Rust sürümü |
|---|---|---|---|
| Süreç sayısı | 4–6 (main, renderer, GPU, utility, iz efekti, `cursor_helper.exe`) | 1 | 1 |
| Çalışma zamanı | Paketin içinde Chromium + Node (~150 MB) | Windows ile gelen .NET Framework 4.8 | Yok (tek, bağımsız exe) |
| Dağıtım | Setup / Portable (onlarca MB) | Tek exe (~3 MB) | Tek exe (~8 MB; görseller ve dil dosyası gömülü) |
| Roblox durum kontrolü (5 sn'de bir) | Her seferinde `powershell.exe` | Süreç API'si | Süreç API'si (`QueryFullProcessImageName`) |
| İmleç izi | Ekranı kaplayan şeffaf Chromium penceresi | Küçük katmanlı pencere | Küçük katmanlı pencere; fare durunca uyur |
| Animasyonlu imleç | Ayrı C++ süreci | Aynı süreçte arka plan iş parçacığı | Aynı süreçte arka plan iş parçacığı; yalnızca gerektiğinde çalışır |
| Discord RPC | `discord-rpc` npm paketi | Discord'un yerel IPC pipe'ı | Discord'un yerel IPC pipe'ı |

Ek kaynak tasarrufları:
- Animasyon motoru yalnızca bir `.ani` atanmış **ve** overlay açıkken, tıklama sesi açıkken ya da
  önizleme sırasında çalışır; Roblox ön planda değilken 200 ms'de bir uyanır ve yüksek zamanlayıcı
  çözünürlüğünü (`timeBeginPeriod`) bırakır.
- Arayüz yalnızca bir olay (fare, klavye, arka plan işi bitişi) olduğunda yeniden çizilir; pencere
  tepsiye küçültülünce çizim tamamen durur.
- Görseller (arkaplan, imleç önizlemeleri) gereken en büyük boyuta küçültülerek çözülür ve dokular
  dosyanın değişme zamanına göre önbelleğe alınır.

## Uyumluluk

Veri klasörü (`%APPDATA%\RBXCursorStudio`), `config.json`, paketler, geçmiş, `anim/config.json` ve
`.rbxcursor` biçimi önceki sürümlerle **birebir aynıdır**. Eski sürümlerin paketleri ve ayarları
olduğu gibi açılır; sürümler birbirinin `.rbxcursor` dosyalarını okuyabilir (bkz. `tests/compat` —
Electron sürümünün JS kodu ile iki yönlü çapraz test).

Tek örnek kilidi (mutex + named pipe adı), `.rbxcursor` dosya ilişkilendirmesi, "Windows
başlangıcında aç" kaydı ve kurulumdaki exe adı (`RBXCursorStudio.exe`) de C# sürümüyle aynıdır;
böylece Setup ile yapılan güncelleme kısayolları ve ayarları bozmaz.

## Derleme

Gereken: [Rust](https://rustup.rs) (kararlı sürüm). Uygulama yalnızca Windows'ta derlenir ve çalışır.

```bash
cargo build --release -p rbxcs-app
# çıktı: target/release/rbx-cursor-studio.exe
```

Dağıtım için yalnızca bu exe yeterlidir. Orijinal imleçler, arkaplanlar ve dil dosyası exe'nin
içine gömülüdür; ilk açılışta `%APPDATA%\RBXCursorStudio\bundled` altına çıkarılır.

`crates/rbxcs-app/build.rs` exe'ye simgeyi, sürüm bilgisini ve uygulama bildirimini
(`crates/rbxcs-app/app.manifest`: DPI farkındalığı, Common Controls v6, `asInvoker`) gömer.
MSVC araç zincirinde Windows SDK'daki `rc.exe`, GNU araç zincirinde `windres` kullanılır. GNU
derlemelerinde MinGW kendi bildirimini eklediği için bildirim gömülmez; DPI farkındalığı
`main.rs` içinde çalışma anında açılır.

GitHub Actions (`.github/workflows/build.yml`) her push'ta clippy'yi ve testleri çalıştırır, exe'yi
artifact olarak üretir; `v*` tag'lerinde `RBX Cursor Studio Portable <sürüm>.exe` ve
`installer/setup.iss`'ten Inno Setup ile derlenen `RBX Cursor Studio Setup <sürüm>.exe` dosyalarını
bir Release'e ekler (uygulamanın güncelleme denetleyicisi kurulum türüne göre bu adları arar).
Sürüm numarası kök `Cargo.toml` içindeki `[workspace.package] version` alanıdır.

### Güncelleme imzası

Uygulama içi güncelleyici exe'yi yalnızca SHA-256 özeti tutarsa çalıştırır. Özetin kaynağı
`crates/rbxcs-native/src/updates.rs` içindeki `UPDATE_PUBLIC_KEY` sabitine bağlıdır:

- **Tanımlıysa:** Release'teki `SHA256SUMS.txt`, CI'ın Ed25519 ile ürettiği `SHA256SUMS.txt.sig`
  imzasıyla doğrulanır; özet yalnızca bu imzalı dosyadan (ve o sürümün dosya adından) alınır.
  GitHub hesabı ya da Release ele geçirilse bile özel anahtar olmadan sahte exe kabul edilmez.
  İmzası olmayan Release'ler güncelleme olarak **yüklenmez**.
- **Boşsa:** GitHub'ın `digest` alanı ya da sürüm notlarındaki tablo kullanılır (yalnızca aktarım
  bütünlüğü).

Kurulum (bir kez):

1. `cargo run -p rbxcs-sign -- keygen` — bir anahtar çifti yazdırır (kendi bilgisayarınızda çalıştırın).
2. Özel anahtarı GitHub'da **Settings → Secrets and variables → Actions** altında
   `RBXCS_UPDATE_SIGNING_KEY` adıyla kaydedin; başka hiçbir yere koymayın.
3. Açık anahtarı `UPDATE_PUBLIC_KEY` sabitine yazıp yeni bir sürüm yayınlayın. Bu sürümden sonraki
   tüm Release'ler imzalı olmalıdır (iş akışı secret tanımlıysa tag derlemelerinde otomatik imzalar).

Özel anahtar kaybolursa yeni anahtarla yayınlanan sürüme eski sürümler otomatik güncellenemez;
kullanıcıların yeni sürümü bir kez elle indirmesi gerekir.

## Testler

```bash
cargo test --workspace                                         # birim testleri
cargo clippy --workspace --all-targets -- -D warnings

node tests/compat/make-fixtures.js . ./fx                      # eski JS kodundan (reference-js) girdiler
cargo run -p rbxcs-core --bin core-tests -- ./fx               # Rust tarafı karşılaştırma
node tests/compat/verify-output.js . ./fx                      # Rust çıktısını JS ile doğrula
```

Ekran görüntüleri (Linux'ta Wine ile; CI her push'ta çalıştırır, `ekran-goruntuleri` artifact'i):

```bash
cargo build --release -p rbxcs-app --target x86_64-pc-windows-gnu
tests/screenshots/run.sh target/x86_64-pc-windows-gnu/release/rbx-cursor-studio.exe ./screenshots
```

Senaryo sahte bir Roblox kurulumu ve örnek font kütüphanesi hazırlar; her sayfa uygulamanın
`RBXCS_START_VIEW` ortam değişkeniyle (`home`, `packs`, `anim`, `fonts`, `settings:<sekme>`,
`color`, `editor`) doğrudan açılır. Windows'a özel testler de aynı şekilde Wine'da koşabilir:
`CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=<wine sarmalayıcısı> cargo test --target x86_64-pc-windows-gnu`.

Elle deneme araçları: `cargo run -p rbxcs-native --bin anim-demo -- <dosya.ani>` (animasyon motoru)
ve `cargo run -p rbxcs-native --bin effects-demo` (tıklama sesi, imleç izi).

## Klasör yapısı

```
Cargo.toml                kök çalışma alanı (sürüm numarası burada)
assets/                   gömülü görseller (orijinal imleçler, arkaplanlar, logo) ve lang.json
crates/
  rbxcs-core/             arayüzden bağımsız çekirdek
    config.rs             config.json + veri yolları, gömülü varlıklar, hata günlüğü
    json.rs, pngzip.rs    JSON, PNG/ZIP
    detector.rs           Roblox sürüm/klasör algılama
    cursor_manager.rs     imleç uygulama/yedek/geri alma, geçmiş, otomatik düzeltme
    pack_format.rs        .rbxcursor biçimi (güvenlik doğrulamalarıyla)
    pack_manager.rs       paket yönetimi, zamanlayıcı
    bin/core_tests.rs     uyumluluk testi (tests/compat ile birlikte)
  rbxcs-native/           Win32'ye özgü katman
    anim_engine.rs        animasyonlu imleç motoru (eski cursor_helper.cpp karşılığı)
    anim_controller.rs    animasyon ayarları ve durum yönetimi
    win32.rs              Win32 yardımcıları + katmanlı overlay penceresi
    trail.rs, click_sound.rs   imleç izi, tıklama sesi
    discord.rs            Discord Rich Presence
    hotkeys.rs, tray.rs   global kısayollar, tepsi simgesi
    system.rs             tek örnek, başlangıçta aç, dosya ilişkilendirme
    updates.rs, http.rs   güncelleme kontrolü ve doğrulanmış (imzalı) indirme (WinHTTP)
  rbxcs-sign/             SHA256SUMS.txt imzalama aracı (CI) ve anahtar üretimi
  rbxcs-app/              egui arayüzü ve giriş noktası
    main.rs               tek örnek, servislerin başlatılması, ana pencere
    app.rs                pencere iskeleti, gezinme, bildirimler, modal yönetimi
    views/                Ana sayfa, Paketler, Animasyon, Ayarlar
    dialogs.rs, editors.rs    diyaloglar; imleç düzenleyici, renk değiştirici, bağlamda önizleme
    imaging.rs            görsel çözme (.cur/.ico dahil), editör çizimi, renklendirme, kontur/gölge
    theme.rs, ui_kit.rs, icons.rs   tema, ortak bileşenler, vektör simgeler
installer/setup.iss       Inno Setup kurulum betiği
tests/compat/             Electron sürümünün JS kodu ile paket biçimi çapraz testi
```
