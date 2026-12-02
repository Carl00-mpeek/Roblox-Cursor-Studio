//! C# `Services/Updates.cs` karşılığı: güncelleme kontrolü (GitHub Releases API) ve doğrulanmış
//! indirme. İndirilen dosya yalnızca resmi GitHub Release asset adresinden gelir; boyutu ve
//! SHA-256 özeti doğrulanmadan asla çalıştırılmaz.
//!
//! Özetin kaynağı:
//! - `UPDATE_PUBLIC_KEY` tanımlıysa (önerilen): Release'teki `SHA256SUMS.txt`, CI'ın özel
//!   anahtarla ürettiği `SHA256SUMS.txt.sig` Ed25519 imzasıyla doğrulanır ve özet yalnızca
//!   bu imzalı dosyadan alınır. GitHub hesabı/Release ele geçirilse bile özel anahtar olmadan
//!   sahte exe kabul edilmez. İmza yoksa ya da geçersizse güncelleme yapılmaz.
//! - Tanımlı değilse: GitHub'ın `digest` alanı ya da CI'ın sürüm notlarına yazdığı satır
//!   (yalnızca aktarım bütünlüğü; yayıncının kimliğini kanıtlamaz).
//!
//! Doğrulanan dosya, çalıştırılana kadar yazmaya/silmeye kapalı bir tanıtıcıyla açık tutulur ve
//! bu tanıtıcı üzerinden yeniden özetlenir; böylece doğrulama ile çalıştırma arasında
//! `%TEMP%`'teki dosya değiştirilemez.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rbxcs_core::json::{parse_object, JObj, JObjExt};
use rbxcs_core::{Error, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::http::{self, Url};
use crate::system::exe_path;
use crate::win32::{wide, wide_path};

pub const REPO: &str = "Carl00-mpeek/Roblox-Cursor-Studio";
const API_URL: &str = "https://api.github.com/repos/Carl00-mpeek/Roblox-Cursor-Studio/releases/latest";
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);
const ALLOWED_HOSTS: [&str; 3] = ["github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com"];
const USER_AGENT: &str = "RBX-Cursor-Studio-Updater";

/// Güncelleme imzası için Ed25519 açık anahtarı (64 haneli onaltılık). Üretmek için:
/// `cargo run -p rbxcs-sign -- keygen` — özel anahtarı GitHub'da `RBXCS_UPDATE_SIGNING_KEY`
/// secret'ına, açık anahtarı buraya yazın. Boşsa imza denetimi yapılmaz (eski davranış).
/// Bir kez tanımlandıktan sonra imzasız Release'ler güncelleme olarak YÜKLENMEZ.
pub const UPDATE_PUBLIC_KEY: &str = "";
const SUMS_NAME: &str = "sha256sums.txt";
const SUMS_SIG_NAME: &str = "sha256sums.txt.sig";
const MAX_SUMS_BYTES: usize = 64 * 1024;
const FILE_SHARE_READ: u32 = 0x1;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub sha256: Option<String>,
    pub size: i64,
}

#[derive(Debug, Clone, Default)]
pub struct ReleaseInfo {
    pub available: bool,
    pub version: Option<String>,
    pub url: Option<String>,
    pub notes: String,
    pub setup_asset: Option<ReleaseAsset>,
    pub portable_asset: Option<ReleaseAsset>,
    /// İmzalı özet dosyası ve imzası (varsa).
    pub sums_asset: Option<ReleaseAsset>,
    pub sums_sig_asset: Option<ReleaseAsset>,
}

/// Uygulama sürümü ("6.1.0"); C#'taki derleme sürümünün Major.Minor.Build kısmı.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn strip_v(s: &str) -> &str {
    match s.as_bytes().first() {
        Some(b'v') | Some(b'V') => &s[1..],
        _ => s,
    }
}

fn parse_version(v: &str) -> Vec<i32> {
    let clean = strip_v(v.trim());
    let core = clean.split(['-', '_', '+']).next().unwrap_or("");
    core.split('.').map(|n| n.trim().parse::<i32>().unwrap_or(0)).collect()
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    let (a, b) = (parse_version(remote), parse_version(local));
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// `^(?:rbx cursor studio )?(?:p1|p2…).*\.exe$` (büyük/küçük harf duyarsız).
/// C#'tan farkı: GitHub yüklerken boşlukları noktaya çevirdiği için ("RBX.Cursor.Studio.Portable.6.0.0.exe")
/// `.`, `-`, `_` de ayraç sayılır; C# deseni bu adları hiç eşleştiremiyordu.
fn matches_asset(name: &str, prefixes: &[&str]) -> bool {
    let lower = name.to_lowercase();
    let Some(base) = lower.strip_suffix(".exe") else { return false };
    let n = base.replace(['.', '-', '_'], " ");
    let check = |s: &str| prefixes.iter().any(|p| s.starts_with(p));
    check(&n) || n.strip_prefix("rbx cursor studio ").is_some_and(check)
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Sürüm notlarındaki SHA-256 satırı (CI yazar): dosya türünü (setup/portable) içeren ve
/// 64 haneli onaltılık bir özet taşıyan ilk satır. GitHub'ın `digest` alanı yoksa yedek olarak kullanılır.
fn sha_from_notes(body: &str, prefixes: &[&str]) -> Option<String> {
    body.lines().find_map(|line| {
        let low = line.to_lowercase();
        if !prefixes.iter().any(|p| low.contains(p)) {
            return None;
        }
        low.split(|c: char| !c.is_ascii_hexdigit()).find(|t| is_sha256_hex(t)).map(str::to_string)
    })
}

fn pick_asset(assets: Option<&Vec<Value>>, body: &str, prefixes: &[&str]) -> Option<ReleaseAsset> {
    let found = assets?.iter().filter_map(Value::as_object).find(|a| matches_asset(a.str_or("name", ""), prefixes))?;
    let url = found.get("browser_download_url")?.as_str()?.to_string();
    let digest = found.str_or("digest", "");
    let sha = if digest.len() >= 7 && digest[..7].eq_ignore_ascii_case("sha256:") { digest[7..].to_lowercase() } else { String::new() };
    let sha = if is_sha256_hex(&sha) { Some(sha) } else { sha_from_notes(body, prefixes) };
    Some(ReleaseAsset {
        name: found.str_or("name", "").to_string(),
        url,
        size: found.num_or("size", 0.0) as i64,
        sha256: sha,
    })
}

fn asset_named(assets: Option<&Vec<Value>>, name: &str) -> Option<ReleaseAsset> {
    let found = assets?.iter().filter_map(Value::as_object).find(|a| a.str_or("name", "").eq_ignore_ascii_case(name))?;
    Some(ReleaseAsset {
        name: found.str_or("name", "").to_string(),
        url: found.get("browser_download_url")?.as_str()?.to_string(),
        size: found.num_or("size", 0.0) as i64,
        sha256: None,
    })
}

fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let s = s.trim();
    if s.len() != N * 2 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// `sums` içeriğinin `sig_hex` (128 haneli onaltılık Ed25519 imzası) ile `public_key_hex`
/// anahtarına göre imzalandığını doğrular.
pub fn verify_signed_sums(sums: &[u8], sig_hex: &str, public_key_hex: &str) -> Result<()> {
    use ed25519_dalek::{Signature, VerifyingKey};
    let pk = unhex::<32>(public_key_hex)
        .and_then(|b| VerifyingKey::from_bytes(&b).ok())
        .ok_or_else(|| Error::new("Güncelleme açık anahtarı geçersiz."))?;
    let sig = unhex::<64>(sig_hex).ok_or_else(|| Error::new("Güncelleme imzası geçersiz biçimde."))?;
    pk.verify_strict(sums, &Signature::from_bytes(&sig))
        .map_err(|_| Error::new("Güncelleme imzası doğrulanamadı. Güvenlik nedeniyle dosya çalıştırılmadı."))
}

/// sha256sum biçimindeki (`<özet>  <dosya adı>`) imzalı listeden, türü (`prefixes`) ve sürümü
/// (`version`) tutan exe'nin özetini bulur. Sürüm şartı, eski bir sürümün imzalı listesinin
/// yeni bir Release'te yeniden kullanılmasını (sürüm düşürme) engeller.
pub fn sha_from_sums(text: &str, prefixes: &[&str], version: &str) -> Option<String> {
    let core = strip_v(version.trim()).split(['-', '_', '+']).next().unwrap_or("").to_string();
    if core.is_empty() {
        return None;
    }
    text.lines().find_map(|line| {
        let (hash, name) = line.trim().split_once(char::is_whitespace)?;
        let name = name.trim().trim_start_matches('*');
        (is_sha256_hex(hash) && matches_asset(name, prefixes) && name.contains(core.as_str())).then(|| hash.to_lowercase())
    })
}

/// GitHub API yanıtını çözümler (ağdan bağımsız, test edilebilir).
pub fn parse_release(release: &JObj, local_version: &str) -> ReleaseInfo {
    let tag = release.str_or("tag_name", "");
    if tag.is_empty() || release.truthy("draft") {
        return ReleaseInfo::default();
    }
    let remote = strip_v(tag).to_string();
    let body = release.str_or("body", "");
    let units: Vec<u16> = body.encode_utf16().take(2000).collect();
    let assets = release.get("assets").and_then(Value::as_array);
    ReleaseInfo {
        available: is_newer(&remote, local_version),
        url: Some(release.str_or("html_url", "").to_string()),
        setup_asset: pick_asset(assets, body, &["setup", "kurulum"]),
        portable_asset: pick_asset(assets, body, &["portable"]),
        sums_asset: asset_named(assets, SUMS_NAME),
        sums_sig_asset: asset_named(assets, SUMS_SIG_NAME),
        notes: String::from_utf16_lossy(&units),
        version: Some(remote),
    }
}

pub fn fetch_latest() -> Result<ReleaseInfo> {
    let mut res = http::get(&http::Request {
        url: API_URL,
        headers: &[("User-Agent", USER_AGENT), ("Accept", "application/vnd.github+json")],
        follow_redirects: true,
        timeout_ms: 10_000,
    })?;
    if res.status != 200 {
        return Err(Error::new(format!("GitHub API HTTP {}", res.status)));
    }
    let text = res.read_to_string(8 << 20)?;
    Ok(match parse_object(&text) {
        Some(release) => parse_release(&release, current_version()),
        None => ReleaseInfo::default(),
    })
}

/// Portable derleme mi? (kurulum klasörlerinden birinde değilse ya da adında "portable" geçiyorsa)
pub fn is_portable_build() -> bool {
    let env = |k: &str| std::env::var(k).unwrap_or_default().to_lowercase();
    let programs = Path::new(&env("LOCALAPPDATA")).join("Programs").display().to_string().to_lowercase();
    is_portable_path(&exe_path().display().to_string(), &programs, &env("ProgramFiles"), &env("ProgramFiles(x86)"))
}

fn is_portable_path(exe: &str, programs: &str, pf: &str, pf86: &str) -> bool {
    let exe = exe.to_lowercase();
    if exe.contains("portable") {
        return true;
    }
    let installed = exe.starts_with(programs)
        || (!pf.is_empty() && exe.starts_with(pf))
        || (!pf86.is_empty() && exe.starts_with(pf86));
    !installed
}

pub fn is_expected_asset_url(raw: &str) -> bool {
    Url::parse(raw).is_some_and(|u| {
        u.scheme == "https"
            && u.host == "github.com"
            && u.path.to_lowercase().starts_with(&format!("/{}/releases/download/", REPO.to_lowercase()))
    })
}

pub fn is_allowed_url(raw: &str) -> bool {
    Url::parse(raw).is_some_and(|u| u.scheme == "https" && ALLOWED_HOSTS.contains(&u.host.as_str()))
}

fn sanitize_version(v: &str) -> String {
    v.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect()
}

/// En son sürümü yeniden sorgular, doğrulayarak indirir ve kurucuyu başlatır. `progress` 0..100 alır.
pub fn download_and_install(mut progress: impl FnMut(i32)) -> Result<PathBuf> {
    let latest = fetch_latest()?;
    if !latest.available {
        return Err(Error::new("İndirilecek daha yeni bir sürüm bulunamadı."));
    }
    let portable = is_portable_build();
    let asset = if portable { latest.portable_asset.clone() } else { latest.setup_asset.clone() };
    let Some(asset) = asset else {
        return Err(Error::new(
            if portable {
                "Bu sürüm için Portable güncelleme dosyası bulunamadı."
            } else {
                "Bu sürüm için Setup güncelleme dosyası bulunamadı."
            }
            ,
        ));
    };
    if !is_expected_asset_url(&asset.url) {
        return Err(Error::new("GitHub Release asset adresi doğrulanamadı."));
    }
    if !asset.name.to_lowercase().ends_with(".exe") {
        return Err(Error::new("Güncelleme asset'i EXE değil."));
    }
    let prefixes: &[&str] = if portable { &["portable"] } else { &["setup", "kurulum"] };
    let expected_sha = if UPDATE_PUBLIC_KEY.is_empty() {
        asset.sha256.clone().ok_or_else(|| {
            Error::new("GitHub Release dosyası için SHA-256 özeti bulunamadı. Güvenlik nedeniyle dosya çalıştırılmadı.")
        })?
    } else {
        signed_sha(&latest, prefixes)?
    };
    if asset.sha256.as_deref().is_some_and(|d| d != expected_sha) {
        return Err(Error::new("GitHub'ın bildirdiği özet imzalı özetle uyuşmuyor. Dosya çalıştırılmadı."));
    }

    let version = sanitize_version(latest.version.as_deref().unwrap_or("update"));
    let file_name = if portable {
        format!("RBX Cursor Studio Portable {version}.exe")
    } else {
        format!("RBX Cursor Studio Setup {version}.exe")
    };
    let temp_dir = std::env::temp_dir();
    let dest = temp_dir.join(file_name);
    cleanup_old(&temp_dir, &dest);
    let _ = std::fs::remove_file(&dest);

    progress(0);
    // Doğrudan son adla yazılır; `create_new` önceden yerleştirilmiş bir dosyayı/bağlantıyı
    // yeniden kullanmayı engeller (silinemediyse indirme hata verir).
    if let Err(e) = download_verified(&asset, &expected_sha, &dest, &mut progress) {
        let _ = std::fs::remove_file(&dest);
        return Err(e);
    }
    // Yazmaya ve silmeye/yeniden adlandırmaya kapalı aç, bu tanıtıcıdan tekrar özetle ve kurucu
    // başlayana kadar açık tut: doğrulama ile çalıştırma arasında içerik değiştirilemez.
    let locked = match lock_and_reverify(&dest, &expected_sha) {
        Ok(f) => f,
        Err(e) => {
            let _ = std::fs::remove_file(&dest);
            return Err(e);
        }
    };
    progress(100);
    let (verb, file) = (wide("open"), wide_path(&dest));
    let rc = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL)
    };
    drop(locked);
    if (rc as isize) <= 32 {
        return Err(Error::new(format!("Kurucu başlatılamadı ({}).", rc as isize)));
    }
    Ok(dest)
}

/// İmzalı `SHA256SUMS.txt`'yi indirir, imzasını doğrular ve bu sürümün exe özetini döndürür.
fn signed_sha(latest: &ReleaseInfo, prefixes: &[&str]) -> Result<String> {
    let (Some(sums), Some(sig)) = (&latest.sums_asset, &latest.sums_sig_asset) else {
        return Err(Error::new(
            "Bu sürüm imzalı değil (SHA256SUMS.txt.sig bulunamadı). Güvenlik nedeniyle güncelleme yapılmadı.",
        ));
    };
    for a in [sums, sig] {
        if !is_expected_asset_url(&a.url) {
            return Err(Error::new("GitHub Release asset adresi doğrulanamadı."));
        }
    }
    let sums_bytes = download_small(&sums.url, MAX_SUMS_BYTES)?;
    let sig_bytes = download_small(&sig.url, 1024)?;
    verify_signed_sums(&sums_bytes, &String::from_utf8_lossy(&sig_bytes), UPDATE_PUBLIC_KEY)?;
    let version = latest.version.as_deref().unwrap_or("");
    sha_from_sums(&String::from_utf8_lossy(&sums_bytes), prefixes, version)
        .ok_or_else(|| Error::new("İmzalı özet listesinde bu sürümün dosyası bulunamadı. Güncelleme yapılmadı."))
}

/// İzin verilen hostlar dışına çıkmadan yönlendirmeleri izleyerek bir Release asset'ini açar.
fn open_asset(start_url: &str, timeout_ms: i32) -> Result<http::Response> {
    let mut url = start_url.to_string();
    let mut redirects = 0;
    loop {
        if !is_allowed_url(&url) {
            return Err(Error::new("Güvenilmeyen güncelleme yönlendirmesi engellendi."));
        }
        let res = http::get(&http::Request { url: &url, headers: &[("User-Agent", USER_AGENT)], follow_redirects: false, timeout_ms })?;
        if (300..400).contains(&res.status) {
            if let Some(loc) = res.location.clone() {
                if redirects >= 5 {
                    return Err(Error::new("Çok fazla yönlendirme."));
                }
                redirects += 1;
                let base = Url::parse(&url).ok_or_else(|| Error::new("Geçersiz adres."))?;
                url = base.join(&loc);
                continue;
            }
        }
        if res.status != 200 {
            return Err(Error::new(format!("İndirme hatası: HTTP {}", res.status)));
        }
        return Ok(res);
    }
}

fn download_small(url: &str, limit: usize) -> Result<Vec<u8>> {
    let mut res = open_asset(url, 30_000)?;
    let mut out = Vec::new();
    let mut buf = vec![0u8; 16384];
    loop {
        let n = res.read(&mut buf)?;
        if n == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() > limit {
            return Err(Error::new("Yanıt çok büyük."));
        }
    }
}

fn lock_and_reverify(path: &Path, expected_sha: &str) -> Result<File> {
    let mut f = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|e| Error::new(format!("{}: {e}", path.display())))?;
    let mut sha = Sha256::new();
    let mut buf = vec![0u8; 81920];
    loop {
        let n = f.read(&mut buf).map_err(|e| Error::new(e.to_string()))?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    let actual: String = sha.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual != expected_sha {
        return Err(Error::new("Güncelleme SHA-256 doğrulaması başarısız. Dosya çalıştırılmadı."));
    }
    Ok(f)
}

fn download_verified(asset: &ReleaseAsset, expected_sha: &str, tmp: &Path, progress: &mut impl FnMut(i32)) -> Result<()> {
    let mut res = open_asset(&asset.url, 60_000)?;
    let total = if asset.size > 0 { asset.size as u64 } else { res.content_length.unwrap_or(0) };
    // Yazarken başkası okuyamaz/yazamaz; `create_new` var olan dosyayı yeniden kullanmaz.
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(tmp)
        .map_err(|e| Error::new(format!("{}: {e}", tmp.display())))?;
    let mut sha = Sha256::new();
    let mut buf = vec![0u8; 81920];
    let mut received: u64 = 0;
    let mut last_pct = -1;
    loop {
        let n = res.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| Error::new(format!("{}: {e}", tmp.display())))?;
        sha.update(&buf[..n]);
        received += n as u64;
        if asset.size > 0 && received > asset.size as u64 {
            return Err(Error::new("Güncelleme dosyası beklenenden büyük."));
        }
        if let Some(pct) = (received * 100).checked_div(total) {
            let pct = pct.min(100) as i32;
            if pct != last_pct {
                last_pct = pct;
                progress(pct);
            }
        }
    }
    out.flush().map_err(|e| Error::new(e.to_string()))?;
    drop(out);
    let actual: String = sha.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if asset.size > 0 && received != asset.size as u64 {
        return Err(Error::new(format!(
            "Güncelleme boyutu doğrulanamadı. Beklenen: {}, alınan: {received}.",
            asset.size
        )));
    }
    if actual != expected_sha {
        return Err(Error::new("Güncelleme SHA-256 doğrulaması başarısız. Dosya çalıştırılmadı."));
    }
    Ok(())
}

/// `^rbx cursor studio (setup|kurulum|portable) .+\.exe(?:\.download)?$`
fn is_old_download(name: &str) -> bool {
    let n = name.to_lowercase();
    let Some(rest) = n.strip_prefix("rbx cursor studio ") else { return false };
    let Some(rest) = ["setup ", "kurulum ", "portable "].iter().find_map(|p| rest.strip_prefix(p)) else { return false };
    let rest = rest.strip_suffix(".download").unwrap_or(rest);
    rest.strip_suffix(".exe").is_some_and(|v| !v.is_empty())
}

fn cleanup_old(temp_dir: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(temp_dir) else { return };
    let keep_l = keep.display().to_string().to_lowercase();
    for e in entries.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        if !is_old_download(name) || p.display().to_string().to_lowercase() == keep_l {
            continue;
        }
        let _ = std::fs::remove_file(&p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare_like_csharp() {
        assert!(is_newer("v6.0.1", "6.0.0"));
        assert!(is_newer("6.1", "6.0.9"));
        assert!(!is_newer("6.0.0", "6.0.0"));
        assert!(!is_newer("6.0.0-beta", "6.0.0"));
        assert!(!is_newer("5.9.9", "6.0.0"));
        assert!(is_newer("V7", "6.9.9"));
        assert!(!is_newer("garbage", "0.0.1"));
    }

    #[test]
    fn release_parsing_and_asset_selection() {
        let sha = "a".repeat(64);
        let json = format!(
            r#"{{"tag_name":"v6.1.0","html_url":"https://github.com/x","body":"notes","assets":[
                {{"name":"RBX Cursor Studio Setup 6.1.0.exe","browser_download_url":"https://github.com/{REPO}/releases/download/v6.1.0/s.exe","size":10,"digest":"sha256:{}"}},
                {{"name":"Portable.exe","browser_download_url":"https://github.com/{REPO}/releases/download/v6.1.0/p.exe","size":5,"digest":"md5:x"}},
                {{"name":"setup.zip","browser_download_url":"https://x/y"}}]}}"#,
            sha.to_uppercase()
        );
        let r = parse_release(&parse_object(&json).unwrap(), "6.0.0");
        assert!(r.available);
        assert_eq!(r.version.as_deref(), Some("6.1.0"));
        let s = r.setup_asset.unwrap();
        assert_eq!(s.size, 10);
        assert_eq!(s.sha256.as_deref(), Some(sha.as_str()));
        assert!(is_expected_asset_url(&s.url));
        let p = r.portable_asset.unwrap();
        assert_eq!(p.sha256, None);
        // digest yoksa notlardaki SHA-256 satırı kullanılır
        let b = "b".repeat(64);
        let json2 = format!(
            r#"{{"tag_name":"v6.1.0","body":"| File | SHA-256 |\n| `RBX Cursor Studio Setup 6.1.0.exe` | `{s}` |\n| `RBX Cursor Studio Portable 6.1.0.exe` | `{b}` |","assets":[
                {{"name":"RBX.Cursor.Studio.Setup.6.1.0.exe","browser_download_url":"https://github.com/{REPO}/releases/download/v6.1.0/s.exe"}},
                {{"name":"RBX.Cursor.Studio.Portable.6.1.0.exe","browser_download_url":"https://github.com/{REPO}/releases/download/v6.1.0/p.exe"}}]}}"#,
            s = sha.to_uppercase()
        );
        let r2 = parse_release(&parse_object(&json2).unwrap(), "6.0.0");
        assert_eq!(r2.setup_asset.unwrap().sha256.as_deref(), Some(sha.as_str()));
        assert_eq!(r2.portable_asset.unwrap().sha256.as_deref(), Some(b.as_str()));
        assert_eq!(sha_from_notes("Portable: abc", &["portable"]), None);
        let draft = parse_release(&parse_object(r#"{"tag_name":"v9","draft":true}"#).unwrap(), "6.0.0");
        assert!(!draft.available && draft.version.is_none());
        // GitHub'ın noktalı adları
        assert!(matches_asset("RBX.Cursor.Studio.Portable.6.0.0.exe", &["portable"]));
        assert!(matches_asset("RBX.Cursor.Studio.Setup.6.0.0.exe", &["setup", "kurulum"]));
        assert!(!matches_asset("RBX.Cursor.Studio.Portable.6.0.0.zip", &["portable"]));
        assert!(!matches_asset("Other.Portable.exe", &["portable"]));
    }

    #[test]
    fn signed_sums_verification() {
        use ed25519_dalek::{Signer, SigningKey};
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let pk = hex(key.verifying_key().as_bytes());
        let (s, p) = ("a".repeat(64), "b".repeat(64));
        let sums = format!("{s}  RBX Cursor Studio Portable 6.2.0.exe\n{p}  RBX Cursor Studio Setup 6.2.0.exe\n");
        let sig = hex(&key.sign(sums.as_bytes()).to_bytes());
        assert!(verify_signed_sums(sums.as_bytes(), &sig, &pk).is_ok());
        assert!(verify_signed_sums(format!("{sums}x").as_bytes(), &sig, &pk).is_err());
        let other = hex(SigningKey::from_bytes(&[8u8; 32]).verifying_key().as_bytes());
        assert!(verify_signed_sums(sums.as_bytes(), &sig, &other).is_err());
        assert!(verify_signed_sums(sums.as_bytes(), "zz", &pk).is_err());

        assert_eq!(sha_from_sums(&sums, &["setup", "kurulum"], "v6.2.0").as_deref(), Some(p.as_str()));
        assert_eq!(sha_from_sums(&sums, &["portable"], "6.2.0_hotfix").as_deref(), Some(s.as_str()));
        // Eski sürümün imzalı listesi yeni sürüm için kabul edilmez (sürüm düşürme).
        assert_eq!(sha_from_sums(&sums, &["setup"], "v6.3.0"), None);
        assert_eq!(sha_from_sums("xyz  RBX Cursor Studio Setup 6.2.0.exe", &["setup"], "6.2.0"), None);
    }

    #[test]
    fn url_and_path_guards() {
        assert!(!is_expected_asset_url("https://github.com/other/repo/releases/download/v1/a.exe"));
        assert!(!is_expected_asset_url("http://github.com/Carl00-mpeek/Roblox-Cursor-Studio/releases/download/v1/a.exe"));
        assert!(is_allowed_url("https://objects.githubusercontent.com/abc"));
        assert!(!is_allowed_url("https://evil.example/abc"));
        assert!(is_old_download("RBX Cursor Studio Setup 6.0.1.exe"));
        assert!(is_old_download("rbx cursor studio portable 6.0.1.exe.download"));
        assert!(!is_old_download("RBX Cursor Studio Setup .exe"));
        assert!(!is_old_download("other.exe"));
        assert_eq!(sanitize_version("6.1.0 beta/2"), "6.1.0_beta_2");
        assert!(is_portable_path(r"C:\Tools\RBX.exe", r"c:\users\u\appdata\local\programs", r"c:\program files", ""));
        assert!(!is_portable_path(r"C:\Program Files\RBX\RBX.exe", "x", r"c:\program files", ""));
        assert!(is_portable_path(r"C:\Program Files\RBX Portable.exe", "x", r"c:\program files", ""));
    }
}
