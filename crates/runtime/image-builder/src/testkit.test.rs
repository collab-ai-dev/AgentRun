//! Helpers the unit tests share: trees built by hand, and trees and images described as
//! comparable maps.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use agentrun_layer_codec::ByteSource;

use crate::content::ContentStore;
use crate::erofs::{ErofsImage, InodeData, decode_rdev};
use crate::tree::{
    FileData, Metadata, Node, NodeId, NodeKind, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK,
    S_IFMT, S_IFREG, S_IFSOCK, StagingTree, split_path,
};

/// A scratch directory and a content store in it.
pub(crate) struct Kit {
    pub(crate) dir: tempfile::TempDir,
    pub(crate) store: ContentStore,
}

impl Kit {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ContentStore::create(&dir.path().join("spill")).unwrap();
        Kit { dir, store }
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub(crate) fn file(&mut self, bytes: &[u8], mode: u16) -> Node {
        let content = self.store.store_bytes(bytes).unwrap();
        Node::new(
            Metadata::with_mode(mode),
            NodeKind::File(FileData::Stored(content)),
        )
    }
}

pub(crate) fn tree() -> StagingTree {
    StagingTree::new(Metadata::with_mode(0o755))
}

pub(crate) fn dir(mode: u16) -> Node {
    Node::new(
        Metadata::with_mode(mode),
        NodeKind::Directory(BTreeMap::new()),
    )
}

pub(crate) fn symlink(target: &[u8]) -> Node {
    Node::new(
        Metadata::with_mode(0o777),
        NodeKind::Symlink(target.to_vec()),
    )
}

pub(crate) fn node(kind: NodeKind, mode: u16) -> Node {
    Node::new(Metadata::with_mode(mode), kind)
}

pub(crate) fn put(tree: &mut StagingTree, path: &str, node: Node) -> NodeId {
    let components = split_path(path.as_bytes()).unwrap();
    let place = tree
        .place(&components, Some(&Metadata::with_mode(0o755)))
        .unwrap()
        .unwrap();
    tree.put(&place, node).unwrap()
}

pub(crate) fn link(tree: &mut StagingTree, path: &str, target: &str) {
    let target = tree.find(target.as_bytes(), false).unwrap().unwrap();
    let components = split_path(path.as_bytes()).unwrap();
    let place = tree
        .place(&components, Some(&Metadata::with_mode(0o755)))
        .unwrap()
        .unwrap();
    tree.attach(place.dir, &place.name, target).unwrap();
}

/// One entry as a reader sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Desc {
    pub(crate) mode: u16,
    pub(crate) uid: u32,
    pub(crate) gid: u32,
    pub(crate) mtime: i64,
    pub(crate) mtime_nsec: u32,
    pub(crate) xattrs: BTreeMap<Vec<u8>, Vec<u8>>,
    /// A file's bytes, a link's target, a device's numbers.
    pub(crate) data: Vec<u8>,
    /// Which paths share the entry's node (the first path in walk order names the group).
    pub(crate) group: String,
}

fn device_bytes(major: u32, minor: u32) -> Vec<u8> {
    format!("{major}:{minor}").into_bytes()
}

/// Describes every entry of a tree, the root as "".
pub(crate) fn describe_tree(tree: &StagingTree, store: &ContentStore) -> BTreeMap<String, Desc> {
    let mut out = BTreeMap::new();
    let mut groups: HashMap<NodeId, String> = HashMap::new();
    let mut entries = vec![(Vec::new(), tree.root())];
    entries.extend(tree.walk().unwrap());
    for (path, id) in entries {
        let path = String::from_utf8(path).unwrap();
        let node = tree.node(id).unwrap();
        let data = match &node.kind {
            NodeKind::File(FileData::Stored(c)) => store.read_all(c, 64 << 20).unwrap(),
            NodeKind::File(FileData::Mapped { .. }) => panic!("a mapped file in a staged tree"),
            NodeKind::Symlink(target) => target.clone(),
            NodeKind::CharDevice { major, minor } | NodeKind::BlockDevice { major, minor } => {
                device_bytes(*major, *minor)
            }
            _ => Vec::new(),
        };
        let group = groups.entry(id).or_insert_with(|| path.clone()).clone();
        out.insert(
            path,
            Desc {
                mode: node.mode(),
                uid: node.meta.uid,
                gid: node.meta.gid,
                mtime: node.meta.mtime,
                mtime_nsec: node.meta.mtime_nsec,
                xattrs: node.meta.xattrs.clone(),
                data,
                group,
            },
        );
    }
    out
}

/// Describes every entry of an image, reading file data held by device `d` from `devices[d -
/// 1]`.
pub(crate) fn describe_image<S: ByteSource, D: ByteSource>(
    image: &ErofsImage<S>,
    devices: &[ErofsImage<D>],
) -> BTreeMap<String, Desc> {
    let mut out = BTreeMap::new();
    let mut groups: HashMap<u64, String> = HashMap::new();
    let mut pending = vec![(String::new(), image.root().unwrap())];
    // Depth first in name order, as a tree walks.
    let mut order = Vec::new();
    while let Some((path, inode)) = pending.pop() {
        if inode.is_dir() {
            let mut entries = image.read_dir(&inode).unwrap();
            entries.sort_by(|a, b| b.name.cmp(&a.name));
            for entry in entries {
                if entry.name == b"." || entry.name == b".." {
                    continue;
                }
                let name = String::from_utf8(entry.name).unwrap();
                let child = if path.is_empty() {
                    name
                } else {
                    format!("{path}/{name}")
                };
                pending.push((child, image.inode(entry.nid).unwrap()));
            }
        }
        order.push((path, inode));
    }
    for (path, inode) in order {
        let data = match inode.mode & S_IFMT {
            S_IFREG => match image.data(&inode).unwrap() {
                InodeData::Chunks(chunks) => {
                    let mut bytes = Vec::new();
                    for chunk in chunks {
                        let mut buf = vec![0u8; chunk.length as usize];
                        match chunk.blkaddr {
                            None => {}
                            Some(address) if chunk.device == 0 => {
                                image
                                    .source()
                                    .read_exact_at(u64::from(address) * 4096, &mut buf)
                                    .unwrap();
                            }
                            Some(address) => {
                                devices[usize::from(chunk.device) - 1]
                                    .source()
                                    .read_exact_at(u64::from(address) * 4096, &mut buf)
                                    .unwrap();
                            }
                        }
                        bytes.extend_from_slice(&buf);
                    }
                    bytes
                }
                _ => image.read_all(&inode, 64 << 20).unwrap(),
            },
            S_IFLNK => image.read_all(&inode, 4096).unwrap(),
            S_IFCHR | S_IFBLK => {
                let (major, minor) = decode_rdev(inode.raw);
                device_bytes(major, minor)
            }
            S_IFDIR | S_IFIFO | S_IFSOCK => Vec::new(),
            other => panic!("file type {other:#o}"),
        };
        let group = groups
            .entry(inode.nid)
            .or_insert_with(|| path.clone())
            .clone();
        out.insert(
            path,
            Desc {
                mode: inode.mode,
                uid: inode.uid,
                gid: inode.gid,
                mtime: inode.mtime,
                mtime_nsec: inode.mtime_nsec,
                xattrs: image.xattrs(&inode).unwrap().into_iter().collect(),
                data,
                group,
            },
        );
    }
    out
}
