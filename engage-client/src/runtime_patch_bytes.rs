use sha2::{Digest, Sha256};
use std::borrow::Cow;

// Copy ranges always address the normalized, unmodified input. They can point
// before or after the edit, including into ranges removed by another edit.
#[derive(serde::Deserialize)]
#[serde(untagged)]
pub enum Part {
    Copy([usize; 2]),
    Insert(String),
}

pub type Recipe = (String, String, Vec<(usize, usize, Vec<Part>)>);

// Localized message banks share Unity TextAsset names with XML tables and Lua scripts.
pub fn is_message_bank(bytes: &[u8]) -> bool {
    bytes.starts_with(b"MsgStdBn")
}

// Chapter scripts share their TextAsset name with the native Dispos workbook.
pub fn unrelated_asset(key: &str, bytes: &[u8]) -> bool {
    if is_message_bank(bytes) { return true; }
    if !key.ends_with(".txt") { return false; }
    let body = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes).trim_ascii_start();
    body.starts_with(b"<?xml ") || body.starts_with(b"<Book ")
}

fn normalized(bytes: &[u8]) -> Result<Cow<'_, str>, String> {
    let text = std::str::from_utf8(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
        .map_err(|_| "invalid UTF-8".to_owned())?;
    Ok(if text.contains("\r\n") {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    })
}

pub fn verify_output(bytes: &[u8], recipe: &Recipe) -> Result<(), String> {
    let found = format!("{:x}", Sha256::digest(normalized(bytes)?.as_bytes()));
    if found == recipe.1 { Ok(()) } else { Err(format!("expected {}, found {found}", recipe.1)) }
}

pub fn apply(bytes: &[u8], recipe: &Recipe) -> Result<Option<Vec<u8>>, String> {
    let source = normalized(bytes)?;
    let hash = format!("{:x}", Sha256::digest(source.as_bytes()));
    if hash == recipe.1 {
        return Ok(None);
    }
    if hash != recipe.0 {
        return Err(format!("expected Engage 2.0.0 source {}, found {hash}", recipe.0));
    }
    let mut result = Vec::with_capacity(source.len());
    let mut cursor = 0;
    for (start, end, replacement) in &recipe.2 {
        if *start < cursor || end < start || *end > source.len() {
            return Err("invalid edit range".into());
        }
        result.extend_from_slice(&source.as_bytes()[cursor..*start]);
        for part in replacement {
            match part {
                Part::Copy([offset, length]) => {
                    let end = offset.checked_add(*length).ok_or("copy range overflow")?;
                    let bytes = source.as_bytes().get(*offset..end).ok_or("invalid copy range")?;
                    result.extend_from_slice(bytes);
                }
                Part::Insert(text) => result.extend_from_slice(text.as_bytes()),
            }
        }
        cursor = *end;
    }
    result.extend_from_slice(&source.as_bytes()[cursor..]);
    if format!("{:x}", Sha256::digest(&result)) != recipe.1 {
        return Err("patched output failed verification".into());
    }
    Ok(Some(result))
}
