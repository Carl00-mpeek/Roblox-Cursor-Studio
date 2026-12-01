//! C# `Effects/ClickSound.cs` karşılığı: tıklama sesi efekti.
//!
//! Varsayılan "tık" bellekte bir WAV'a sentezlenir ve `PlaySound` ile çalınır (sıfır ek bağımlılık,
//! çok düşük gecikme). Kullanıcının yüklediği WAV dosyaları ses seviyesine göre bellekte ölçeklenip
//! aynı yolla, diğer biçimler (mp3, m4a, wma, flac) WPF MediaPlayer yerine Windows'un MCI
//! (`mciSendString`) arabirimiyle çalınır. MCI çağrıları tek bir arka plan iş parçacığında yapılır.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use rbxcs_core::config::{self, paths};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows_sys::Win32::Media::Multimedia::mciSendStringW;

use crate::win32::wide;

pub const EXTENSIONS: [&str; 5] = [".wav", ".mp3", ".m4a", ".wma", ".flac"];
pub const MAX_BYTES: u64 = 3 * 1024 * 1024;

struct State {
    volume: f64,
    default_wav: Option<Arc<Vec<u8>>>,
    custom_wav: Option<Arc<Vec<u8>>>,
    custom_other: Option<PathBuf>,
    /// `SND_ASYNC|SND_MEMORY` çalarken tampon geçerli kalmalı: çalınan son tampon burada tutulur.
    playing: Option<Arc<Vec<u8>>>,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(State { volume: 0.6, default_wav: None, custom_wav: None, custom_other: None, playing: None })
    })
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    state().lock().unwrap_or_else(|e| e.into_inner())
}

pub fn volume() -> f64 {
    lock().volume
}

/// Ses seviyesini (0..1) ayarlar; değiştiyse varsayılan sesi yeniden sentezler ve özel sesi yeniden yükler.
pub fn set_volume(value: f64) {
    let v = if value.is_nan() { 0.0 } else { value.clamp(0.0, 1.0) };
    {
        let mut s = lock();
        if (v - s.volume).abs() < 0.0001 && s.default_wav.is_some() {
            return;
        }
        s.volume = v;
        s.default_wav = None;
    }
    reload_custom();
}

/// Kayıtlı özel ses dosyasının yolu (yalnızca SOUNDS klasörü içinden).
pub fn custom_path() -> Option<PathBuf> {
    let raw = config::get_str("clickSoundFile");
    let name = Path::new(&raw).file_name()?.to_str()?.to_string();
    if name.is_empty() {
        return None;
    }
    let full = paths().sounds.join(name);
    full.is_file().then_some(full)
}

/// Özel sesi yeniden yükler. Dosya okunamıyorsa false döner.
pub fn reload_custom() -> bool {
    let vol = {
        let mut s = lock();
        s.custom_wav = None;
        s.custom_other = None;
        s.volume
    };
    let Some(p) = custom_path() else { return false };
    let is_wav = p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    if is_wav {
        match std::fs::read(&p) {
            Ok(bytes) => {
                let scaled = scale_wav(&bytes, vol);
                let ok = scaled.is_some();
                lock().custom_wav = scaled.map(Arc::new);
                ok
            }
            Err(e) => {
                config::log_error(&format!("ClickSound: {}: {e}", p.display()));
                false
            }
        }
    } else {
        lock().custom_other = Some(p);
        true
    }
}

/// Sesi çalar (herhangi bir iş parçacığından çağrılabilir, beklemez).
pub fn play() {
    let mut s = lock();
    if let Some(p) = s.custom_other.clone() {
        let vol = s.volume;
        drop(s);
        mci_play(p, vol);
        return;
    }
    let wav = match (&s.custom_wav, &s.default_wav) {
        (Some(w), _) => w.clone(),
        (None, Some(d)) => d.clone(),
        (None, None) => {
            let d = Arc::new(synth_click(s.volume));
            s.default_wav = Some(d.clone());
            d
        }
    };
    unsafe {
        // Yeni ses eskisini zaten durdurur; tamponu ancak ondan sonra serbest bırakıyoruz.
        PlaySoundW(wav.as_ptr() as *const u16, std::ptr::null_mut(), SND_ASYNC | SND_MEMORY | SND_NODEFAULT);
    }
    s.playing = Some(wav);
}

// ---------------- MCI (WAV olmayan biçimler) ----------------

enum MciCmd {
    Play(PathBuf, f64),
}

fn mci_play(path: PathBuf, volume: f64) {
    static TX: OnceLock<Mutex<Sender<MciCmd>>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = channel::<MciCmd>();
        std::thread::Builder::new()
            .name("ClickSoundMci".into())
            .spawn(move || {
                let mut opened: Option<PathBuf> = None;
                while let Ok(MciCmd::Play(p, vol)) = rx.recv() {
                    if opened.as_ref() != Some(&p) {
                        if opened.take().is_some() {
                            mci("close rbxcs_click");
                        }
                        let cmd = format!("open \"{}\" type mpegvideo alias rbxcs_click", p.display());
                        if mci(&cmd) != 0 {
                            config::log_error(&format!("ClickSound: MCI açılamadı: {}", p.display()));
                            continue;
                        }
                        opened = Some(p);
                    }
                    mci(&format!("setaudio rbxcs_click volume to {}", (vol * 1000.0).round() as i32));
                    mci("play rbxcs_click from 0");
                }
            })
            .expect("ClickSoundMci iş parçacığı");
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(MciCmd::Play(path, volume));
}

fn mci(cmd: &str) -> u32 {
    let w = wide(cmd);
    unsafe { mciSendStringW(w.as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut()) }
}

// ---------------- WAV sentezi / ölçekleme ----------------

/// 1400→500 Hz kare dalga, 50 ms'de sönen; WebAudio sürümüyle aynı karakter.
pub fn synth_click(volume: f64) -> Vec<u8> {
    const RATE: i32 = 44100;
    let n = (RATE as f64 * 0.06) as usize;
    let mut samples = Vec::with_capacity(n);
    let mut phase = 0.0f64;
    let g0 = volume * 0.35;
    for i in 0..n {
        let t = i as f64 / RATE as f64;
        let f = if t < 0.04 { 1400.0 * (500.0f64 / 1400.0).powf(t / 0.04) } else { 500.0 };
        let gain = if t < 0.05 { g0 * (0.0001 / g0.max(0.0001)).powf(t / 0.05) } else { 0.0 };
        phase += f / RATE as f64;
        // C#'taki `%` gibi (phase hep pozitif olduğundan rem_euclid ile aynı)
        let sq = if phase % 1.0 < 0.5 { 1.0 } else { -1.0 };
        let v = (sq * gain * 32767.0).clamp(i16::MIN as f64, i16::MAX as f64);
        samples.push(v as i16); // C# (short) dönüşümü gibi sıfıra doğru keser
    }
    build_wav(&samples, RATE, 1)
}

pub fn build_wav(samples: &[i16], rate: i32, channels: i16) -> Vec<u8> {
    let data_len = (samples.len() * 2) as i32;
    let mut w = Vec::with_capacity(44 + data_len as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVE");
    w.extend_from_slice(b"fmt ");
    w.extend_from_slice(&16i32.to_le_bytes());
    w.extend_from_slice(&1i16.to_le_bytes());
    w.extend_from_slice(&channels.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * channels as i32 * 2).to_le_bytes());
    w.extend_from_slice(&(channels * 2).to_le_bytes());
    w.extend_from_slice(&16i16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

/// 16 bit PCM WAV'ı ses seviyesine göre ölçekler; RIFF/WAVE değilse `None`, başka PCM biçimiyse olduğu gibi döndürür.
pub fn scale_wav(wav: &[u8], volume: f64) -> Option<Vec<u8>> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let mut copy = wav.to_vec();
    let len = copy.len() as i64;
    let mut pos: i64 = 12;
    let (mut bits, mut format) = (0i16, 0i16);
    while pos + 8 <= len {
        let p = pos as usize;
        let id = [copy[p], copy[p + 1], copy[p + 2], copy[p + 3]];
        let mut size = i32::from_le_bytes([copy[p + 4], copy[p + 5], copy[p + 6], copy[p + 7]]) as i64;
        let start = pos + 8;
        if size < 0 || start + size > len {
            size = len - start;
        }
        let s = start as usize;
        if &id == b"fmt " && size >= 16 {
            format = i16::from_le_bytes([copy[s], copy[s + 1]]);
            bits = i16::from_le_bytes([copy[s + 14], copy[s + 15]]);
        } else if &id == b"data" && format == 1 && bits == 16 {
            let end = s + size as usize;
            let mut i = s;
            while i + 1 < end {
                let v = (i16::from_le_bytes([copy[i], copy[i + 1]]) as f64 * volume) as i32;
                copy[i] = v as u8;
                copy[i + 1] = (v >> 8) as u8;
                i += 2;
            }
        }
        pos = start + size + (size % 2);
    }
    Some(copy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synth_has_expected_shape() {
        let w = synth_click(0.6);
        let n = (44100.0 * 0.06) as usize;
        assert_eq!(w.len(), 44 + n * 2);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes([w[4], w[5], w[6], w[7]]) as usize, 36 + n * 2);
        // ilk örnek: kare dalga +1 × 0.6·0.35 × 32767 = 6881.07 → 6881 (kesilerek)
        assert_eq!(i16::from_le_bytes([w[44], w[45]]), 6881);
        // 50 ms'den sonra sessizlik
        let last = 44 + (n - 1) * 2;
        assert_eq!(i16::from_le_bytes([w[last], w[last + 1]]), 0);
        // sessiz seviyede tamamı sıfır
        assert!(synth_click(0.0)[44..].iter().all(|&b| b == 0));
    }

    #[test]
    fn scale_wav_halves_samples() {
        let src = build_wav(&[1000, -1000, 32767, -32768, 3], 8000, 1);
        let out = scale_wav(&src, 0.5).unwrap();
        let s: Vec<i16> = out[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(s, vec![500, -500, 16383, -16384, 1]);
        assert_eq!(&out[..44], &src[..44]);
        assert!(scale_wav(b"not a wav file at all, definitely not one!!!!", 0.5).is_none());
    }
}
