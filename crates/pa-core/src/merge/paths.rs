use std::path::Path;

use crate::error::{CoreError, CoreResult};
use crate::fs_guard::validate_relative_path;

use super::ConfigFormat;

/// Parses an RFC 6901 JSON Pointer (`/mcpServers/foo`, `/hooks/PreToolUse`, handling `~1`/`~0`).
///
/// Rejects empty pointers (`""`), non-slash-prefixed strings, and invalid `~` escape sequences.
/// `"/"` resolves to the single empty-string key `[""]`.
pub fn parse_json_pointer(pointer: &str) -> CoreResult<Vec<String>> {
    if !pointer.starts_with('/') {
        return Err(CoreError::InvalidKeyPath(pointer.to_string()));
    }
    let mut segments = Vec::new();
    for raw_seg in pointer[1..].split('/') {
        let mut unescaped = String::with_capacity(raw_seg.len());
        let mut chars = raw_seg.chars();
        while let Some(ch) = chars.next() {
            if ch == '~' {
                match chars.next() {
                    Some('0') => unescaped.push('~'),
                    Some('1') => unescaped.push('/'),
                    _ => return Err(CoreError::InvalidKeyPath(pointer.to_string())),
                }
            } else {
                unescaped.push(ch);
            }
        }
        segments.push(unescaped);
    }
    Ok(segments)
}

/// Parses a dotted TOML key path (`mcp_servers.foo` or `mcp_servers."foo.bar"`).
pub fn parse_toml_path(path: &str) -> CoreResult<Vec<String>> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidKeyPath(path.to_string()));
    }

    let mut segments = Vec::new();
    let mut chars = trimmed.chars().peekable();

    loop {
        let seg = match chars.peek().copied() {
            Some('"') => {
                chars.next();
                let mut out = String::new();
                let mut closed = false;
                while let Some(ch) = chars.next() {
                    match ch {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => match chars.next() {
                            Some('"') => out.push('"'),
                            Some('\\') => out.push('\\'),
                            Some('b') => out.push('\u{0008}'),
                            Some('f') => out.push('\u{000C}'),
                            Some('n') => out.push('\n'),
                            Some('r') => out.push('\r'),
                            Some('t') => out.push('\t'),
                            Some('u') => {
                                let ch = parse_toml_unicode_escape(&mut chars, 4, path)?;
                                out.push(ch);
                            }
                            Some('U') => {
                                let ch = parse_toml_unicode_escape(&mut chars, 8, path)?;
                                out.push(ch);
                            }
                            _ => return Err(CoreError::InvalidKeyPath(path.to_string())),
                        },
                        other => out.push(other),
                    }
                }
                if !closed {
                    return Err(CoreError::InvalidKeyPath(path.to_string()));
                }
                out
            }
            Some('\'') => {
                chars.next();
                let mut out = String::new();
                let mut closed = false;
                for ch in chars.by_ref() {
                    if ch == '\'' {
                        closed = true;
                        break;
                    }
                    out.push(ch);
                }
                if !closed {
                    return Err(CoreError::InvalidKeyPath(path.to_string()));
                }
                out
            }
            Some(_) => {
                let mut out = String::new();
                while let Some(&ch) = chars.peek() {
                    if ch == '.' {
                        break;
                    }
                    if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                        out.push(ch);
                        chars.next();
                    } else {
                        return Err(CoreError::InvalidKeyPath(path.to_string()));
                    }
                }
                if out.is_empty() {
                    return Err(CoreError::InvalidKeyPath(path.to_string()));
                }
                out
            }
            None => return Err(CoreError::InvalidKeyPath(path.to_string())),
        };

        segments.push(seg);

        match chars.next() {
            None => break,
            Some('.') => {
                if chars.peek().is_none() {
                    return Err(CoreError::InvalidKeyPath(path.to_string()));
                }
            }
            Some(_) => return Err(CoreError::InvalidKeyPath(path.to_string())),
        }
    }

    Ok(segments)
}

fn parse_toml_unicode_escape(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    digits: usize,
    raw_path: &str,
) -> CoreResult<char> {
    let mut val = 0u32;
    for _ in 0..digits {
        let Some(ch) = chars.next() else {
            return Err(CoreError::InvalidKeyPath(raw_path.to_string()));
        };
        let Some(d) = ch.to_digit(16) else {
            return Err(CoreError::InvalidKeyPath(raw_path.to_string()));
        };
        val = (val << 4) | d;
    }
    char::from_u32(val).ok_or_else(|| CoreError::InvalidKeyPath(raw_path.to_string()))
}

pub(super) fn parse_key_segments(format: ConfigFormat, key_path: &str) -> CoreResult<Vec<String>> {
    match format {
        ConfigFormat::Json => parse_json_pointer(key_path),
        ConfigFormat::Toml => parse_toml_path(key_path),
    }
}

pub(super) fn validate_relative_config_path(
    primary_folder: &Path,
    target_rel_path: &str,
) -> CoreResult<std::path::PathBuf> {
    validate_relative_path(primary_folder, target_rel_path).map_err(|err| CoreError::ConfigMerge {
        path: primary_folder.join(target_rel_path),
        message: err.to_string(),
    })
}

pub(super) fn get_json_at<'a>(
    root: &'a serde_json::Value,
    segments: &[String],
) -> Option<&'a serde_json::Value> {
    let mut cur = root;
    for seg in segments {
        match cur {
            serde_json::Value::Object(map) => {
                cur = map.get(seg)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

pub(super) fn set_json_at(
    root: &mut serde_json::Value,
    segments: &[String],
    value: serde_json::Value,
    file_path: &Path,
) -> CoreResult<()> {
    let mut cur = root;
    for seg in &segments[..segments.len() - 1] {
        let map = cur.as_object_mut().ok_or_else(|| CoreError::ConfigMerge {
            path: file_path.to_path_buf(),
            message: format!("intermediate JSON segment `{seg}` parent is not an object"),
        })?;
        cur = map
            .entry(seg.clone())
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
        if !cur.is_object() {
            return Err(CoreError::ConfigMerge {
                path: file_path.to_path_buf(),
                message: format!("existing JSON key `{seg}` is not an object"),
            });
        }
    }
    let leaf = &segments[segments.len() - 1];
    let map = cur.as_object_mut().ok_or_else(|| CoreError::ConfigMerge {
        path: file_path.to_path_buf(),
        message: format!("parent of JSON key `{leaf}` is not an object"),
    })?;
    map.insert(leaf.clone(), value);
    Ok(())
}

pub(super) fn remove_json_at(root: &mut serde_json::Value, segments: &[String]) -> bool {
    let Some(map) = root.as_object_mut() else {
        return false;
    };
    if segments.len() == 1 {
        return map.remove(&segments[0]).is_some();
    }
    let Some(child) = map.get_mut(&segments[0]) else {
        return false;
    };
    remove_json_at(child, &segments[1..])
}

pub(super) fn get_toml_at<'a>(
    root: &'a toml::Value,
    segments: &[String],
) -> Option<&'a toml::Value> {
    let mut cur = root;
    for seg in segments {
        match cur {
            toml::Value::Table(table) => {
                cur = table.get(seg)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

pub(super) fn set_toml_at(
    root: &mut toml::Value,
    segments: &[String],
    value: toml::Value,
    file_path: &Path,
) -> CoreResult<()> {
    let mut cur = root;
    for seg in &segments[..segments.len() - 1] {
        let table = cur.as_table_mut().ok_or_else(|| CoreError::ConfigMerge {
            path: file_path.to_path_buf(),
            message: format!("intermediate TOML segment `{seg}` parent is not a table"),
        })?;
        cur = table
            .entry(seg.clone())
            .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
        if !cur.is_table() {
            return Err(CoreError::ConfigMerge {
                path: file_path.to_path_buf(),
                message: format!("existing TOML key `{seg}` is not a table"),
            });
        }
    }
    let leaf = &segments[segments.len() - 1];
    let table = cur.as_table_mut().ok_or_else(|| CoreError::ConfigMerge {
        path: file_path.to_path_buf(),
        message: format!("parent of TOML key `{leaf}` is not a table"),
    })?;
    table.insert(leaf.clone(), value);
    Ok(())
}

pub(super) fn remove_toml_at(root: &mut toml::Value, segments: &[String]) -> bool {
    let Some(table) = root.as_table_mut() else {
        return false;
    };
    if segments.len() == 1 {
        return table.remove(&segments[0]).is_some();
    }
    let Some(child) = table.get_mut(&segments[0]) else {
        return false;
    };
    remove_toml_at(child, &segments[1..])
}
