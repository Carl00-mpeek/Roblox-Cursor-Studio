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

    #[test]
    fn lookup_and_fallback() {
        set_language("tr");
        assert_eq!(t("ready"), "Hazır");
        assert_eq!(t("__missing__"), "__missing__");
        assert!(tf("cursor_removed", &[("name", &"X")]).starts_with("X "));
    }
}
