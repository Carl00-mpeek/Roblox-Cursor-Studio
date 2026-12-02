//! Güncelleme imzalama aracı.
//!
//! Uygulamanın güncelleyicisi, exe'nin SHA-256 özetini yalnızca bu araçla imzalanmış
//! `SHA256SUMS.txt` dosyasından alır (bkz. `rbxcs-native/src/updates.rs`, `UPDATE_PUBLIC_KEY`).
//! Böylece GitHub hesabı ya da Release ele geçirilse bile, özel anahtar olmadan sahte bir exe
//! kullanıcılara güncelleme olarak yüklenemez.
//!
//! ```text
//! cargo run -p rbxcs-sign -- keygen
//!     Yeni anahtar çifti üretir. Özel anahtarı (seed) GitHub'da
//!     RBXCS_UPDATE_SIGNING_KEY adlı repository secret'ına koyun; açık anahtarı
//!     updates.rs içindeki UPDATE_PUBLIC_KEY sabitine yazın.
//!
//! cargo run -p rbxcs-sign -- sign <dosya>
//!     RBXCS_UPDATE_SIGNING_KEY ortam değişkenindeki anahtarla <dosya>.sig üretir (CI kullanır).
//!
//! cargo run -p rbxcs-sign -- verify <dosya> <açık anahtar hex>
//!     <dosya>.sig imzasını doğrular.
//! ```

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use std::process::ExitCode;

const KEY_ENV: &str = "RBXCS_UPDATE_SIGNING_KEY";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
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

fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("keygen") => {
            let mut seed = [0u8; 32];
            getrandom::fill(&mut seed).map_err(|e| format!("Rastgele sayı üretilemedi: {e}"))?;
            let key = SigningKey::from_bytes(&seed);
            println!("Özel anahtar ({KEY_ENV} secret'ı, KİMSEYLE PAYLAŞMAYIN):\n{}\n", hex(&seed));
            println!("Açık anahtar (updates.rs -> UPDATE_PUBLIC_KEY):\n{}", hex(key.verifying_key().as_bytes()));
            Ok(())
        }
        Some("sign") => {
            let file = args.get(1).ok_or("Kullanım: sign <dosya>")?;
            let seed = std::env::var(KEY_ENV).map_err(|_| format!("{KEY_ENV} ortam değişkeni tanımlı değil."))?;
            let seed = unhex::<32>(&seed).ok_or(format!("{KEY_ENV} 64 haneli onaltılık bir değer olmalı."))?;
            let key = SigningKey::from_bytes(&seed);
            let data = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            let sig = key.sign(&data);
            let out = format!("{file}.sig");
            std::fs::write(&out, hex(&sig.to_bytes())).map_err(|e| format!("{out}: {e}"))?;
            println!("İmza yazıldı: {out}");
            println!("Açık anahtar: {}", hex(key.verifying_key().as_bytes()));
            Ok(())
        }
        Some("verify") => {
            let (Some(file), Some(pk)) = (args.get(1), args.get(2)) else {
                return Err("Kullanım: verify <dosya> <açık anahtar hex>".into());
            };
            let pk = unhex::<32>(pk).ok_or("Açık anahtar 64 haneli onaltılık olmalı.")?;
            let pk = VerifyingKey::from_bytes(&pk).map_err(|e| e.to_string())?;
            let data = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            let sig_text = std::fs::read_to_string(format!("{file}.sig")).map_err(|e| format!("{file}.sig: {e}"))?;
            let sig = unhex::<64>(&sig_text).ok_or("İmza dosyası geçersiz.")?;
            pk.verify_strict(&data, &Signature::from_bytes(&sig)).map_err(|_| "İMZA GEÇERSİZ".to_string())?;
            println!("İmza geçerli.");
            Ok(())
        }
        _ => Err("Kullanım: rbxcs-sign keygen | sign <dosya> | verify <dosya> <açık anahtar hex>".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
