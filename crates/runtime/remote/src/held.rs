//! The index of manifests this node holds, for the range provider's inventory.
//!
//! The control process states the index whole to a process it has not told, then one numbered
//! step at a time (learned entries, deleted objects, dropped entries) at a position (epoch,
//! sequence). A step applies only at the index's position plus one; the position is answered
//! either way, and a gap makes the control process state the index whole again. An entry that
//! cannot be read (a canonical manifest that does not hash to its digest) is not held, is
//! logged once and counted; the rest of the update applies.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_artifact_format::Manifest;
use agentrun_identity::ObjectDigest;
use agentrun_node_channel::remote::v1 as wire;
use sha2::{Digest, Sha256};

use crate::metrics::METRICS;

/// One held manifest: the objects held for it, and the blob names a canonical manifest binds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldEntry {
    pub objects: BTreeSet<ObjectDigest>,
    /// Blob name to object, where a canonical manifest has the digest.
    pub binding: Option<BTreeMap<String, ObjectDigest>>,
}

/// What an update came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    /// Where the index stands now.
    pub position: (u64, u64),
    /// Whether the update applied.
    pub applied: bool,
    /// Entries refused.
    pub refused: u32,
}

/// The index of held manifests.
#[derive(Clone, Debug, Default)]
pub struct HeldIndex {
    position: Option<(u64, u64)>,
    entries: BTreeMap<ObjectDigest, HeldEntry>,
}

fn digest32(bytes: &[u8]) -> Option<ObjectDigest> {
    let array: [u8; 32] = bytes.try_into().ok()?;
    Some(ObjectDigest::from_bytes(array))
}

impl HeldIndex {
    /// An index never stated.
    pub fn new() -> Self {
        HeldIndex::default()
    }

    /// Where the index stands: (epoch, sequence), `(0, 0)` before it is first stated.
    pub fn position(&self) -> (u64, u64) {
        self.position.unwrap_or((0, 0))
    }

    /// The manifests held.
    pub fn manifests(&self) -> impl Iterator<Item = &ObjectDigest> {
        self.entries.keys()
    }

    /// The entry of `manifest`.
    pub fn entry(&self, manifest: &ObjectDigest) -> Option<&HeldEntry> {
        self.entries.get(manifest)
    }

    /// Entries held.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is held.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Applies `update`.
    pub fn apply(&mut self, update: &wire::HeldManifests) -> Applied {
        let at = update.at.map_or((0, 0), |p| (p.epoch, p.seq));
        let mut refused = 0;
        if update.replace {
            self.entries.clear();
        } else {
            let next = matches!(
                self.position,
                Some((epoch, seq)) if epoch == at.0 && seq.checked_add(1) == Some(at.1)
            );
            if !next {
                return Applied {
                    position: self.position(),
                    applied: false,
                    refused: 0,
                };
            }
        }
        for learned in &update.learned {
            match read_entry(learned) {
                Ok((manifest, entry)) => {
                    let held = self.entries.entry(manifest).or_default();
                    held.objects.extend(entry.objects);
                    if entry.binding.is_some() {
                        held.binding = entry.binding;
                    }
                }
                Err(reason) => {
                    refused += 1;
                    METRICS.held_manifests_refused_total.inc();
                    tracing::warn!(%reason, "a held manifest entry is not held");
                }
            }
        }
        for forgotten in &update.forgotten {
            if let Some(manifest) = digest32(forgotten) {
                self.entries.remove(&manifest);
            }
        }
        let deleted: BTreeSet<ObjectDigest> =
            update.deleted.iter().filter_map(|d| digest32(d)).collect();
        if !deleted.is_empty() {
            self.entries.retain(|_, entry| {
                entry.objects.retain(|o| !deleted.contains(o));
                if let Some(binding) = &mut entry.binding {
                    binding.retain(|_, o| !deleted.contains(o));
                }
                !entry.objects.is_empty()
            });
        }
        self.position = Some(at);
        Applied {
            position: at,
            applied: true,
            refused,
        }
    }
}

fn read_entry(held: &wire::HeldManifest) -> Result<(ObjectDigest, HeldEntry), String> {
    let manifest = digest32(&held.manifest)
        .ok_or_else(|| format!("a manifest digest of {} bytes", held.manifest.len()))?;
    let mut objects = BTreeSet::new();
    for object in &held.objects {
        objects.insert(
            digest32(object)
                .ok_or_else(|| format!("an object digest of {} bytes", object.len()))?,
        );
    }
    let mut binding = None;
    if let Some(canonical) = &held.canonical_manifest {
        let hashed: [u8; 32] = Sha256::digest(canonical).into();
        if hashed != *manifest.as_bytes() {
            return Err(format!(
                "the canonical manifest does not hash to {manifest}"
            ));
        }
        let decoded = Manifest::decode(canonical)
            .map_err(|e| format!("the canonical manifest of {manifest} is refused: {e}"))?;
        let mut names = BTreeMap::new();
        for blob in &decoded.document().blobs {
            names.insert(blob.name.clone(), blob.digest);
            objects.insert(blob.digest);
        }
        binding = Some(names);
    }
    Ok((manifest, HeldEntry { objects, binding }))
}

#[cfg(test)]
#[path = "held.test.rs"]
mod tests;
