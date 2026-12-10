# 🎨 RBX Cursor Studio

**Windows için Roblox imleç ve font değiştirici.** İmleçlerini kendine göre yap, hareketlendir, yeniden renklendir, oyundaki yazı tipini değiştir ve paketler arasında bir saniyede geçiş yap.

<p align="center">
  <a href="README.md">🇬🇧 English</a> •
  <a href="README.tr.md">🇹🇷 Türkçe</a>
</p>

<p align="center">
  <a href="../../releases/latest"><b>⬇️ En son sürümü indir (7.0.1)</b></a>
</p>

---

## ✨ Özellikler

### 🖱️ İmleçler
- Roblox'un tüm imleç türlerini (ok, uzak ok, I-beam, kilitli fare…) özelleştir, anında uygula
- Görseller 64×64 alana otomatik sığdırılır ve ortalanır; piksel kenarları keskin kalsın diye yumuşatma kapalıdır
- **Geçmiş:** kaydettiğin imleçler bir listede durur, tek tıkla yeniden uygulanır
- **Bağlamda önizleme:** imleçlerini gerçek boyutta, sahte bir Roblox ekranında dene (HUD, Oyna düğmesi, sohbet, Shift Lock)

### ✨ Animasyonlu imleçler (.ani)
- Her durum için bir `.ani` dosyası ata: **Normal, Tıklama, Yazı, Shift Lock**
- Tıklamayı geçiren, her zaman üstte, gerçek piksel saydamlıklı katman
- Boyut, hız, FPS (240'a kadar), otomatik ortalama ya da elle hotspot
- Herhangi bir animasyonu Roblox kapalıyken bile masaüstünde 6 saniye **önizle**
- Kısayolla aç/kapat (varsayılan `Ctrl+Alt+0`)

### 🎯 İmleç düzenleyici
- Otomatik boyutlandır + ortala, sadece ortala, boyutu sıfırla, 0.4×–3× yakınlaştırma, sürükleyerek konumlandır
- **Kontur ve gölge**, tek tıkla **erişilebilirlik** ön ayarı (kalın, yüksek kontrastlı kontur)
- **Boya / Ton kaydır** renk araçları (aşağıda)

### 🌈 Renk değiştirici
- Aktif tüm imleçleri bir kerede ya da düzenleyicide tek bir imleci yeniden renklendir
- **Boya** imleci seçtiğin renge çevirir (beyaz imleçler dahil), gölgeleri ve koyu kenarı korur
- **Ton kaydır** renkli imleçlerin renklerini döndürür
- 9 hazır renk, özel renk seçici ve orijinalle karıştıran güç kaydırıcısı

### 🔤 Font değiştirici
- Roblox'un oyun içi fontunu istediğin `.ttf` / `.otf` ile değiştir; **Font bul** Google Fonts'u açar
- Font kütüphanesi tut (düğmeyle ya da sürükle-bırak ile ekle)
- Türkçe harfler ve kalın yazı dahil canlı önizleme
- **Kalın** yazılar için ayrı font seç
- Fontu **her yerde** ya da yalnızca seçtiğin yazı ailelerinde (Builder Sans, Gotham, Source Sans Pro…) kullan
- Orijinaller yedeklenir; **Varsayılana Dön** Roblox'un fontlarını geri getirir; emoji fontlarına dokunulmaz

### 📦 Paketler
- İstediğin kadar paket oluştur; favorile, etiketle, ara
- `.rbxcursor` / `.zip` olarak dışa aktar; düğmeyle ya da sürükle-bırak ile içe aktar (tek veya çok dosya)
- **Paylaş** düğmesi: paketi dışa aktarır ve önceden doldurulmuş bir GitHub Discussions gönderisi açar
- `Ctrl+Alt+1/2/3` ile **hızlı geçiş**, Roblox açıkken de çalışır

### 🤖 Otomasyon
- **Roblox açılınca son paketi uygula**
- **Zamanlı / rastgele paket değiştirici:** her N dakikada bir, rastgele ya da sırayla; istersen seçili paketlerle sınırlı
- **Otomatik düzeltme:** en yeni Roblox istemcisini bulur, Roblox güncellenince imleçlerini ve fontunu geri koyar
- Roblox'un orijinal imleçlerini tek tıkla yedekle / geri yükle

### 🎆 Efektler *(beta)*
- **İmleç izi:** klasik, yıldız, kıvılcım, duman, ateş, kalp, gökkuşağı; renk ve uzunluk ayarı
- **Tıklama sesi:** Roblox ön plandayken her sol tıkta kısa bir ses; kendi ses dosyan ve ses seviyesi

### ⚙️ Uygulama ve ayarlar
- Ayarlar **Genel, Görünüm, Efektler, Otomasyon** sekmelerinde
- Renk temaları: mavi, mor, kırmızı, pembe, sarı ya da **Sistem rengi** (Windows vurgu rengini izler)
- Karartma / bulanıklık ayarlı özel arkaplan ya da sade arkaplan
- Yavaş bilgisayarlar ve harekete duyarlı kullanıcılar için **Animasyonları azalt**
- Türkçe / İngilizce, anında geçiş
- Windows başlangıcında aç, kapatınca tepsiye küçült
- Dahili güncelleme denetleyicisi (kurmadan önce SHA-256 özetini doğrular)
- Tüm ayarları tek bir JSON dosyasına yedekle / geri yükle
- Discord açıkken Discord Rich Presence
- Çökme kaydı: uygulama beklenmedik şekilde kapanırsa ayrıntılar `error.log`'a yazılır, bir sonraki açılışta haber verilir

### 💻 Platform
- Rust ile yazılmış yerel Windows uygulaması: tek ~8 MB'lık exe, tek süreç, düşük RAM ve işlemci kullanımı
- Windows 10/11, başka bir şey kurmana gerek yok (.NET ya da başka bir çalışma zamanı yok)

---

## 📥 İndir

İki dosyayı da [Releases](../../releases/latest) sayfasından al:

| Dosya | Ne işe yarar |
|---|---|
| `RBX Cursor Studio Setup 7.0.1.exe` | Kurulum. Kullanıcın için kurar (yönetici izni gerekmez), kısayol, `.rbxcursor` ilişkilendirmesi ve kaldırıcı ekler |
| `RBX Cursor Studio Portable 7.0.1.exe` | Tek exe. İndir ve çalıştır, kurulum yok |

Her sürümde dosyaların SHA-256 özetleri yer alır (notlarda ve `SHA256SUMS.txt` içinde). Yalnızca bu depodan indir.

---

## ❓ Sık sorulanlar

**Windows "bilgisayarınızı korudu" diyor**
Uygulama henüz kod imzalı değil, bu yüzden SmartScreen uyarı verebilir. **Ek bilgi → Yine de çalıştır**'a tıkla. Kaynak kodun tamamı bu depoda.

**Animasyonlu imleç görünmüyor**
- Exclusive tam ekran katmanları engeller; pencereli ya da kenarlıksız modu kullan
- İlk animasyonu atadıktan sonra Roblox'u yeniden başlat
- Animasyon sekmesindeki **Önizle** ile çizimin çalıştığını kontrol et
- Animasyonun kısayolla kapatılmadığından emin ol (`Ctrl+Alt+0`)

**"Roblox font klasörü bulunamadı"**
Font değiştirici Roblox'un `content/fonts/families` dosyalarına dayanır. Roblox bu yapıyı değiştirirse uygulama güncellenene kadar font uygulanamaz.

---

## ⚠️ Uyarı

RBX Cursor Studio bağımsız, topluluk yapımı bir araçtır, **Roblox Corporation ile bağlantısı yoktur**. Roblox'un belleğini okumaz, koduna enjekte olmaz. Yalnızca yerel Roblox klasöründeki imleç ve font dosyalarını değiştirir; animasyonlu imleçleri standart Windows API'leriyle ayrı bir katman olarak çizer. Roblox oyun dosyalarının değiştirilmesini resmi olarak desteklemez, bu yüzden **kullanım riski sana aittir**.

---

## 🔧 Kaynak koddan derleme

Windows'ta [Rust](https://rustup.rs) (kararlı sürüm) gerekir. `build.bat` dosyasına çift tıklaman da yeterli.

```bash
git clone https://github.com/Carl00-mpeek/Roblox-Cursor-Studio.git
cd Roblox-Cursor-Studio
cargo build --release -p rbxcs-app
# → target/release/rbx-cursor-studio.exe
```

Kodun düzeni için [ARCHITECTURE.md](ARCHITECTURE.md), sürüm geçmişi için [CHANGELOG.md](CHANGELOG.md).

---

## ☕ Destek

RBX Cursor Studio ücretsiz. Beğendiysen [bana bir kahve ısmarla](https://buymeacoffee.com/carl00) ya da bir ⭐ bırak. Hata veya fikir → [issue aç](../../issues).

## 📄 Lisans

[PolyForm Noncommercial License 1.0.0](LICENSE.md). Gerekli Bildirim: Telif Hakkı (c) 2026 Demhat Dayan

Kişisel, eğitim ve ticari olmayan kullanım ücretsizdir. **Ticari kullanım, yeniden satış veya kâr amaçlı dağıtım** yazılı izin olmadan yapılamaz.
