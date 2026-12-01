//! JSON okuma/yazma. Electron sürümünün `config.json`, `history.json`, `pack-meta.json`
//! dosyalarıyla birebir uyumlu olması için JS'in `JSON.parse` / `JSON.stringify(x, null, 2)`
//! davranışını taklit eder: anahtar sırası korunur (`serde_json` + `preserve_order`),
//! sayılar JS'in `Number.prototype.toString` biçimiyle yazılır (`30`, `0.6`, `1e-7`).

use serde_json::{Map, Value};

pub type JObj = Map<String, Value>;

/// Metni ayrıştırır (baştaki UTF-8 BOM yoksayılır).
pub fn parse(text: &str) -> crate::Result<Value> {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    Ok(serde_json::from_str(t)?)
}

/// Kök nesne değilse `None`.
pub fn parse_object(text: &str) -> Option<JObj> {
    match parse(text) {
        Ok(Value::Object(o)) => Some(o),
        _ => None,
    }
}

/// `JSON.stringify(v, null, 2)` (indent = false ise `JSON.stringify(v)`).
pub fn stringify(v: &Value, indent: bool) -> String {
    let mut s = String::new();
    write(&mut s, v, indent, 0);
    s
}

pub fn stringify_obj(o: &JObj) -> String {
    let mut s = String::new();
    write_obj(&mut s, o, true, 0);
    s
}

fn new_line(s: &mut String, indent: bool, level: usize) {
    if indent {
        s.push('\n');
        for _ in 0..level * 2 {
            s.push(' ');
        }
    }
}

fn write(s: &mut String, v: &Value, indent: bool, level: usize) {
    match v {
        Value::Null => s.push_str("null"),
        Value::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
        Value::String(t) => write_string(s, t),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                s.push_str(&format_number(i as f64));
            } else if let Some(u) = n.as_u64() {
                s.push_str(&format_number(u as f64));
            } else {
                s.push_str(&format_number(n.as_f64().unwrap_or(f64::NAN)));
            }
        }
        Value::Object(o) => write_obj(s, o, indent, level),
        Value::Array(a) => {
            if a.is_empty() {
                s.push_str("[]");
                return;
            }
            s.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                new_line(s, indent, level + 1);
                write(s, x, indent, level + 1);
            }
            new_line(s, indent, level);
            s.push(']');
        }
    }
}

fn write_obj(s: &mut String, o: &JObj, indent: bool, level: usize) {
    if o.is_empty() {
        s.push_str("{}");
        return;
    }
    s.push('{');
    for (i, (k, v)) in o.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        new_line(s, indent, level + 1);
        write_string(s, k);
        s.push_str(if indent { ": " } else { ":" });
        write(s, v, indent, level + 1);
    }
    new_line(s, indent, level);
    s.push('}');
}

/// JS `String(n)` ile aynı; sonlu değilse `null` (JSON.stringify davranışı).
pub fn format_number(d: f64) -> String {
    if !d.is_finite() {
        return "null".into();
    }
    if d == 0.0 {
        return "0".into(); // -0 da "0" yazılır
    }
    let mut buf = ryu_js::Buffer::new();
    buf.format_finite(d).to_string()
}

fn write_string(s: &mut String, t: &str) {
    s.push('"');
    for c in t.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\u{08}' => s.push_str("\\b"),
            '\u{0c}' => s.push_str("\\f"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            c if (c as u32) < 0x20 => s.push_str(&format!("\\u{:04x}", c as u32)),
            c => s.push(c),
        }
    }
    s.push('"');
}

/// Sayıyı JSON değerine çevirir; tam sayılar ondalıksız saklanır.
pub fn num(d: f64) -> Value {
    if d.is_finite() && d.fract() == 0.0 && d.abs() < 9.007_199_254_740_992e15 {
        Value::from(d as i64)
    } else {
        serde_json::Number::from_f64(d).map(Value::Number).unwrap_or(Value::Null)
    }
}

// ---------- JS semantiği yardımcıları ----------

pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|d| d != 0.0 && !d.is_nan()).unwrap_or(false),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `typeof v === 'number' ? v : (string ise Number(v))` — sonlu değilse `def`.
pub fn to_number(v: Option<&Value>, def: f64) -> f64 {
    let n = match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        _ => return def,
    };
    if n.is_finite() {
        n
    } else {
        def
    }
}

pub fn string_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    }
}

/// `JObj` üzerinde C# `JObj.Str/Num/Obj/...` kısayolları.
pub trait JObjExt {
    fn str_or<'a>(&'a self, key: &str, def: &'a str) -> &'a str;
    fn num_or(&self, key: &str, def: f64) -> f64;
    fn truthy(&self, key: &str) -> bool;
    fn obj(&self, key: &str) -> Option<&JObj>;
    /// `{ ...this, ...other }` (sığ birleştirme; mevcut anahtarın sırası korunur).
    fn merge(&mut self, other: &JObj);
    /// Anahtarı siler, diğerlerinin sırasını korur.
    fn remove_ordered(&mut self, key: &str) -> Option<Value>;
}

impl JObjExt for JObj {
    fn str_or<'a>(&'a self, key: &str, def: &'a str) -> &'a str {
        self.get(key).and_then(Value::as_str).unwrap_or(def)
    }
    fn num_or(&self, key: &str, def: f64) -> f64 {
        to_number(self.get(key), def)
    }
    fn truthy(&self, key: &str) -> bool {
        truthy(self.get(key))
    }
    fn obj(&self, key: &str) -> Option<&JObj> {
        self.get(key).and_then(Value::as_object)
    }
    fn merge(&mut self, other: &JObj) {
        for (k, v) in other {
            self.insert(k.clone(), v.clone());
        }
    }
    fn remove_ordered(&mut self, key: &str) -> Option<Value> {
        self.shift_remove(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_style_output() {
        let v = parse(r#"{"b":1.0,"a":[],"c":{},"d":0.6,"e":1e-7,"f":"x\u0001\"y","g":[1,2.5]}"#).unwrap();
        assert_eq!(
            stringify(&v, true),
            "{\n  \"b\": 1,\n  \"a\": [],\n  \"c\": {},\n  \"d\": 0.6,\n  \"e\": 1e-7,\n  \"f\": \"x\\u0001\\\"y\",\n  \"g\": [\n    1,\n    2.5\n  ]\n}"
        );
    }

    #[test]
    fn merge_keeps_order() {
        let mut a = parse_object(r#"{"x":1,"y":2}"#).unwrap();
        a.merge(&parse_object(r#"{"y":3,"z":4}"#).unwrap());
        assert_eq!(stringify_obj(&a).replace([' ', '\n'], ""), r#"{"x":1,"y":3,"z":4}"#);
        a.remove_ordered("x");
        assert_eq!(a.keys().collect::<Vec<_>>(), ["y", "z"]);
    }
}
