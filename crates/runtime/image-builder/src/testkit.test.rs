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

/// The kernel's and erofs-utils' view of an image (Linux): `fsck.erofs` over it and its
/// devices, and as root a read-only mount of it, described as [`describe_tree`] describes a
/// tree. Each part that cannot run here says so and is left out.
#[cfg(target_os = "linux")]
pub(crate) mod kernel {
    use std::collections::{BTreeMap, HashMap};
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::{Desc, device_bytes};

    /// Runs `fsck.erofs` over `image` with `devices`; false where it is not installed.
    pub(crate) fn fsck(image: &Path, devices: &[&Path]) -> bool {
        let mut command = Command::new("fsck.erofs");
        for device in devices {
            command.arg(format!("--device={}", device.display()));
        }
        let out = match command.arg(image).output() {
            Ok(out) => out,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("skipped: fsck.erofs is not installed (erofs-utils)");
                return false;
            }
            Err(error) => panic!("fsck.erofs: {error}"),
        };
        assert!(
            out.status.success(),
            "fsck.erofs refused {}: {}{}",
            image.display(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        true
    }

    /// A read-only EROFS mount over loop devices, unmounted and detached when dropped.
    pub(crate) struct Mounted {
        dir: tempfile::TempDir,
        loops: Vec<String>,
        mounted: bool,
    }

    impl Mounted {
        pub(crate) fn path(&self) -> &Path {
            self.dir.path()
        }
    }

    impl Drop for Mounted {
        fn drop(&mut self) {
            if self.mounted {
                let _ = Command::new("umount").arg(self.dir.path()).status();
            }
            for device in &self.loops {
                let _ = Command::new("losetup").args(["-d", device]).status();
            }
        }
    }

    /// Mounts `image` with `devices`, each attached read-only to a loop device of its own (a
    /// device the table names must be a block device); `None` where this process is not root.
    pub(crate) fn mount(image: &Path, devices: &[&Path]) -> Option<Mounted> {
        let root = std::fs::read_to_string("/proc/self/status")
            .unwrap()
            .lines()
            .find_map(|l| l.strip_prefix("Uid:"))
            .and_then(|ids| ids.split_whitespace().nth(1).map(|id| id == "0"))
            .unwrap_or(false);
        if !root {
            eprintln!("skipped: the kernel mount of an EROFS image needs root");
            return None;
        }
        let mut mounted = Mounted {
            dir: tempfile::tempdir().unwrap(),
            loops: Vec::new(),
            mounted: false,
        };
        for file in std::iter::once(image).chain(devices.iter().copied()) {
            let out = Command::new("losetup")
                .args(["--find", "--show", "--read-only"])
                .arg(file)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "losetup {}: {}",
                file.display(),
                String::from_utf8_lossy(&out.stderr)
            );
            mounted
                .loops
                .push(String::from_utf8(out.stdout).unwrap().trim().to_owned());
        }
        let mut options = vec!["ro".to_owned()];
        options.extend(mounted.loops[1..].iter().map(|d| format!("device={d}")));
        let out = Command::new("mount")
            .args(["-t", "erofs", "-o", &options.join(",")])
            .arg(&mounted.loops[0])
            .arg(mounted.dir.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "the kernel refused to mount {}: {}",
            image.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        mounted.mounted = true;
        Some(mounted)
    }

    fn xattrs(path: &Path) -> BTreeMap<Vec<u8>, Vec<u8>> {
        let mut names = vec![0u8; 64 << 10];
        let n = rustix::fs::llistxattr(path, &mut names[..]).unwrap();
        let mut out = BTreeMap::new();
        for name in names[..n].split(|b| *b == 0).filter(|n| !n.is_empty()) {
            let key = std::ffi::CString::new(name).unwrap();
            let mut value = vec![0u8; 64 << 10];
            let len = rustix::fs::lgetxattr(path, key.as_c_str(), &mut value[..]).unwrap();
            value.truncate(len);
            out.insert(name.to_vec(), value);
        }
        out
    }

    /// Describes a mounted tree: depth first in name order, the root as "".
    pub(crate) fn describe_mounted(root: &Path) -> BTreeMap<String, Desc> {
        let mut out = BTreeMap::new();
        let mut groups: HashMap<u64, String> = HashMap::new();
        let mut pending: Vec<(String, PathBuf)> = vec![(String::new(), root.to_path_buf())];
        while let Some((path, full)) = pending.pop() {
            let meta = std::fs::symlink_metadata(&full).unwrap();
            let kind = meta.file_type();
            let data = if kind.is_file() {
                std::fs::read(&full).unwrap_or_else(|e| panic!("{path}: {e}"))
            } else if kind.is_symlink() {
                std::os::unix::ffi::OsStrExt::as_bytes(
                    std::fs::read_link(&full).unwrap().as_os_str(),
                )
                .to_vec()
            } else if std::os::unix::fs::FileTypeExt::is_char_device(&kind)
                || std::os::unix::fs::FileTypeExt::is_block_device(&kind)
            {
                let rdev = meta.rdev();
                device_bytes(rustix::fs::major(rdev), rustix::fs::minor(rdev))
            } else {
                Vec::new()
            };
            if kind.is_dir() {
                let mut names: Vec<_> = std::fs::read_dir(&full)
                    .unwrap()
                    .map(|e| e.unwrap().file_name())
                    .collect();
                names.sort_by(|a, b| b.cmp(a));
                for name in names {
                    let name = name.into_string().unwrap();
                    let child = if path.is_empty() {
                        name.clone()
                    } else {
                        format!("{path}/{name}")
                    };
                    pending.push((child, full.join(name)));
                }
            }
            let group = groups
                .entry(meta.ino())
                .or_insert_with(|| path.clone())
                .clone();
            out.insert(
                path,
                Desc {
                    mode: meta.mode() as u16,
                    uid: meta.uid(),
                    gid: meta.gid(),
                    mtime: meta.mtime(),
                    mtime_nsec: meta.mtime_nsec() as u32,
                    xattrs: xattrs(&full),
                    data,
                    group,
                },
            );
        }
        out
    }

    /// The longest symbolic link target Linux reads back: a path's limit less its NUL.
    const LINK_TARGET_MAX: usize = 4095;

    /// Checks `image` with `fsck.erofs` and, as root, that the kernel's mount of it shows
    /// `want`, entry by entry. A link target longer than Linux reads back is seen cut to it.
    pub(crate) fn check(image: &Path, devices: &[&Path], want: &BTreeMap<String, Desc>) {
        fsck(image, devices);
        let Some(mounted) = mount(image, devices) else {
            return;
        };
        let got = describe_mounted(mounted.path());
        assert_eq!(
            got.keys().collect::<Vec<_>>(),
            want.keys().collect::<Vec<_>>()
        );
        for (path, desc) in want {
            let mut desc = desc.clone();
            if u32::from(desc.mode) & 0o170000 == 0o120000 {
                desc.data.truncate(LINK_TARGET_MAX);
            }
            assert_eq!(got[path], desc, "{path}");
        }
    }
}
