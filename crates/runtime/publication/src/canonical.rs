//! The canonical bytes of a VMM checkpoint manifest.
//!
//! That one blob embeds absolute host paths, which differ by node and change when the closure is
//! copied under `published/`. Its canonical bytes: parse it as JSON; rewrite every string path
//! under the closure to `$ARTIFACT/<rest>`; remove every key named `node_local`, at any depth;
//! serialize compactly. A published manifest therefore never holds `node_local`.

use std::path::Path;

use serde_json::Value;

use crate::error::{Result, changed};

/// The key a VMM manifest names node-only state under.
pub const NODE_LOCAL: &str = "node_local";
/// The prefix a canonical path takes.
pub const ARTIFACT_PREFIX: &str = "$ARTIFACT";

/// The canonical bytes of the checkpoint manifest `bytes`, whose closure stood at any of
/// `roots` (the checkpoint directory and the laid-out copy).
pub fn canonical_manifest(bytes: &[u8], roots: &[&Path]) -> Result<Vec<u8>> {
    let mut value: Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(error) => {
            return changed(format!("the checkpoint manifest is not JSON: {error}"));
        }
    };
    let roots: Vec<String> = roots
        .iter()
        .map(|root| root.to_string_lossy().trim_end_matches('/').to_owned())
        .filter(|root| !root.is_empty())
        .collect();
    rewrite(&mut value, &roots);
    match serde_json::to_vec(&value) {
        Ok(out) => Ok(out),
        Err(error) => changed(format!(
            "the checkpoint manifest cannot be encoded: {error}"
        )),
    }
}

fn rewrite(value: &mut Value, roots: &[String]) {
    match value {
        Value::String(text) => {
            if let Some(rest) = roots.iter().find_map(|root| under(text, root)) {
                *text = if rest.is_empty() {
                    ARTIFACT_PREFIX.to_owned()
                } else {
                    format!("{ARTIFACT_PREFIX}/{rest}")
                };
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite(item, roots);
            }
        }
        Value::Object(map) => {
            map.remove(NODE_LOCAL);
            for (_, item) in map.iter_mut() {
                rewrite(item, roots);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// The part of `path` under `root`, if `path` is `root` or lies under it.
fn under<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(root)?;
    if rest.is_empty() {
        return Some(rest);
    }
    rest.strip_prefix('/').map(|r| r.trim_start_matches('/'))
}

#[cfg(test)]
#[path = "canonical.test.rs"]
mod tests;
