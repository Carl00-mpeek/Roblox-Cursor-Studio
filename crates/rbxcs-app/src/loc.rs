//! Yerelleştirme (C# `UI/Loc.cs`): `lang.json` → `{tr:{}, en:{}}`; arama sırası
//! geçerli dil → tr → anahtarın kendisi. HTML etiketleri düz metne çevrilir.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use rbxcs_core::config;
use serde_json::Value;

type Dict = HashMap<String, String>;

fn all() -> &'static HashMap<String, Dict> {
    static ALL: OnceLock<HashMap<String, Dict>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut result: HashMap<String, Dict> = HashMap::new();
        if let Some(root) = rbxcs_core::json::parse_object(config::LANG_JSON) {
            for (lang, v) in root {
                let mut d = Dict::new();
                if let Value::Object(o) = v {
                    for (k, s) in o {
                        d.insert(k, clean(s.as_str().unwrap_or("")));
                    }
                }
                result.insert(lang, d);
            }
        }
        result.entry("tr".into()).or_default();
        result.entry("en".into()).or_default();
        result
    })
}

fn lang_lock() -> &'static RwLock<String> {
    static LANG: OnceLock<RwLock<String>> = OnceLock::new();
    LANG.get_or_init(|| RwLock::new("en".into()))
}

/// `<br>` → satır sonu, diğer etiketler silinir; `&amp; &lt; &gt;` çözülür.
fn clean(s: &str) -> String {
    let mut s = s.to_string();
    if s.contains('<') {
        let mut out = String::with_capacity(s.len());
        let mut rest = s.as_str();
        while let Some(i) = rest.find('<') {
            out.push_str(&rest[..i]);
            match rest[i..].find('>') {
                Some(j) => {
                    let tag = rest[i + 1..i + j].trim().to_ascii_lowercase();
                    let tag = tag.trim_end_matches('/').trim();
                    if tag == "br" {
                        out.push('\n');
                    }
                    rest = &rest[i + j + 1..];
                }
                None => {
                    out.push_str(&rest[i..]);
                    rest = "";
                }
            }
        }
        out.push_str(rest);
        s = out;
    }
    if s.contains('&') {
        s = s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">");
    }
    s
}

pub fn lang() -> String {
    lang_lock().read().map(|l| l.clone()).unwrap_or_else(|_| "en".into())
}

pub fn set_language(lang: &str) {
    if all().contains_key(lang) {
        if let Ok(mut l) = lang_lock().write() {
            *l = lang.to_string();
        }
    }
}

pub fn t(key: &str) -> String {
    let lang = lang();
    let all = all();
    all.get(&lang)
        .and_then(|d| d.get(key))
        .or_else(|| all.get("tr").and_then(|d| d.get(key)))
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

/// `{name}` yer tutucularını doldurur.
pub fn tf(key: &str, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut s = t(key);
    for (name, value) in vars {
        s = s.replace(&format!("{{{name}}}"), &value.to_string());
    }
    s
}

pub fn cursor_name(kind: &str) -> String {
    match kind {
        "arrow" => t("normal"),
        "click" => t("click"),
        "text" => t("text"),
        "shiftlock" => t("shiftlock"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_html() {
        assert_eq!(clean("a<br>b<br/>c <b>d</b> &amp; &lt;x&gt;"), "a\nb\nc d & <x>");
    }

    /// Kaynaktaki `t("…")` / `tf("…")` anahtarları (dize sabiti olanlar).
    fn used_keys() -> Vec<(String, String)> {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut keys = Vec::new();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            for pat in ["t(\"", "tf(\""] {
                let mut rest = text.as_str();
                while let Some(i) = rest.find(pat) {
                    // Önceki karakter tanımlayıcı parçası olmamalı (set_key(", get_str(" ...).
                    let prev = rest[..i].chars().last();
                    let after = &rest[i + pat.len()..];
                    rest = after;
                    if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let Some(end) = after.find('"') else { continue };
                    let key = &after[..end];
                    if !key.is_empty() && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') && key != "__missing__" {
                        keys.push((key.to_string(), f.file_name().unwrap().to_string_lossy().into_owned()));
                    }
                }
            }
        }
        keys
    }

    /// Kodda kullanılan her metnin hem Türkçe hem İngilizce karşılığı olmalı; yoksa arayüzde
    /// anahtarın kendisi ("font_add" gibi) görünür.
    #[test]
    fn every_used_key_exists_in_both_languages() {
        let keys = used_keys();
        assert!(keys.len() > 100, "anahtar taraması çalışmıyor gibi: {}", keys.len());
        let mut missing = Vec::new();
        for (k, file) in &keys {
            for lang in ["tr", "en"] {
                if !all().get(lang).is_some_and(|d| d.contains_key(k)) {
                    missing.push(format!("{lang}: {k} ({file})"));
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "lang.json'da eksik metinler:\n{}", missing.join("\n"));
    }

    /// İki dilde aynı anahtarlar olmalı.
    #[test]
    fn languages_have_same_keys() {
        let (tr, en) = (&all()["tr"], &all()["en"]);
        let only_tr: Vec<_> = tr.keys().filter(|k| !en.contains_key(*k)).collect();
        let only_en: Vec<_> = en.keys().filter(|k| !tr.contains_key(*k)).collect();
        assert!(only_tr.is_empty() && only_en.is_empty(), "yalnız tr: {only_tr:?}, yalnız en: {only_en:?}");
    }

    #[test]
    fn lookup_and_fallback() {
        set_language("tr");
        assert_eq!(t("ready"), "Hazır");
        assert_eq!(t("__missing__"), "__missing__");
        assert!(tf("cursor_removed", &[("name", &"X")]).starts_with("X "));
    }
}
