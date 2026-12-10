# Değişiklikler / Changelog

## 7.0.1

### 🐛 Düzeltmeler
- **Paket önizlemeleri:** Animasyonlu (.ani) paketlerin kartları ve üzerine gelince açılan önizleme boş görünüyordu; artık .ani imleçler kartta, önizlemede ve Animasyon sayfasında oynatılıyor.
- **Paket kartları:** Kartlar eşit genişlikte, üstten hizalı bir ızgaraya dizildi; farklı yükseklikteki kartlar artık kaymıyor. Her kart paketteki tüm imleçleri gösteriyor (eskiden yalnızca ilkini).
- **Uygulanmış paketi silme:** Uygulanmış ("Uygulandı") paketi kaldırırken "Dosya başka bir işlem tarafından kullanıldığından… (os error 32)" hatası çıkıyor, paketin boş klasörü listede kalıyordu. Artık paket sorunsuz siliniyor; uygulanmış paketin üzerine kaydetme ve içe aktarma da aynı şekilde düzeltildi.

## 7.0.1 (English)

### 🐛 Fixes
- **Pack previews:** Cards and hover previews of animated (.ani) packs were blank; .ani cursors now play on the card, the hover preview and the Animation page.
- **Pack cards:** Cards sit in an equal-width, top-aligned grid, so cards of different heights no longer stagger. Each card shows all of the pack's cursors instead of only the first.
- **Removing the applied pack:** Removing the applied pack failed with "The process cannot access the file… (os error 32)" and left its empty folder in the list. The pack is now removed cleanly; overwriting or importing over the applied pack is fixed the same way.

## 7.0.0

> 6.1.0'dan bu yana yapılan her şey. English below.

### ✨ Yeni özellikler

**Roblox font değiştirici (yeni "Font" sayfası)**
- Oyundaki yazıların fontunu istediğin `.ttf` ya da `.otf` ile değiştir.
- **Font kütüphanesi:** "+ Font Ekle" ile ya da sürükle-bırak ile font ekle, sil. "Font bul" Google Fonts'u açar.
- **Canlı önizleme:** Büyük örnek, Türkçe harfli bir cümle (ĞÜŞİÖÇ) ve kalın yazı örneği. Fontta olmayan harfler kutu olarak görünür.
- **Kalın yazı için ayrı font:** Başlıklar ve kalın metinler için farklı bir font seçilebilir.
- **Nerede kullanılsın:** "Her yer" ya da "Seçtiklerim"; Roblox'un yazı ailelerinden (Builder Sans, Gotham, Source Sans Pro…) istediklerini işaretle. Seçimden çıkan aile orijinal fontuna döner.
- Seçimler "Uygula"ya basılana kadar taslaktır; bekleyen değişiklik olduğunda belirtilir.
- Orijinal font dosyaları her Roblox sürümü için yedeklenir; "Varsayılana Dön" geri yükler. Emoji fontlarına dokunulmaz.
- Otomatik Düzeltme açıksa Roblox güncellenince font kendiliğinden yeniden uygulanır.
- Eklenen fontlar yüklenmeden önce yapısal olarak doğrulanır (en fazla 32 MB).

**Yeni renk değiştirici** (toplu renk değiştirici ve imleç düzenleyici)
- **Boya:** İmleci seçtiğin renge çevirir; gölgeler ve koyu kenar korunur. **Beyaz imleçler de artık boyanıyor** (eskiden hiç değişmiyordu). Tamamen koyu imleçler de boyanır.
- **Ton kaydır:** Renkli imleçlerin renklerini doygunluk ve parlaklığı koruyarak döndürür; ton şeridi hangi derecenin hangi renk olduğunu gösterir.
- 9 hazır renk (beyaz dahil), özel renk seçici ve **güç** kaydırıcısı (orijinalle karıştırır).
- Eski 24'lü varyasyon ızgarası kaldırıldı; hazır renkler aynı işi daha sade yapıyor.

**Görünüm seçenekleri**
- **Sistem rengi teması:** Windows'un vurgu rengini izler; çok koyu ya da çok açık renkler okunur tona çekilir.
- **Arkaplan:** Karartma kaydırıcısı, Bulanıklaştır anahtarı ve görselsiz **Sade** seçeneği.
- **Animasyonları azalt:** Tüm geçişler beklemeden yapılır (zayıf bilgisayarlar ve harekete duyarlı kullanıcılar için).

### 🎨 Tasarım
- **Ayarlar yeniden düzenlendi:** Genel, Görünüm, Efektler, Otomasyon sekmeleri; başlıklı bölümler. İmleç izi, tıklama sesi, zamanlayıcı ve geçmişin ayrıntıları yalnızca özellik açıkken görünür.
- Sürüm, güncelleme denetimi ve sürüm notları tek "Hakkında" satırında. "Roblox Sürümü" satırı (sağ alttaki rozette zaten görünüyor) ve Discord Rich Presence satırı kaldırıldı; Rich Presence çalışmaya devam ediyor.
- **Düz düğmeler:** Degrade ve parlama çizgisi yok; ana düğmeler tek renk vurgu, silme gibi yıkıcı düğmeler kırmızı yazılı sade düğme.
- Ayar satırları ve üst bar / alt menü arasındaki **beyaz çizgiler kaldırıldı**.
- **Daha az küçük yazı:** Ayar açıklamaları, sayfa alt başlıkları ve notlar artık başlığın üzerine gelince ipucu olarak görünür.
- **Animasyonlar:** Alt menüde vurgu kapsülü yeni sekmeye kayar; sayfalar yandan kayarak ve belirginleşerek gelir; "Boya / Ton kaydır" gibi seçimlerde vurgu hapı kayar.
- **İmleç kartları:** Orijinal imleçte yalnızca "Seç" var. Özel imleç seçilince "Seç" daralır, "Düzenle" ve "Kaldır" onun altından yanlara süzülerek çıkar. Dosya adları kaldırıldı.
- **Karşılama:** "Hoş geldin, …" artık Windows'taki adını kullanıyor.
- **Font sayfası:** "Font Ekle" ve "Font bul" önizlemenin altında; Normal yazı, Kalın yazı ve Nerede kullanılsın yan yana.
- **İmleç düzenleyici:** Kaydet ve İptal alt barda sabit, kaydırınca kaybolmuyor.
- Köşe yuvarlaklıkları tek ölçekte (düğme 10, kart 14, panel 18 piksel).
- Uygulama her zaman koyu temada; Windows açık temadayken açılır menüler artık açık renk görünmüyor.
- "Roblox açılınca son paketi uygula" yeni kurulumlarda varsayılan olarak açık.
- Destek bağlantısı güncellendi: buymeacoffee.com/carl00.

### 🐛 Düzeltmeler
- **Veri kaybı:** Paket adı `..` ya da `.` olarak yazılınca tüm veri klasörü ya da bütün paketler silinebiliyordu. Bu tür adlar, sondaki nokta/boşluklar ve Windows'a ayrılmış adlar (CON, NUL…) artık reddediliyor.
- Kaydetmeden uygulanan animasyonlu paket, uygulama yeniden açılınca Roblox'ta **görünmez imleç** bırakabiliyordu. Animasyon dosyaları artık kalıcı bir klasöre kopyalanıyor; açılışta dosyası kaybolmuş animasyonlar temizlenip normal imleç geri yükleniyor.
- Uzun diyaloglarda (renk değiştirici) kaydırıcı ve Uygula/İptal düğmeleri görünmüyordu.
- Sayfalar kaydırma konumunu paylaşıyordu; bir sayfada aşağı inince diğeri de aşağıda açılıyordu.
- Ayar satırlarında başlıklar anahtarlarla aynı hizada değildi.
- `.ani` zamanlaması: hız değerleri artık sıra adımlarına göre okunuyor; bozuk bir kare diğer karelerin sürelerini kaydırmıyor.

### 🔒 Güvenlik
- **Güncelleme indirme:** Dosya yalnızca yeni dosya olarak oluşturuluyor, doğrulandıktan sonra çalışana kadar değiştirilemeyecek şekilde kilitli tutuluyor ve bu kilit üzerinden yeniden doğrulanıyor; boyutu aşan indirmeler durduruluyor. SHA-256 kontrolü sürüyor.
- Elle seçilen dahil her `.ani` dosyası, Windows'un imleç yükleyicisine verilmeden önce yapısal olarak doğrulanıyor.
- Görseller çözülmeden önce boyut ve bellek sınırı uygulanıyor (sıkıştırma bombası koruması).
- Tek örnek iletişim kanalı (named pipe) başka bir sürecin ele geçirmesine ve ağdan bağlantıya kapalı.
- `error.log` 1 MB'ı geçince ayrılıyor; sınırsız büyümüyor.

### 🛠️ Teknik
- **Çökme kaydı:** Rust panikleri ve Windows hataları sürüm bilgisiyle `error.log`'a yazılıyor; bir sonraki açılışta "uygulama beklenmedik şekilde kapandı" uyarısı çıkıyor.
- `config.json` artık bir sürüm numarası taşıyor; ileride varsayılan değişikliklerinde bir kerelik geçiş yapılabilecek.
- Koddaki her metnin iki dilde de bulunduğunu kontrol eden testler.
- Font kütüphanesi değişmeyen dosyaları yeniden okumuyor.
- **CI ekran görüntüleri:** Her push'ta uygulama Linux'ta Wine ile açılıp 10 sayfanın görüntüsü `ekran-goruntuleri` artifact'i olarak ekleniyor (`tests/screenshots/run.sh`, `RBXCS_START_VIEW`).

### ⚠️ Bilinen konular
- Font değiştirici Roblox'un `content/fonts/families/*.json` dosyalarına dayanıyor; Roblox bu yapıyı değiştirirse "Roblox font klasörü bulunamadı" hatası verir. Kalın font, ağırlığı 600 ve üstü olan yüzlere uygulanır.
- Exe henüz kod imzalı değil; Windows SmartScreen uyarı verebilir.

---

## 7.0.0 (English)

> Everything since 6.1.0.

### ✨ New
**Roblox font changer (new "Font" page)**
- Replace the in-game font with any `.ttf` or `.otf`.
- **Font library:** add fonts with "+ Add Font" or drag and drop, delete them; "Find fonts" opens Google Fonts.
- **Live preview:** large sample, a sentence with Turkish letters and a bold sample; missing letters show as boxes.
- **Separate bold font** for headings and bold text.
- **Where to use it:** everywhere or only in the Roblox font families you tick (Builder Sans, Gotham, Source Sans Pro…); families you untick go back to their original font.
- Choices are a draft until "Apply"; pending changes are flagged.
- Original font files are backed up per Roblox version; "Restore Default" puts them back. Emoji fonts are left alone.
- With Auto-Reinstall on, the font is re-applied after Roblox updates.
- Added fonts are validated before use (max 32 MB).

**New color changer** (bulk color changer and cursor editor)
- **Paint** turns the cursor into the color you pick while keeping shading and the dark outline. **White cursors are now recolored too** (they used to stay white). Fully dark cursors are painted as well.
- **Shift hue** rotates the colors of colorful cursors, keeping saturation and lightness; a hue strip shows which angle is which color.
- 9 preset colors (white included), a custom color picker and a **strength** slider that blends with the original.
- The old 24-variation grid was replaced by the presets.

**Appearance options**
- **System color** theme follows your Windows accent color; very dark or very light accents are toned to stay readable.
- **Background:** dim slider, blur switch and a **Plain** option without an image.
- **Reduce animations:** all transitions happen instantly.

### 🎨 Design
- **Settings reorganized** into General, Appearance, Effects and Automation with titled sections. Trail, click sound, scheduler and history details only show while the feature is on.
- Version, update check and release notes share one "About" row. The "Roblox Version" row (already in the bottom-right badge) and the Discord Rich Presence row were removed; Rich Presence keeps working.
- **Flat buttons:** no gradient or shine line; primary buttons are a solid accent color, destructive buttons are red text on a neutral button.
- **No more white divider lines** between settings rows or under the top bar / above the dock.
- **Fewer small captions:** setting descriptions, page subtitles and notes are now hover tooltips.
- **Animations:** the dock's accent pill slides to the new tab, pages slide and fade in, segmented choices have a sliding pill.
- **Cursor cards:** original cursors show only "Select"; once a custom cursor is set, "Select" shrinks and "Edit" / "Remove" slide out from underneath it. File names were removed.
- **Welcome** uses your Windows display name.
- **Font page:** "Add Font" and "Find fonts" sit under the preview; regular font, bold font and scope are side by side.
- **Cursor editor:** Save and Cancel stay in a fixed footer.
- One corner-radius scale (button 10, card 14, panel 18 px).
- The app is always dark; combo boxes no longer turn light when Windows is in light mode.
- "Apply last pack when Roblox starts" is on by default for new installs.
- Support link updated: buymeacoffee.com/carl00.

### 🐛 Fixes
- **Data loss:** typing `..` or `.` as a pack name could delete the whole data folder or all packs. Such names, trailing dots/spaces and reserved Windows names (CON, NUL…) are now rejected.
- An animated pack applied without saving could leave an **invisible cursor** in Roblox after restarting the app. Its animation files are now copied to a permanent folder, and missing animations are cleared on startup with the normal cursor restored.
- Long dialogs (color changer) hid their slider and Apply/Cancel buttons.
- Pages shared one scroll position.
- Settings row titles were not aligned with their switches.
- `.ani` timing: rates are read per sequence step, and a broken frame no longer shifts other frames' durations.

### 🔒 Security
- **Update download:** the file is created fresh, kept locked against changes from verification until it starts, and re-verified through that lock; oversized downloads stop. The SHA-256 check stays.
- Every `.ani` file, including ones picked by hand, is structurally validated before reaching the Windows cursor loader.
- Images get size and memory limits before decoding (decompression-bomb protection).
- The single-instance pipe can no longer be squatted by another process or reached over the network.
- `error.log` rotates at 1 MB.

### 🛠️ Technical
- **Crash log:** panics and Windows exceptions are written to `error.log` with the app version; the next start shows a notice.
- `config.json` carries a version number for one-time migrations.
- Tests check that every UI string exists in both languages.
- The font library no longer re-reads unchanged files.
- **CI screenshots:** every push runs the app under Wine on Linux and uploads 10 page screenshots as the `ekran-goruntuleri` artifact (`tests/screenshots/run.sh`, `RBXCS_START_VIEW`).

### ⚠️ Known
- The font changer relies on Roblox's `content/fonts/families/*.json`; if Roblox changes that layout it reports "Roblox font folder not found". The bold font is applied to faces with weight 600 or more.
- The exe isn't code-signed yet; Windows SmartScreen may warn.
