//! The reconcile of the flat memory catalog: what the files under each `flat-memory/` hold,
//! read whole before anything is decided, and the decision, a function of what was read and of
//! which images live executions hold, whatever the order the directories were listed in.
//!
//! For each chain (the generations an image holds):
//!
//! 1. Complete entries live executions hold are kept; the held one of the lowest image ID is
//!    the chain's offered image.
//! 2. Otherwise the complete entry of the lowest image ID is kept and offered.
//! 3. Every other complete entry is a duplicate: removed with its directory where nothing holds
//!    it, else kept for its holders, offered to nobody, and removed at its last lease.
//! 4. An incomplete entry never makes another a duplicate: removed where nothing holds it, else
//!    kept for its holders as a duplicate is.
//! 5. An entry that does not parse is incomplete; a name under `flat-memory/` that is no image
//!    ID is removed, and so is an image directory with no entry that nothing holds (a build that
//!    did not finish). The staging directory is never touched.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::flat::entry::{EntryFile, FlatEntry, GenerationNames, ImageId, STAGING_DIR};

/// One name found under a `flat-memory/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// A directory named by an image ID, with its entry where it parses, and whether the entry
    /// is complete there.
    Image {
        id: ImageId,
        dir: PathBuf,
        entry: Option<FlatEntry>,
        complete: bool,
    },
    /// Any other name.
    Stray(PathBuf),
}

/// An image the reconcile keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Kept {
    pub id: ImageId,
    pub dir: PathBuf,
    /// Its entry; none for a held directory whose entry is missing or does not parse.
    pub entry: Option<FlatEntry>,
}

/// What the reconcile decided.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Decision {
    /// One image of each chain, offered to restores, by image ID.
    pub offered: Vec<Kept>,
    /// Images kept only for the executions that hold them, by image ID.
    pub held: Vec<Kept>,
    /// What is removed, in order.
    pub removed: Vec<PathBuf>,
}

/// Reads every name under each of `roots`, in the roots' order. A root that cannot be listed
/// gives nothing: its images are neither offered nor removed.
pub(crate) fn read_all(roots: &[PathBuf]) -> Vec<Found> {
    let mut found = Vec::new();
    for root in roots {
        let listing = match fs::read_dir(root) {
            Ok(listing) => listing,
            Err(error) => {
                tracing::warn!(root = %root.display(), %error, "a flat memory directory was not listed");
                continue;
            }
        };
        for item in listing.flatten() {
            let name = item.file_name();
            let path = item.path();
            let Some(text) = name.to_str() else {
                found.push(Found::Stray(path));
                continue;
            };
            if text == STAGING_DIR || text == agentrun_chains::BOOT_FILE {
                continue;
            }
            let is_dir = fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir());
            match ImageId::parse(text) {
                Some(id) if is_dir => found.push(read_image(id, path)),
                _ => found.push(Found::Stray(path)),
            }
        }
    }
    found
}

fn read_image(id: ImageId, dir: PathBuf) -> Found {
    let entry = match FlatEntry::read(&dir) {
        EntryFile::Parsed(entry) => Some(entry),
        EntryFile::Missing | EntryFile::Unparsed => None,
    };
    let complete = entry.as_ref().is_some_and(|entry| entry.complete(&dir, id));
    Found::Image {
        id,
        dir,
        entry,
        complete,
    }
}

/// Decides over everything `found`, where `held` says whether a live execution holds an image.
pub(crate) fn decide(mut found: Vec<Found>, held: impl Fn(ImageId) -> bool) -> Decision {
    found.sort_by(|a, b| order(a).cmp(&order(b)));
    let mut decision = Decision::default();
    // A chain is offered once in each shard: a restore maps only an image of its own shard.
    let mut chains: BTreeMap<(PathBuf, Vec<GenerationNames>), Vec<Kept>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for item in found {
        match item {
            Found::Stray(path) => decision.removed.push(path),
            Found::Image {
                id,
                dir,
                entry,
                complete,
            } => {
                // An ID that names a second directory names the first: the second is
                // incomplete.
                let repeated = !seen.insert(id);
                match entry {
                    Some(entry) if complete && !repeated => chains
                        .entry((
                            dir.parent().map(Path::to_path_buf).unwrap_or_default(),
                            entry.generations.clone(),
                        ))
                        .or_default()
                        .push(Kept {
                            id,
                            dir,
                            entry: Some(entry),
                        }),
                    entry if held(id) && !repeated => decision.held.push(Kept { id, dir, entry }),
                    _ => decision.removed.push(dir),
                }
            }
        }
    }
    for (_, images) in chains {
        // The images are in ID order: the first held one, else the first, is offered.
        let chosen = images
            .iter()
            .position(|image| held(image.id))
            .unwrap_or_default();
        for (at, image) in images.into_iter().enumerate() {
            if at == chosen {
                decision.offered.push(image);
            } else if held(image.id) {
                decision.held.push(image);
            } else {
                decision.removed.push(image.dir);
            }
        }
    }
    decision.offered.sort_by_key(|kept| kept.id);
    decision.held.sort_by_key(|kept| kept.id);
    decision
}

/// The order things are decided in: images by ID (then directory), strays by path after them.
fn order(found: &Found) -> (u8, Option<ImageId>, &Path) {
    match found {
        Found::Image { id, dir, .. } => (0, Some(*id), dir),
        Found::Stray(path) => (1, None, path),
    }
}

#[cfg(test)]
#[path = "reconcile.test.rs"]
mod tests;
