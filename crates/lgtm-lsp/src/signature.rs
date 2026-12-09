//! Signature help: the signatures the call at the cursor could be, and the parameter it's on.

use serde_json::Value;

use crate::parse::marked;
use crate::pos::Encoding;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signature {
    pub label: String,
    pub docs: Option<String>,
    /// The chars of `label` that name the parameter the cursor is on.
    pub param: Option<(usize, usize)>,
}

/// A signature help answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signatures {
    pub list: Vec<Signature>,
    /// The one the server thinks fits, when it says.
    pub active: Option<usize>,
}

/// The signatures in an answer. `None` when there are none, as some servers send an empty
/// list for that.
pub fn parse(v: &Value, enc: Encoding) -> Option<Signatures> {
    let list = v.get("signatures")?.as_array()?;
    let param = v.get("activeParameter").and_then(Value::as_u64);
    let list: Vec<Signature> = list.iter().filter_map(|s| one(s, param, enc)).collect();
    if list.is_empty() {
        return None;
    }
    let active = v
        .get("activeSignature")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).min(list.len() - 1));
    Some(Signatures { list, active })
}

fn one(v: &Value, param: Option<u64>, enc: Encoding) -> Option<Signature> {
    let label = v.get("label")?.as_str()?.to_string();
    let n = v
        .get("activeParameter")
        .and_then(Value::as_u64)
        .or(param)
        .unwrap_or(0) as usize;
    let param = v
        .get("parameters")
        .and_then(Value::as_array)
        .and_then(|l| l.get(n))
        .and_then(|p| param_chars(&label, &p["label"], enc));
    let docs = v
        .get("documentation")
        .map(marked)
        .filter(|d| !d.trim().is_empty());
    Some(Signature { label, docs, param })
}

/// Where a parameter's label is in the signature's, in chars: it's either its text, or its
/// start and end in the server's units.
fn param_chars(label: &str, v: &Value, enc: Encoding) -> Option<(usize, usize)> {
    match v {
        Value::String(s) if !s.is_empty() => {
            let start = label[..label.find(s.as_str())?].chars().count();
            Some((start, start + s.chars().count()))
        }
        Value::Array(pair) => {
            let unit = |i: usize| pair.get(i)?.as_u64().map(|n| n as usize);
            let (from, to) = (unit(0)?, unit(1)?);
            Some((to_chars(label, from, enc), to_chars(label, to, enc)))
        }
        _ => None,
    }
}

/// How many of `s`'s chars come before `units` of the encoding.
fn to_chars(s: &str, units: usize, enc: Encoding) -> usize {
    let mut used = 0;
    for (n, c) in s.chars().enumerate() {
        if used >= units {
            return n;
        }
        used += match enc {
            Encoding::Utf8 => c.len_utf8(),
            Encoding::Utf16 => c.len_utf16(),
            Encoding::Utf32 => 1,
        };
    }
    s.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_active_parameter_is_found_by_text_or_by_offsets() {
        let v = json!({
            "activeSignature": 7, "activeParameter": 1,
            "signatures": [
                {"label": "fn f(a: u8, b: u8)",
                 "parameters": [{"label": "a: u8"}, {"label": "b: u8"}],
                 "documentation": {"kind": "markdown", "value": "Adds."}},
                {"label": "fn g(é: u8, x: u8)", "activeParameter": 0,
                 "parameters": [{"label": [5, 10]}, {"label": [12, 17]}]},
            ],
        });
        let s = parse(&v, Encoding::Utf16).unwrap();
        assert_eq!(s.active, Some(1));
        assert_eq!(s.list[0].param, Some((12, 17)));
        assert_eq!(s.list[0].docs.as_deref(), Some("Adds."));
        assert_eq!(s.list[1].param, Some((5, 10)));
        let s = parse(&v, Encoding::Utf8).unwrap();
        assert_eq!(s.list[1].param, Some((5, 9)));
    }

    #[test]
    fn no_signatures_is_none() {
        assert_eq!(parse(&json!({"signatures": []}), Encoding::Utf16), None);
        assert_eq!(parse(&Value::Null, Encoding::Utf16), None);
    }
}
