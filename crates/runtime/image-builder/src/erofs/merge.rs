//! Layers merged into an image of metadata, and the check of one against its layers.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use agentrun_layer_codec::ByteSource;

use super::read::{ErofsImage, Inode, InodeData};
use super::{BLOCK_SIZE, INCOMPAT_DEVICE_TABLE, decode_rdev, uuid_text};
use crate::apply::OVERLAY_XATTR_PREFIX;
use crate::error::{RecipeSnafu, Result, bad_erofs, bad_input};
use crate::tree::{
    FileData, Metadata, Node, NodeId, NodeKind, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK,
    S_IFMT, S_IFREG, S_IFSOCK, StagingTree,
};

/// The attribute that makes a directory of an upper layer opaque.
const OPAQUE_XATTR: &[u8] = b"trusted.overlay.opaque";

fn metadata_of<S: ByteSource>(image: &ErofsImage<S>, inode: &Inode) -> Result<Metadata> {
    Ok(Metadata {
        mode: inode.mode & 0o7777,
        uid: inode.uid,
        gid: inode.gid,
        mtime: inode.mtime,
        mtime_nsec: inode.mtime_nsec,
        xattrs: image.xattrs(inode)?.into_iter().collect::<BTreeMap<_, _>>(),
    })
}

/// Reads an EROFS layer into a tree whose regular files map their data from `device` (1 for
/// the first layer). A file whose data is inlined or chunked cannot be mapped by one chunk and
/// refuses the layer.
pub fn import_layer<S: ByteSource>(image: &ErofsImage<S>, device: u16) -> Result<StagingTree> {
    let root = image.root()?;
    let mut tree = StagingTree::new(metadata_of(image, &root)?);
    let mut nodes: HashMap<u64, NodeId> = HashMap::from([(root.nid, tree.root())]);
    let mut queue = VecDeque::from([(root, tree.root())]);
    while let Some((dir, dir_id)) = queue.pop_front() {
        for entry in image.read_dir(&dir)? {
            if entry.name == b"." || entry.name == b".." {
                continue;
            }
            if let Some(existing) = nodes.get(&entry.nid).copied() {
                if tree.node(existing)?.kind.is_dir() {
                    return bad_erofs(format!("directory node {} reached twice", entry.nid));
                }
                tree.attach(dir_id, &entry.name, existing)?;
                continue;
            }
            let inode = image.inode(entry.nid)?;
            let kind = match inode.mode & S_IFMT {
                S_IFDIR => NodeKind::Directory(BTreeMap::new()),
                S_IFREG => {
                    let blkaddr = match image.data(&inode)? {
                        InodeData::Plain { blkaddr } => blkaddr.unwrap_or(0),
                        _ => {
                            return bad_erofs(format!(
                                "node {}'s file data is not plain blocks",
                                inode.nid
                            ));
                        }
                    };
                    NodeKind::File(FileData::Mapped {
                        device,
                        blkaddr,
                        size: inode.size,
                    })
                }
                S_IFLNK => NodeKind::Symlink(image.read_all(&inode, BLOCK_SIZE)?),
                S_IFCHR | S_IFBLK => {
                    let (major, minor) = decode_rdev(inode.raw);
                    if inode.mode & S_IFMT == S_IFCHR {
                        NodeKind::CharDevice { major, minor }
                    } else {
                        NodeKind::BlockDevice { major, minor }
                    }
                }
                S_IFIFO => NodeKind::Fifo,
                S_IFSOCK => NodeKind::Socket,
                other => return bad_erofs(format!("node {} has file type {other:#o}", inode.nid)),
            };
            let is_dir = kind.is_dir();
            let id = tree.add(Node::new(metadata_of(image, &inode)?, kind))?;
            tree.attach(dir_id, &entry.name, id)?;
            nodes.insert(entry.nid, id);
            if is_dir {
                queue.push_back((inode, id));
            }
        }
    }
    Ok(tree)
}

/// Merges layers, base first, into the tree overlayfs shows over them: a character device
/// 0/0 hides what lower layers hold at its name, a directory marked opaque hides what they
/// hold under it, an upper directory over a lower one merges with it and takes its
/// metadata, and anything else replaces what is below. Whiteouts and every
/// `trusted.overlay.` attribute are left out; the root is the base layer's.
pub fn merge_layers(layers: Vec<StagingTree>) -> Result<StagingTree> {
    let mut layers = layers.into_iter();
    let Some(mut merged) = layers.next() else {
        return bad_input("a merge of no layer");
    };
    for upper in layers {
        merge_into(&mut merged, &upper)?;
    }
    strip(&mut merged)?;
    Ok(merged)
}

fn merge_into(dst: &mut StagingTree, src: &StagingTree) -> Result<()> {
    let mut links: HashMap<NodeId, NodeId> = HashMap::new();
    let mut pending = vec![(dst.root(), src.root())];
    while let Some((ddir, sdir)) = pending.pop() {
        let entries: Vec<(Vec<u8>, NodeId)> = match src.entries_of(sdir) {
            Some(entries) => entries.iter().map(|(n, id)| (n.clone(), *id)).collect(),
            None => continue,
        };
        for (name, sid) in entries {
            let snode = src.node(sid)?;
            if snode.kind.is_whiteout() {
                dst.detach(ddir, &name)?;
                continue;
            }
            if !snode.kind.is_dir() {
                copy_leaf(dst, ddir, &name, src, sid, &mut links)?;
                continue;
            }
            let opaque = snode.meta.xattrs.get(OPAQUE_XATTR).map(Vec::as_slice) == Some(b"y");
            match dst.lookup(ddir, &name) {
                Some(existing) if !opaque && dst.node(existing)?.kind.is_dir() => {
                    *dst.meta_mut(existing)? = snode.meta.clone();
                    pending.push((existing, sid));
                }
                _ => copy_subtree(dst, ddir, &name, src, sid, &mut links)?,
            }
        }
    }
    Ok(())
}

fn copy_leaf(
    dst: &mut StagingTree,
    ddir: NodeId,
    name: &[u8],
    src: &StagingTree,
    sid: NodeId,
    links: &mut HashMap<NodeId, NodeId>,
) -> Result<()> {
    if let Some(existing) = links.get(&sid).copied() {
        return dst.attach(ddir, name, existing);
    }
    let snode = src.node(sid)?;
    let id = dst.add(Node::new(snode.meta.clone(), snode.kind.clone()))?;
    dst.attach(ddir, name, id)?;
    links.insert(sid, id);
    Ok(())
}

/// Copies the directory `sid` of `src` whole to `name` in `ddir`, replacing what was there;
/// whiteouts under it hide nothing and are left out.
fn copy_subtree(
    dst: &mut StagingTree,
    ddir: NodeId,
    name: &[u8],
    src: &StagingTree,
    sid: NodeId,
    links: &mut HashMap<NodeId, NodeId>,
) -> Result<()> {
    let top = dst.add(Node::new(
        src.node(sid)?.meta.clone(),
        NodeKind::Directory(BTreeMap::new()),
    ))?;
    dst.attach(ddir, name, top)?;
    let mut pending = vec![(top, sid)];
    while let Some((ddir, sdir)) = pending.pop() {
        let entries: Vec<(Vec<u8>, NodeId)> = match src.entries_of(sdir) {
            Some(entries) => entries.iter().map(|(n, id)| (n.clone(), *id)).collect(),
            None => continue,
        };
        for (child_name, child) in entries {
            let node = src.node(child)?;
            if node.kind.is_whiteout() {
                continue;
            }
            if node.kind.is_dir() {
                let id = dst.add(Node::new(
                    node.meta.clone(),
                    NodeKind::Directory(BTreeMap::new()),
                ))?;
                dst.attach(ddir, &child_name, id)?;
                pending.push((id, child));
            } else {
                copy_leaf(dst, ddir, &child_name, src, child, links)?;
            }
        }
    }
    Ok(())
}

/// Leaves out whiteouts and every overlay attribute.
fn strip(tree: &mut StagingTree) -> Result<()> {
    let root = tree.root();
    tree.meta_mut(root)?
        .xattrs
        .retain(|name, _| !name.starts_with(OVERLAY_XATTR_PREFIX));
    let mut pending = vec![root];
    let mut stripped = HashSet::new();
    while let Some(dir) = pending.pop() {
        let entries: Vec<(Vec<u8>, NodeId)> = match tree.entries_of(dir) {
            Some(entries) => entries.iter().map(|(n, id)| (n.clone(), *id)).collect(),
            None => continue,
        };
        for (name, id) in entries {
            if tree.node(id)?.kind.is_whiteout() {
                tree.detach(dir, &name)?;
                continue;
            }
            if stripped.insert(id) {
                tree.meta_mut(id)?
                    .xattrs
                    .retain(|name, _| !name.starts_with(OVERLAY_XATTR_PREFIX));
            }
            if tree.node(id)?.kind.is_dir() {
                pending.push(id);
            }
        }
    }
    Ok(())
}

fn disagree<T>(detail: impl Into<String>) -> Result<T> {
    RecipeSnafu {
        detail: detail.into(),
    }
    .fail()
}

/// Checks an image of metadata against its layers, base first: its device table names each
/// layer by its UUID and spans the layer's blocks; its root has the base layer's mode, owner
/// and time, and its build time is that time; and every file maps its data, by chunks, inside
/// one layer, none from the image itself.
pub fn check_metadata_image<S: ByteSource, L: ByteSource>(
    metadata: &ErofsImage<S>,
    layers: &[ErofsImage<L>],
) -> Result<()> {
    let sb = metadata.superblock();
    if !(2..=4).contains(&layers.len()) {
        return bad_input(format!("an image of metadata over {} layers", layers.len()));
    }
    if usize::from(sb.extra_devices) != layers.len()
        || sb.feature_incompat & INCOMPAT_DEVICE_TABLE == 0
    {
        return disagree(format!(
            "an image of metadata with {} devices over {} layers",
            sb.extra_devices,
            layers.len()
        ));
    }
    for (i, (slot, layer)) in metadata.devices()?.iter().zip(layers).enumerate() {
        let want = uuid_text(&layer.superblock().uuid);
        if slot.tag_text() != want.as_bytes() {
            return disagree(format!(
                "device {} is not tagged with layer {}'s UUID",
                i + 1,
                i + 1
            ));
        }
        if slot.blocks != u64::from(layer.superblock().blocks) {
            return disagree(format!(
                "device {} spans {} blocks; layer {} holds {}",
                i + 1,
                slot.blocks,
                i + 1,
                layer.superblock().blocks
            ));
        }
    }
    let base = layers[0].root()?;
    let root = metadata.root()?;
    if (root.mode, root.uid, root.gid, root.mtime, root.mtime_nsec)
        != (base.mode, base.uid, base.gid, base.mtime, base.mtime_nsec)
    {
        return disagree("a root that is not the base layer's");
    }
    if sb.build_time as i64 != base.mtime {
        return disagree("a build time that is not the base root's time");
    }

    let block = metadata.block_size();
    let mut seen = HashSet::from([root.nid]);
    let mut pending = vec![root];
    while let Some(dir) = pending.pop() {
        for entry in metadata.read_dir(&dir)? {
            if entry.name == b"." || entry.name == b".." || !seen.insert(entry.nid) {
                continue;
            }
            let inode = metadata.inode(entry.nid)?;
            if inode.is_dir() {
                pending.push(inode);
                continue;
            }
            if !inode.is_file() || inode.size == 0 {
                continue;
            }
            let InodeData::Chunks(chunks) = metadata.data(&inode)? else {
                return disagree(format!("node {} holds file data of its own", inode.nid));
            };
            for chunk in chunks {
                let (Some(address), Some(layer)) = (
                    chunk.blkaddr,
                    usize::from(chunk.device)
                        .checked_sub(1)
                        .and_then(|i| layers.get(i)),
                ) else {
                    return disagree(format!(
                        "node {} maps a chunk outside the layers",
                        inode.nid
                    ));
                };
                let end = u64::from(address) + chunk.length.div_ceil(block);
                if end > u64::from(layer.superblock().blocks) {
                    return disagree(format!(
                        "node {} maps past device {}'s blocks",
                        inode.nid, chunk.device
                    ));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "merge.test.rs"]
mod tests;
