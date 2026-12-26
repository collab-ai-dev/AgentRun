//! A request's query string as `(name, value)` pairs, repeated names kept: a list's `state` and
//! `label` filters repeat.

use agentrun_error::PublicCode;

use crate::error::{ApiError, Result};

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decodes one percent-encoded component; `+` is a space.
pub fn decode(text: &str) -> Result<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let (Some(hi), Some(lo)) = (
                    bytes.get(i + 1).copied().and_then(hex),
                    bytes.get(i + 2).copied().and_then(hex),
                ) else {
                    return Err(ApiError::refused(
                        PublicCode::InvalidRequest,
                        "the query holds a malformed escape",
                    ));
                };
                out.push((hi << 4) | lo);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out)
        .map_err(|_| ApiError::refused(PublicCode::InvalidRequest, "the query is not UTF-8"))
}

/// The pairs of a query string.
pub fn pairs(query: Option<&str>) -> Result<Vec<(String, String)>> {
    let Some(query) = query else {
        return Ok(Vec::new());
    };
    query
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            Ok((decode(name)?, decode(value)?))
        })
        .collect()
}

/// The one value of `name`, refusing it twice.
pub fn single<'a>(pairs: &'a [(String, String)], name: &str) -> Result<Option<&'a str>> {
    let mut found = pairs.iter().filter(|(n, _)| n == name);
    let first = found.next().map(|(_, v)| v.as_str());
    if found.next().is_some() {
        return Err(ApiError::refused(
            PublicCode::InvalidRequest,
            format!("the query names {name} twice"),
        ));
    }
    Ok(first)
}

/// The value of `name` as an unsigned integer.
pub fn number(pairs: &[(String, String)], name: &str) -> Result<Option<u64>> {
    single(pairs, name)?
        .map(|v| {
            v.parse::<u64>().map_err(|_| {
                ApiError::refused(
                    PublicCode::InvalidRequest,
                    format!("{name} is not an unsigned integer"),
                )
            })
        })
        .transpose()
}

/// The template version that `pairs` name, a number from 1 to 4,294,967,295.
pub fn version(pairs: &[(String, String)]) -> Result<Option<u64>> {
    let version = number(pairs, "version")?;
    if version.is_some_and(|version| version == 0 || version > u64::from(u32::MAX)) {
        return Err(ApiError::refused(
            PublicCode::InvalidRequest,
            "version is not a number from 1 to 4,294,967,295",
        ));
    }
    Ok(version)
}

/// The value of `name` as a boolean.
pub fn boolean(pairs: &[(String, String)], name: &str) -> Result<bool> {
    match single(pairs, name)? {
        None => Ok(false),
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        Some(_) => Err(ApiError::refused(
            PublicCode::InvalidRequest,
            format!("{name} is not true or false"),
        )),
    }
}

/// Refuses a name outside `known`.
pub fn only(pairs: &[(String, String)], known: &[&str]) -> Result<()> {
    match pairs.iter().find(|(n, _)| !known.contains(&n.as_str())) {
        Some((name, _)) => Err(ApiError::refused(
            PublicCode::InvalidRequest,
            format!("the query names an unknown parameter {name}"),
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "query.test.rs"]
mod tests;
