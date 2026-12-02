#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use super::{Ext4Reader, ROOT_INO};
use crate::tree::{S_IFCHR, S_IFDIR, S_IFLNK, S_IFREG};

const BLOCK: usize = 4096;
const BLOCKS: usize = 64;
const INODES: u32 = 32;
const INODE_SIZE: usize = 256;
/// The first inode table block; data follows the table.
const TABLE: usize = 2;
const FIRST_DATA: usize = TABLE + (INODES as usize * INODE_SIZE) / BLOCK;

/// One inode of a hand-built disk.
pub(crate) struct Entry {
    pub(crate) mode: u16,
    pub(crate) uid: u32,
    pub(crate) gid: u32,
    pub(crate) mtime: u32,
    pub(crate) links: u16,
    /// File data, a directory's entries (built by the builder) or a slow link's target.
    pub(crate) data: Vec<u8>,
    /// A fast link's target or a device: the block map's 60 bytes.
    pub(crate) block: Option<[u8; 60]>,
    pub(crate) xattrs: Vec<(u8, Vec<u8>, Vec<u8>)>,
}

/// A small ext4 disk built by hand: one group, 4,096-byte blocks, extents, `FILETYPE`, and
/// extended attributes in each inode's body. Inode 2 is the root; others are added in order.
pub(crate) struct TinyExt4 {
    inodes: BTreeMap<u32, Entry>,
    dirs: BTreeMap<u32, Vec<(Vec<u8>, u32, u8)>>,
    next: u32,
}

fn put16(buf: &mut [u8], at: usize, value: u16) {
    buf[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(buf: &mut [u8], at: usize, value: u32) {
    buf[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn file_type(mode: u16) -> u8 {
    match mode & 0o170_000 {
        S_IFREG => 1,
        S_IFDIR => 2,
        S_IFCHR => 3,
        S_IFLNK => 7,
        _ => 5,
    }
}

impl TinyExt4 {
    pub(crate) fn new(root_mode: u16) -> Self {
        let mut disk = TinyExt4 {
            inodes: BTreeMap::new(),
            dirs: BTreeMap::new(),
            next: 11,
        };
        disk.inodes.insert(
            ROOT_INO,
            Entry {
                mode: S_IFDIR | root_mode,
                uid: 0,
                gid: 0,
                mtime: 1,
                links: 2,
                data: Vec::new(),
                block: None,
                xattrs: Vec::new(),
            },
        );
        disk.dirs.insert(ROOT_INO, Vec::new());
        disk
    }

    /// Adds `entry` under `parent` as `name`; answers its inode.
    pub(crate) fn add(&mut self, parent: u32, name: &[u8], entry: Entry) -> u32 {
        let ino = self.next;
        self.next += 1;
        let kind = file_type(entry.mode);
        if entry.mode & 0o170_000 == S_IFDIR {
            self.dirs.insert(ino, Vec::new());
        }
        self.inodes.insert(ino, entry);
        self.link(parent, name, ino, kind);
        ino
    }

    /// Names `ino` again under `parent`.
    pub(crate) fn link(&mut self, parent: u32, name: &[u8], ino: u32, kind: u8) {
        self.dirs
            .get_mut(&parent)
            .unwrap()
            .push((name.to_vec(), ino, kind));
    }

    pub(crate) fn dir(mode: u16, xattrs: Vec<(u8, Vec<u8>, Vec<u8>)>) -> Entry {
        Entry {
            mode: S_IFDIR | mode,
            uid: 0,
            gid: 0,
            mtime: 2,
            links: 2,
            data: Vec::new(),
            block: None,
            xattrs,
        }
    }

    pub(crate) fn file(data: &[u8], xattrs: Vec<(u8, Vec<u8>, Vec<u8>)>) -> Entry {
        Entry {
            mode: S_IFREG | 0o644,
            uid: 1000,
            gid: 1000,
            mtime: 3,
            links: 1,
            data: data.to_vec(),
            block: None,
            xattrs,
        }
    }

    pub(crate) fn whiteout() -> Entry {
        Entry {
            mode: S_IFCHR,
            uid: 0,
            gid: 0,
            mtime: 4,
            links: 1,
            data: Vec::new(),
            block: Some([0; 60]),
            xattrs: Vec::new(),
        }
    }

    pub(crate) fn fast_link(target: &[u8]) -> Entry {
        let mut block = [0u8; 60];
        block[..target.len()].copy_from_slice(target);
        Entry {
            mode: S_IFLNK | 0o777,
            uid: 0,
            gid: 0,
            mtime: 5,
            links: 1,
            data: target.to_vec(),
            block: Some(block),
            xattrs: Vec::new(),
        }
    }

    /// The disk's bytes.
    pub(crate) fn build(mut self) -> Vec<u8> {
        let mut disk = vec![0u8; BLOCK * BLOCKS];
        let sb = &mut disk[1024..2048];
        put32(sb, 0x0, INODES);
        put32(sb, 0x4, BLOCKS as u32);
        put32(sb, 0x14, 0);
        put32(sb, 0x18, 2);
        put32(sb, 0x20, 32_768);
        put32(sb, 0x28, INODES);
        put16(sb, 0x38, 0xEF53);
        put32(sb, 0x4C, 1);
        put16(sb, 0x58, INODE_SIZE as u16);
        put32(sb, 0x60, 0x2 | 0x40);
        put32(&mut disk, BLOCK + 0x8, TABLE as u32);
        // Each directory's entries become its data.
        for (ino, entries) in std::mem::take(&mut self.dirs) {
            let parent = ino;
            let mut block = vec![0u8; BLOCK];
            let mut at = 0;
            let mut all = vec![(b".".to_vec(), ino, 2u8), (b"..".to_vec(), parent, 2u8)];
            all.extend(entries);
            let count = all.len();
            for (i, (name, child, kind)) in all.into_iter().enumerate() {
                let len = (8 + name.len() + 3) & !3;
                let rec = if i + 1 == count { BLOCK - at } else { len };
                put32(&mut block, at, child);
                put16(&mut block, at + 4, rec as u16);
                block[at + 6] = name.len() as u8;
                block[at + 7] = kind;
                block[at + 8..at + 8 + name.len()].copy_from_slice(&name);
                at += rec;
            }
            self.inodes.get_mut(&ino).unwrap().data = block;
        }
        let mut next_block = FIRST_DATA;
        for (ino, entry) in &self.inodes {
            let at = TABLE * BLOCK + (*ino as usize - 1) * INODE_SIZE;
            let raw = &mut disk[at..at + INODE_SIZE];
            put16(raw, 0x0, entry.mode);
            put16(raw, 0x2, entry.uid as u16);
            put16(raw, 0x78, (entry.uid >> 16) as u16);
            put16(raw, 0x18, entry.gid as u16);
            put16(raw, 0x7A, (entry.gid >> 16) as u16);
            put32(raw, 0x4, entry.data.len() as u32);
            put32(raw, 0x10, entry.mtime);
            put16(raw, 0x1A, entry.links);
            put16(raw, 0x80, 32);
            match entry.block {
                Some(block) => raw[0x28..0x64].copy_from_slice(&block),
                None => {
                    put32(raw, 0x20, 0x8_0000);
                    let blocks = entry.data.len().div_ceil(BLOCK);
                    put16(raw, 0x28, 0xF30A);
                    put16(raw, 0x2A, u16::from(blocks > 0));
                    put16(raw, 0x2C, 4);
                    if blocks > 0 {
                        put32(raw, 0x34, 0);
                        put16(raw, 0x38, blocks as u16);
                        put32(raw, 0x3C, next_block as u32);
                    }
                }
            }
            // Extended attributes in the body: entries from 0xA4, values at its end.
            if !entry.xattrs.is_empty() {
                put32(raw, 0xA0, 0xEA02_0000);
                let first = 0xA4;
                let mut entry_at = first;
                let mut value_end = INODE_SIZE;
                for (index, name, value) in &entry.xattrs {
                    value_end -= (value.len() + 3) & !3;
                    raw[value_end..value_end + value.len()].copy_from_slice(value);
                    raw[entry_at] = name.len() as u8;
                    raw[entry_at + 1] = *index;
                    put16(raw, entry_at + 2, (value_end - first) as u16);
                    put32(raw, entry_at + 8, value.len() as u32);
                    raw[entry_at + 16..entry_at + 16 + name.len()].copy_from_slice(name);
                    entry_at += (16 + name.len() + 3) & !3;
                }
                assert!(entry_at + 4 <= value_end, "attributes fit the body");
            }
            if entry.block.is_none() && !entry.data.is_empty() {
                let start = next_block * BLOCK;
                disk[start..start + entry.data.len()].copy_from_slice(&entry.data);
                next_block += entry.data.len().div_ceil(BLOCK);
            }
        }
        assert!(next_block <= BLOCKS);
        disk
    }
}

#[test]
fn a_hand_built_disk_reads_back() {
    let mut disk = TinyExt4::new(0o755);
    let dir = disk.add(
        ROOT_INO,
        b"etc",
        TinyExt4::dir(0o750, vec![(1, b"tag".to_vec(), b"v".to_vec())]),
    );
    let body = vec![7u8; 5000];
    let file = disk.add(dir, b"data", TinyExt4::file(&body, Vec::new()));
    disk.add(ROOT_INO, b"gone", TinyExt4::whiteout());
    disk.add(ROOT_INO, b"link", TinyExt4::fast_link(b"etc/data"));
    let bytes = disk.build();
    let reader = Ext4Reader::open(bytes).unwrap();
    let root = reader.root().unwrap();
    let names: Vec<Vec<u8>> = reader
        .read_dir(&root)
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, [b"etc".to_vec(), b"gone".to_vec(), b"link".to_vec()]);
    let etc = reader.inode(dir).unwrap();
    assert!(etc.is_dir());
    assert_eq!(etc.permissions(), 0o750);
    assert_eq!(
        reader.xattrs(&etc).unwrap().get(&b"user.tag"[..]),
        Some(&b"v".to_vec())
    );
    let data = reader.inode(file).unwrap();
    assert_eq!((data.uid, data.gid), (1000, 1000));
    assert_eq!(reader.read_all(&data, 1 << 20).unwrap(), body);
    let entries = reader.read_dir(&root).unwrap();
    let gone = reader.inode(entries[1].ino).unwrap();
    assert_eq!(gone.kind(), S_IFCHR);
    assert_eq!(gone.device(), (0, 0));
    let link = reader.inode(entries[2].ino).unwrap();
    assert_eq!(reader.read_link(&link).unwrap(), b"etc/data");
    // Bounds: an inode past the count, data past a limit.
    assert!(reader.inode(INODES + 1).is_err());
    assert!(reader.read_all(&data, 10).is_err());
}

#[test]
fn a_disk_that_is_no_template_disk_is_refused() {
    let mut bytes = TinyExt4::new(0o755).build();
    // A journal waiting for recovery.
    bytes[1024 + 0x60] |= 0x4;
    assert!(Ext4Reader::open(bytes).is_err());
    let mut bytes = TinyExt4::new(0o755).build();
    bytes[1024 + 0x38] = 0;
    assert!(Ext4Reader::open(bytes).is_err());
}

/// The reader against `mkfs.ext4 -d`: an independent writer of the same format.
#[cfg(target_os = "linux")]
#[test]
fn a_disk_mkfs_built_reads_back() {
    // Needs Linux: e2fsprogs builds the disk from a tree.
    let dir = tempfile::tempdir().unwrap();
    let tree = dir.path().join("tree");
    std::fs::create_dir_all(tree.join("upper/sub")).unwrap();
    std::fs::write(tree.join("upper/sub/file"), vec![9u8; 70_000]).unwrap();
    std::os::unix::fs::symlink("sub/file", tree.join("upper/link")).unwrap();
    let image = dir.path().join("disk.ext4");
    std::fs::File::create(&image)
        .unwrap()
        .set_len(32 << 20)
        .unwrap();
    let status = crate::upper::mkfs_ext4_command(&tree, &image, &[1; 16], 1)
        .status()
        .unwrap();
    assert!(status.success());
    let reader = Ext4Reader::open(crate::erofs::FileSource::open(&image).unwrap()).unwrap();
    let root = reader.root().unwrap();
    let upper = reader.read_dir(&root).unwrap();
    let upper = upper.iter().find(|e| e.name == b"upper").unwrap();
    let upper = reader.inode(upper.ino).unwrap();
    let entries = reader.read_dir(&upper).unwrap();
    let sub = entries.iter().find(|e| e.name == b"sub").unwrap();
    let sub = reader.inode(sub.ino).unwrap();
    let file = reader.read_dir(&sub).unwrap();
    let file = reader.inode(file[0].ino).unwrap();
    assert_eq!(reader.read_all(&file, 1 << 20).unwrap(), vec![9u8; 70_000]);
    let link = entries.iter().find(|e| e.name == b"link").unwrap();
    let link = reader.inode(link.ino).unwrap();
    assert_eq!(reader.read_link(&link).unwrap(), b"sub/file");
}
