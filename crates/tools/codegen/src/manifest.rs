//! `GeneratedManifest`: the SHA-256 of every file a generated crate's code was made from and of
//! every file made, one line per file, `<sha256>  <label>`, sorted by label.

use std::collections::BTreeMap;
use std::path::{Component, Path};

use sha2::{Digest, Sha256};
use snafu::{OptionExt, ensure};

use crate::error::{ManifestLineSnafu, ManifestOrderSnafu, Result};

/// The manifest's file name, in the crate's directory of generated files.
pub const MANIFEST_FILE: &str = "generated-files.sha256";

/// The digests of a generated crate's inputs and outputs, by label. A label is the file's path
/// relative to the crate's directory of generated files, with `/` separators.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GeneratedManifest {
    entries: BTreeMap<String, [u8; 32]>,
}

impl GeneratedManifest {
    /// An empty manifest.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the digest of `bytes` under `label`, replacing an earlier one.
    pub fn insert(&mut self, label: String, bytes: &[u8]) {
        self.entries.insert(label, Sha256::digest(bytes).into());
    }

    /// The labels, in order.
    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// The digest recorded under `label`.
    pub fn digest(&self, label: &str) -> Option<&[u8; 32]> {
        self.entries.get(label)
    }

    /// The manifest's text: one `<sha256>  <label>` line per file, sorted by label.
    pub fn render(&self) -> String {
        let mut text = String::new();
        for (label, digest) in &self.entries {
            text.push_str(&hex::encode(digest));
            text.push_str("  ");
            text.push_str(label);
            text.push('\n');
        }
        text
    }

    /// Reads a manifest's text, refusing a malformed line and labels out of order.
    pub fn parse(text: &str) -> Result<Self> {
        let mut entries = BTreeMap::new();
        let mut previous: Option<&str> = None;
        for (index, line) in text.lines().enumerate() {
            let number = index + 1;
            let (digest, label) = line
                .split_once("  ")
                .context(ManifestLineSnafu { line: number })?;
            let mut bytes = [0u8; 32];
            ensure!(
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                    && hex::decode_to_slice(digest, &mut bytes).is_ok()
                    && !label.is_empty(),
                ManifestLineSnafu { line: number }
            );
            if let Some(previous) = previous {
                ensure!(
                    previous < label,
                    ManifestOrderSnafu {
                        label: label.to_string()
                    }
                );
            }
            previous = Some(label);
            entries.insert(label.to_string(), bytes);
        }
        Ok(Self { entries })
    }
}

/// The label of `target` seen from `base`, both relative to the repository root: the relative
/// path with `/` separators, climbing with `..` where `target` is outside `base`.
pub fn label(base: &Path, target: &Path) -> String {
    let base: Vec<_> = normal_components(base);
    let target: Vec<_> = normal_components(target);
    let shared = base.iter().zip(&target).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<&str> = vec![".."; base.len() - shared];
    parts.extend(target[shared..].iter().copied());
    parts.join("/")
}

fn normal_components(path: &Path) -> Vec<&str> {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
#[path = "manifest.test.rs"]
mod tests;
