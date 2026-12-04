//! The list rules: the query of `GET /v2/sandboxes`, the label filters the SDK encodes three times, and the
//! page token.

use agentrun_domain::{LABEL_FILTERS_MAX, PageLimit};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use snafu::ResultExt;

use crate::error::{InvalidFieldSnafu, Result, invalid};
use crate::wire::models::SandboxState;

/// The most sandboxes of one E2B page, and the page size of a list that names none.
pub const LIST_LIMIT_MAX: u32 = 100;

/// A parsed list query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRequest {
    /// The E2B states to list; empty lists both.
    pub states: Vec<SandboxState>,
    /// Label filters, sorted by key; every one must match.
    pub labels: Vec<(String, String)>,
    /// The page size.
    pub limit: PageLimit,
    /// The native cursor, decoded from `nextToken`.
    pub cursor: Option<String>,
}

/// Parses the raw query string of a list. A parameter other than `metadata`, `state`, `limit` and
/// `nextToken` is refused.
pub fn parse_list_query(raw: Option<&str>) -> Result<ListRequest> {
    let mut states = Vec::new();
    let mut labels: Vec<(String, String)> = Vec::new();
    let mut limit = None;
    let mut cursor = None;
    for (key, value) in query_pairs(raw.unwrap_or_default())? {
        match key.as_str() {
            "metadata" => {
                for (k, v) in metadata_pairs(&value)? {
                    match labels.iter().find(|(held, _)| *held == k) {
                        Some((_, held)) if *held != v => {
                            return invalid(format!("metadata: the key {k:?} is given two values"));
                        }
                        Some(_) => {}
                        None => labels.push((k, v)),
                    }
                }
            }
            "state" => {
                for piece in value.split(',') {
                    let state = match piece {
                        "running" => SandboxState::Running,
                        "paused" => SandboxState::Paused,
                        _ => return invalid(format!("state: {piece:?} is not running or paused")),
                    };
                    if !states.contains(&state) {
                        states.push(state);
                    }
                }
            }
            "limit" => {
                if limit.is_some() {
                    return invalid("limit: given twice");
                }
                limit = Some(parse_limit(&value)?);
            }
            "nextToken" => {
                if cursor.is_some() {
                    return invalid("nextToken: given twice");
                }
                cursor = Some(decode_next_token(&value)?);
            }
            _ => return invalid(format!("the query parameter {key:?} is not served")),
        }
    }
    if labels.len() > LABEL_FILTERS_MAX {
        return invalid("metadata: at most 16 labels filter");
    }
    labels.sort();
    Ok(ListRequest {
        states,
        labels,
        limit: PageLimit::new(limit.unwrap_or(LIST_LIMIT_MAX))
            .context(InvalidFieldSnafu { field: "limit" })?,
        cursor,
    })
}

fn parse_limit(text: &str) -> Result<u32> {
    let digits = !text.is_empty() && text.len() <= 3 && text.bytes().all(|c| c.is_ascii_digit());
    match text.parse::<u32>() {
        Ok(n) if digits && (1..=LIST_LIMIT_MAX).contains(&n) => Ok(n),
        _ => invalid(format!("limit: {text:?} is not an integer from 1 to 100")),
    }
}

/// Splits a raw query string into its parameters, each name and value form-decoded once.
pub fn query_pairs(raw: &str) -> Result<Vec<(String, String)>> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    raw.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            Ok((form_decode(key)?, form_decode(value)?))
        })
        .collect()
}

/// The labels of one `metadata` value: split on `&`, each pair on its first `=` (a pair with no `=` has an
/// empty value), then the key and the value each form-decoded twice. An empty key, or a key holding `=`, is
/// refused. An empty value filters nothing.
pub fn metadata_pairs(value: &str) -> Result<Vec<(String, String)>> {
    if value.is_empty() {
        return Ok(Vec::new());
    }
    value
        .split('&')
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = form_decode(&form_decode(key)?)?;
            let value = form_decode(&form_decode(value)?)?;
            if key.is_empty() {
                return invalid("metadata: a label filter has an empty key");
            }
            if key.contains('=') {
                return invalid(format!("metadata: the key {key:?} holds `=`"));
            }
            Ok((key, value))
        })
        .collect()
}

/// Form-decodes text: `+` is a space and `%XX` a byte (hexadecimal in either case); the result must be
/// UTF-8.
pub fn form_decode(text: &str) -> Result<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                let byte = bytes
                    .get(i + 1..i + 3)
                    .and_then(|pair| Some((hex_value(pair[0])? << 4) | hex_value(pair[1])?));
                let Some(byte) = byte else {
                    return invalid("the query holds a `%` not followed by two hexadecimal digits");
                };
                out.push(byte);
                i += 3;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).or_else(|_| invalid("the query does not decode to UTF-8"))
}

fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// The `X-Next-Token` of a native cursor: the cursor in base64url without padding.
pub fn encode_next_token(cursor: &str) -> String {
    URL_SAFE_NO_PAD.encode(cursor.as_bytes())
}

/// The native cursor of a `nextToken`.
pub fn decode_next_token(token: &str) -> Result<String> {
    let bytes = URL_SAFE_NO_PAD
        .decode(token.as_bytes())
        .or_else(|_| invalid("nextToken: not a token this deployment issued"))?;
    match String::from_utf8(bytes) {
        Ok(cursor) if !cursor.is_empty() => Ok(cursor),
        _ => invalid("nextToken: not a token this deployment issued"),
    }
}

/// Checks the query of a metrics read: `start` and `end` must parse as integers and are otherwise ignored;
/// any other parameter is refused.
pub fn check_metrics_query(raw: Option<&str>) -> Result<()> {
    for (key, value) in query_pairs(raw.unwrap_or_default())? {
        match key.as_str() {
            "start" | "end" => {
                if value.parse::<i64>().is_err() {
                    return invalid(format!("{key}: {value:?} is not an integer"));
                }
            }
            _ => return invalid(format!("the query parameter {key:?} is not served")),
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "list.test.rs"]
mod tests;
