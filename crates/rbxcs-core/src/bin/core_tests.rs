//! Çekirdek uyumluluk testleri (eski C# `CoreTests` projesinin Rust karşılığı). Electron sürümünün
//! JS kodunun (`tests/compat/make-fixtures.js`) ürettiği girdiler ve beklenen sonuçlarla karşılaştırır; ardından
//! JS tarafının doğrulayacağı (`tests/compat/verify-output.js`) dosyaları üretir. Dosya adları ve paket adı
//! mevcut doğrulama betiği değişmeden çalışsın diye C# sürümüyle aynı tutulmuştur.
//!
//! Kullanım: cargo run -p rbxcs-core --bin core-tests -- <fixture-klasörü>

use flate2::write::DeflateEncoder;
use flate2::Compression;
use rbxcs_core::json::{self, JObj, JObjExt};
use rbxcs_core::pngzip::{self, crc32};
use rbxcs_core::{config, detector, pack_format};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;

struct T {
    fail: usize,
}

impl T {
    fn check(&mut self, cond: bool, msg: impl AsRef<str>) {
        println!("{} {}", if cond { "PASS" } else { "FAIL" }, msg.as_ref());
        if !cond {
            self.fail += 1;
        }
    }
}

fn read(dir: &Path, f: &str) -> Vec<u8> {
    fs::read(dir.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"))
}

/// Windows "Sıkıştırılmış klasör" gibi deflate (yöntem 8) kullanan bir zip üretir.
fn deflate_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
        enc.write_all(data).unwrap();
        let comp = enc.finish().unwrap();
        let crc = crc32(data);
        let offset = out.len() as u32;
        let n = name.as_bytes();
        let hdr = |v: &mut Vec<u8>, sig: u32, central: bool| {
            v.extend_from_slice(&sig.to_le_bytes());
            if central {
                v.extend_from_slice(&20u16.to_le_bytes());
            }
            for x in [20u16, 0, 8, 0, 0] {
                v.extend_from_slice(&x.to_le_bytes());
            }
            for x in [crc, comp.len() as u32, data.len() as u32] {
                v.extend_from_slice(&x.to_le_bytes());
            }
            v.extend_from_slice(&(n.len() as u16).to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
            if central {
                for x in [0u16, 0, 0] {
                    v.extend_from_slice(&x.to_le_bytes());
                }
                v.extend_from_slice(&0u32.to_le_bytes());
                v.extend_from_slice(&offset.to_le_bytes());
            }
            v.extend_from_slice(n);
        };
        hdr(&mut out, 0x0403_4b50, false);
        out.extend_from_slice(&comp);
        hdr(&mut central, 0x0201_4b50, true);
    }
    let start = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    for x in [0u16, 0, entries.len() as u16, entries.len() as u16] {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn main() {
    let dir_arg = std::env::args().nth(1).unwrap_or_else(|| "fixtures".into());
    let dir = Path::new(&dir_arg);
    let mut t = T { fail: 0 };
    let expected = json::parse_object(&String::from_utf8(read(dir, "expected.json")).unwrap()).expect("expected.json");

    // ---- JSON: JSON.stringify(x, null, 2) ile birebir aynı çıktı ----
    let input = json::parse(&String::from_utf8(read(dir, "json_input.json")).unwrap()).unwrap();
    let json_exp = expected.obj("json").unwrap();
    t.check(json::stringify(&input, true) == json_exp.str_or("pretty", "?"), "json::stringify, JSON.stringify(x,null,2) ile aynı");
    let lang = json::parse(config::LANG_JSON).unwrap();
    t.check(json::stringify(&lang, true) == json_exp.str_or("lang", "?"), "lang.json gidiş-dönüş JS ile aynı");
    let again = json::parse(&json::stringify(&input, true)).unwrap();
    t.check(json::stringify(&again, true) == json_exp.str_or("pretty", "?"), "JSON gidiş-dönüş kararlı");

    // ---- .ani yapısal doğrulama: JS isValidAniBuffer ile aynı karar ----
    for (k, v) in expected.obj("ani").unwrap() {
        let rs = pack_format::is_valid_ani(&read(dir, &format!("ani_{k}.ani")));
        t.check(Some(rs) == v.as_bool(), format!("is_valid_ani({k}) = {rs} (JS: {v})"));
    }

    // ---- sıkı PNG doğrulama ----
    for (k, v) in expected.obj("png").unwrap() {
        let rs = pngzip::is_strict_png(&read(dir, &format!("png_{k}.png")));
        t.check(Some(rs) == v.as_bool(), format!("is_strict_png({k}) = {rs} (JS: {v})"));
    }

    // ---- pack-meta.json temizleme: JS sanitizePackMeta ile aynı sonuç ----
    let ani_valid = read(dir, "ani_valid.ani");
    let anim_files: HashMap<String, Vec<u8>> =
        [("anim/arrow.ani".to_string(), ani_valid.clone()), ("anim/click.ani".to_string(), ani_valid.clone())].into();
    for (i, item) in expected.get("meta").and_then(Value::as_array).unwrap().iter().enumerate() {
        let item = item.as_object().unwrap();
        let out = pack_format::sanitize_meta(item.obj("raw"), &anim_files);
        let a = json::stringify(&out.map(Value::Object).unwrap_or(Value::Null), true);
        let b = json::stringify(item.get("out").unwrap_or(&Value::Null), true);
        let detail = if a == b { String::new() } else { format!("\n  Rust: {a}\n  JS:   {b}") };
        t.check(a == b, format!("sanitize_meta #{i} JS ile aynı{detail}"));
    }

    // ---- JS'in ürettiği paketi okuma ----
    let js_pack = pack_format::deserialize(&read(dir, "pack_js.rbxcursor")).unwrap();
    t.check(js_pack.manifest_name.as_deref() == Some("JS Paketi ğüş"), format!("JS paketinin adı okunur: {:?}", js_pack.manifest_name));
    t.check(js_pack.file_map.len() == 4, "JS paketindeki 4 PNG kabul edilir");
    let scale = js_pack.meta.as_ref().and_then(|m| m.obj("anim")).and_then(|a| a.obj("arrow")).map(|a| a.num_or("scale", 0.0));
    t.check(js_pack.anim_files.len() == 1 && scale == Some(1.5), "JS paketinin animasyon verisi okunur");

    // ---- kötü niyetli paket: JS ile aynı girdiler reddedilir ----
    let evil = pack_format::deserialize(&read(dir, "pack_evil.rbxcursor")).unwrap();
    let evil_exp = expected.obj("evil").unwrap();
    let kinds_exp = json::string_list(evil_exp.get("kinds"));
    let kinds_rs: Vec<String> = evil.file_map.keys().cloned().collect(); // BTreeMap → sıralı
    t.check(kinds_rs == kinds_exp, format!("Kötü paket: kabul edilen PNG'ler JS ile aynı ({} / {})", kinds_rs.join(","), kinds_exp.join(",")));
    t.check(evil.anim_files.len() == json::string_list(evil_exp.get("anim")).len(), "Kötü paket: .ani yol kaçışları reddedilir");

    // ---- ZIP: deflate'li (Windows "Sıkıştır" ile oluşturulmuş gibi) arşiv okunur ----
    let png_arrow = read(dir, "png_arrow.png");
    let dz = deflate_zip(&[("ArrowFarCursor.png", &png_arrow), ("ArrowCursor.png", &png_arrow)]);
    let entries = pngzip::parse_zip(&dz);
    t.check(
        matches!(&entries, Ok(e) if e.len() == 2 && pngzip::is_strict_png(&e[0].data)),
        "Deflate sıkıştırmalı ZIP okunur",
    );

    // ---- JS tarafının doğrulayacağı çıktılar ----
    let cursor_files: Vec<(String, Vec<u8>)> = ["ArrowFarCursor.png", "ArrowCursor.png", "IBeamCursor.png", "MouseLockedCursor.png"]
        .iter()
        .map(|f| (f.to_string(), js_pack.file_map[detector::kind_of_file(f).unwrap()].clone()))
        .collect();
    let meta = json!({
        "animated": true,
        "anim": { "arrow": { "ani": "anim/arrow.ani", "scale": 2, "speed": 1, "fps": 0, "centerAuto": true, "hotspotX": -1, "hotspotY": -1 } },
        "global": { "followMs": 8 }
    });
    let zip = pack_format::serialize(
        "C# Paketi çöİ",
        &cursor_files,
        Some(json::stringify(&meta, true).as_bytes()),
        &[("anim/arrow.ani".into(), ani_valid.clone())],
    )
    .unwrap();
    fs::write(dir.join("pack_cs.rbxcursor"), &zip).unwrap();
    let back = pack_format::deserialize(&zip).unwrap();
    t.check(back.file_map.len() == 4 && back.anim_files.len() == 1 && back.meta.is_some(), "Rust paketi kendi okuyucusuyla gidiş-dönüş");

    for m in [0, 3, 5] {
        let s = if m == 0 { 32 } else { 64 };
        let png = pngzip::make_transparent_png(s, s, m);
        t.check(pngzip::is_strict_png(&png), format!("make_transparent_png(marker {m}) sıkı PNG doğrulamasından geçer"));
        fs::write(dir.join(format!("transparent_{m}.png")), &png).unwrap();
    }

    t.check(pack_format::safe_anim_entry_name(Some("anim/ok_1.ani")).as_deref() == Some("anim/ok_1.ani"), "safe_anim_entry_name geçerli adı kabul eder");
    t.check(
        pack_format::safe_anim_entry_name(Some("anim/nul.ani")).is_none() && pack_format::safe_anim_entry_name(Some("anim/a/b.ani")).is_none(),
        "safe_anim_entry_name ayrılmış/alt klasör adlarını reddeder",
    );

    // ---- config varsayılanları C# ile aynı biçimde yazılır ----
    let d: JObj = config::defaults();
    let text = json::stringify_obj(&d);
    t.check(
        text.contains("\"schedulerIntervalMin\": 30,") && text.contains("\"clickSoundVolume\": 0.6,") && text.contains("\"schedulerPacks\": [],"),
        "config varsayılanları JS/C# sayı biçimiyle yazılır",
    );

    if t.fail == 0 {
        println!("\nTÜM TESTLER GEÇTİ");
    } else {
        println!("\n{} TEST BAŞARISIZ", t.fail);
        std::process::exit(1);
    }
}
