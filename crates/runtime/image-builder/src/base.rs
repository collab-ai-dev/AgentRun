//! An explicit base: layer 1 is the base image's tree alone, and layer 2 holds what the
//! image's own layers changed, so every image built on one base shares one layer 1.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::error::{Result, bad_input, refuse};
use crate::tree::{Metadata, Node, NodeId, NodeKind, StagingTree};

/// A base image: its identity (its manifest digest), the diff IDs of its layers, and its tree.
#[derive(Clone, Debug)]
pub struct ExplicitBase {
    /// The base's identity: what layer 1's recipe is made from.
    pub identity: String,
    /// The SHA-256 of each of its layers' uncompressed tar streams, base first.
    pub diff_ids: Vec<[u8; 32]>,
    /// Its tree.
    pub tree: StagingTree,
}

impl ExplicitBase {
    /// Checks that the image's first layers are the base's, by content.
    pub fn check_prefix(&self, image_diff_ids: &[[u8; 32]]) -> Result<()> {
        if self.diff_ids.is_empty() {
            return bad_input("a base with no layer");
        }
        if image_diff_ids.len() < self.diff_ids.len()
            || image_diff_ids[..self.diff_ids.len()] != self.diff_ids[..]
        {
            return refuse(
                "the base",
                "the image's first layers are not the base's layers",
            );
        }
        Ok(())
    }
}

/// What layer 2 holds at one path.
enum Change {
    /// The merged tree's node (and everything under it).
    Copy(NodeId),
    /// A whiteout: the base holds the path; the merged tree does not.
    Whiteout,
    /// The directory itself, with the merged tree's metadata (its entries merge with the
    /// base's).
    Directory(NodeId),
}

/// The tree of what `merged` holds differently from `base`: each path the merged tree holds
/// differently (with its parent directories, as the merged tree holds them) and a 0/0
/// character-device whiteout for each base path it lacks. Under a path of `skip` (a direct
/// subtree, which the writable disk covers) only the directory itself is compared. `None`
/// where nothing differs: the image is the base alone. The roots' own metadata is not
/// compared; an image of metadata takes the base's.
pub fn diff_from_base(
    base: &StagingTree,
    merged: &StagingTree,
    skip: &[Vec<Vec<u8>>],
) -> Result<Option<StagingTree>> {
    let skip: HashSet<&[Vec<u8>]> = skip.iter().map(Vec::as_slice).collect();
    let mut changes: Vec<(Vec<Vec<u8>>, Change)> = Vec::new();
    let mut pending = vec![(base.root(), merged.root(), Vec::<Vec<u8>>::new())];
    while let Some((bdir, mdir, path)) = pending.pop() {
        let (Some(bentries), Some(mentries)) = (base.entries_of(bdir), merged.entries_of(mdir))
        else {
            continue;
        };
        for (name, mid) in mentries {
            let mut child = path.clone();
            child.push(name.clone());
            let mnode = merged.node(*mid)?;
            let bnode = match bentries.get(name) {
                Some(bid) => Some((*bid, base.node(*bid)?)),
                None => None,
            };
            if skip.contains(child.as_slice()) {
                if !bnode.is_some_and(|(_, b)| b.kind.is_dir()) || !mnode.kind.is_dir() {
                    changes.push((child, Change::Directory(*mid)));
                }
                continue;
            }
            match bnode {
                None => changes.push((child, Change::Copy(*mid))),
                Some((bid, bnode)) if bnode.kind.is_dir() && mnode.kind.is_dir() => {
                    if bnode.meta != mnode.meta {
                        changes.push((child.clone(), Change::Directory(*mid)));
                    }
                    pending.push((bid, *mid, child));
                }
                Some((_, bnode)) => {
                    if !bnode.same_entry(mnode) {
                        changes.push((child, Change::Copy(*mid)));
                    }
                }
            }
        }
        for name in bentries.keys() {
            if !mentries.contains_key(name) {
                let mut child = path.clone();
                child.push(name.clone());
                changes.push((child, Change::Whiteout));
            }
        }
    }
    if changes.is_empty() {
        return Ok(None);
    }
    changes.sort_by(|a, b| a.0.cmp(&b.0));

    let root_meta = merged.node(merged.root())?.meta.clone();
    let mut diff = StagingTree::new(root_meta);
    let mut links: HashMap<NodeId, NodeId> = HashMap::new();
    for (path, change) in changes {
        let Some((name, parents)) = path.split_last() else {
            continue;
        };
        let dir = ensure_parents(&mut diff, merged, parents)?;
        match change {
            Change::Whiteout => {
                let id = diff.add(Node::new(
                    Metadata::with_mode(0),
                    NodeKind::CharDevice { major: 0, minor: 0 },
                ))?;
                diff.attach(dir, name, id)?;
            }
            Change::Directory(mid) => {
                let meta = merged.node(mid)?.meta.clone();
                match diff.lookup(dir, name) {
                    Some(existing) if diff.node(existing)?.kind.is_dir() => {
                        *diff.meta_mut(existing)? = meta;
                    }
                    _ => {
                        let id = diff.add(Node::new(meta, NodeKind::Directory(BTreeMap::new())))?;
                        diff.attach(dir, name, id)?;
                    }
                }
            }
            Change::Copy(mid) => copy_from(&mut diff, dir, name, merged, mid, &mut links)?,
        }
    }
    Ok(Some(diff))
}

/// Makes every directory of `parents` in `diff`, with the merged tree's metadata; answers the
/// last.
fn ensure_parents(
    diff: &mut StagingTree,
    merged: &StagingTree,
    parents: &[Vec<u8>],
) -> Result<NodeId> {
    let mut dir = diff.root();
    let mut mdir = merged.root();
    for name in parents {
        let Some(mid) = merged.lookup(mdir, name) else {
            return bad_input("a change under a directory the merged tree lacks");
        };
        mdir = mid;
        dir = match diff.lookup(dir, name) {
            Some(existing) => existing,
            None => {
                let meta = merged.node(mid)?.meta.clone();
                let id = diff.add(Node::new(meta, NodeKind::Directory(BTreeMap::new())))?;
                diff.attach(dir, name, id)?;
                id
            }
        };
    }
    Ok(dir)
}

/// Copies the merged tree's node `mid` (and everything under it) to `name` in `dir`.
fn copy_from(
    diff: &mut StagingTree,
    dir: NodeId,
    name: &[u8],
    merged: &StagingTree,
    mid: NodeId,
    links: &mut HashMap<NodeId, NodeId>,
) -> Result<()> {
    let mut pending = vec![(dir, name.to_vec(), mid)];
    while let Some((dir, name, mid)) = pending.pop() {
        if let Some(existing) = links.get(&mid).copied() {
            diff.attach(dir, &name, existing)?;
            continue;
        }
        let node = merged.node(mid)?;
        match &node.kind {
            NodeKind::Directory(entries) => {
                let id = diff.add(Node::new(
                    node.meta.clone(),
                    NodeKind::Directory(BTreeMap::new()),
                ))?;
                diff.attach(dir, &name, id)?;
                for (child_name, child) in entries {
                    pending.push((id, child_name.clone(), *child));
                }
            }
            other => {
                let id = diff.add(Node::new(node.meta.clone(), other.clone()))?;
                diff.attach(dir, &name, id)?;
                links.insert(mid, id);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "base.test.rs"]
mod tests;
