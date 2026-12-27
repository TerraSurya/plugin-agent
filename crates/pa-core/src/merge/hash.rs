use std::collections::BTreeMap;
use std::path::Path;

use crate::error::CoreResult;
use crate::sync::sha256_hex;

use super::{ConfigFormat, parse_patch_value};

/// Computes canonical SHA-256 hex digest of a JSON value, independent of whitespace or key order.
pub fn canonical_json_hash(value: &serde_json::Value) -> String {
    let mut buf = String::new();
    write_canonical_json(value, &mut buf);
    sha256_hex(buf.as_bytes())
}

fn write_canonical_json(value: &serde_json::Value, out: &mut String) {
    match value {
        serde_json::Value::Null => out.push_str("null"),
        serde_json::Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push_str(&i.to_string());
            } else if let Some(u) = n.as_u64() {
                out.push_str(&u.to_string());
            } else if let Some(f) = n.as_f64() {
                if !f.is_finite() || f == 0.0 {
                    out.push('0');
                } else if f.fract() == 0.0 && f >= i64::MIN as f64 && f < -(i64::MIN as f64) {
                    out.push_str(&(f as i64).to_string());
                } else {
                    out.push_str(&format!("{f}"));
                }
            } else if let Ok(s) = serde_json::to_string(n) {
                out.push_str(&s);
            }
        }
        serde_json::Value::String(s) => {
            if let Ok(escaped) = serde_json::to_string(s) {
                out.push_str(&escaped);
            }
        }
        serde_json::Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out);
            }
            out.push(']');
        }
        serde_json::Value::Object(map) => {
            let sorted: BTreeMap<&str, &serde_json::Value> =
                map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            out.push('{');
            for (idx, (k, v)) in sorted.into_iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                if let Ok(escaped_key) = serde_json::to_string(k) {
                    out.push_str(&escaped_key);
                }
                out.push(':');
                write_canonical_json(v, out);
            }
            out.push('}');
        }
    }
}

/// Computes canonical SHA-256 hex digest of a TOML value, independent of table syntax, comments,
/// whitespace, or key insertion order.
pub fn canonical_toml_hash(value: &toml::Value) -> String {
    let mut buf = String::new();
    write_canonical_toml(value, &mut buf);
    sha256_hex(buf.as_bytes())
}

fn write_canonical_toml(value: &toml::Value, out: &mut String) {
    use std::fmt::Write;

    match value {
        toml::Value::String(s) => {
            out.push_str("s:");
            if let Ok(escaped) = serde_json::to_string(s) {
                out.push_str(&escaped);
            }
        }
        toml::Value::Integer(i) => {
            let _ = write!(out, "i:{i}");
        }
        toml::Value::Float(f) => {
            let norm = if *f == 0.0 { 0.0 } else { *f };
            let _ = write!(out, "f:{norm}");
        }
        toml::Value::Boolean(b) => {
            out.push_str(if *b { "b:true" } else { "b:false" });
        }
        toml::Value::Datetime(dt) => {
            let _ = write!(out, "d:{dt}");
        }
        toml::Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_canonical_toml(item, out);
            }
            out.push(']');
        }
        toml::Value::Table(map) => {
            let sorted: BTreeMap<&str, &toml::Value> =
                map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            out.push('{');
            for (idx, (k, v)) in sorted.into_iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                if let Ok(escaped_key) = serde_json::to_string(k) {
                    out.push_str(&escaped_key);
                }
                out.push(':');
                write_canonical_toml(v, out);
            }
            out.push('}');
        }
    }
}

/// Parses a serialized config patch value according to `format` and returns its canonical hash.
pub fn canonical_value_hash(format: ConfigFormat, serialized_value: &str) -> CoreResult<String> {
    let parsed = parse_patch_value(format, Path::new("<memory>"), serialized_value)?;
    Ok(parsed.canonical_hash())
}
