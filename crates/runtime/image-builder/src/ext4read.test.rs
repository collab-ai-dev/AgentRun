#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use proptest::prelude::*;

use super::{Ext4Reader, Extent, ROOT_INO, acl_of_disk};
use crate::tree::{S_IFCHR, S_IFDIR, S_IFLNK, S_IFREG};

pub(crate) const BLOCK: usize = 4096;
const BLOCKS: usize = 64;
const INODES: u32 = 32;
pub(crate) const INODE_SIZE: usize = 256;
/// The first inode table block; data follows the table.
pub(crate) const TABLE: usize = 2;

/// Where inode `ino` of a hand-built disk lies.
pub(crate) fn inode_at(ino: u32) -> usize {
    TABLE * BLOCK + (ino as usize - 1) * INODE_SIZE
}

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
    /// The inodes and the blocks of the disk.
    room: (u32, usize),
}

pub(crate) fn put16(buf: &mut [u8], at: usize, value: u16) {
    buf[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub(crate) fn put32(buf: &mut [u8], at: usize, value: u32) {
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
            room: (INODES, BLOCKS),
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

    /// The disk with room for `inodes` inodes, each with a block or two of data.
    pub(crate) fn with_room(mut self, inodes: u32) -> Self {
        let inodes = inodes.next_multiple_of((BLOCK / INODE_SIZE) as u32);
        self.room = (inodes, 64 + 3 * inodes as usize);
        self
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
        self.name(parent, name, ino, kind);
        ino
    }

    /// Names `ino` again under `parent`.
    pub(crate) fn link(&mut self, parent: u32, name: &[u8], ino: u32, kind: u8) {
        self.inodes.get_mut(&ino).unwrap().links += 1;
        self.name(parent, name, ino, kind);
    }

    fn name(&mut self, parent: u32, name: &[u8], ino: u32, kind: u8) {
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
        let (inodes, blocks) = self.room;
        let mut disk = vec![0u8; BLOCK * blocks];
        let sb = &mut disk[1024..2048];
        put32(sb, 0x0, inodes);
        put32(sb, 0x4, blocks as u32);
        put32(sb, 0x14, 0);
        put32(sb, 0x18, 2);
        put32(sb, 0x20, 32_768);
        put32(sb, 0x28, inodes);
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
        let mut next_block = TABLE + (inodes as usize * INODE_SIZE) / BLOCK;
        for (ino, entry) in &self.inodes {
            let at = inode_at(*ino);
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
        assert!(next_block <= blocks);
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

/// A disk of one file at `/file`, and the file's inode.
fn one_file(data: &[u8]) -> (Vec<u8>, u32) {
    let mut disk = TinyExt4::new(0o755);
    let file = disk.add(ROOT_INO, b"file", TinyExt4::file(data, Vec::new()));
    (disk.build(), file)
}

/// Writes at `at` a node of an extent tree at `depth` whose `count` entries name `child` each.
fn put_node(bytes: &mut [u8], at: usize, depth: u16, count: usize, child: u32) {
    put16(bytes, at, 0xF30A);
    put16(bytes, at + 2, count as u16);
    put16(bytes, at + 6, depth);
    for i in 0..count {
        put32(bytes, at + 12 + 12 * i, i as u32);
        put32(bytes, at + 12 + 12 * i + 4, child);
        put16(bytes, at + 12 + 12 * i + 8, 0);
    }
}

#[test]
fn a_tree_that_names_one_block_many_times_ends_at_the_disk_s_blocks() {
    // Six levels of 340 names each: 340 to the 5th nodes to read, in five blocks of the disk.
    for leaf_extents in [0, 340] {
        let (mut bytes, file) = one_file(b"x");
        put_node(&mut bytes, inode_at(file) + 0x28, 5, 4, 50);
        for (block, depth) in [(50, 4), (51, 3), (52, 2), (53, 1)] {
            put_node(&mut bytes, block * BLOCK, depth, 340, block as u32 + 1);
        }
        put_node(&mut bytes, 54 * BLOCK, 0, 0, 0);
        for i in 0..leaf_extents {
            let at = 54 * BLOCK + 12 + 12 * i;
            put32(&mut bytes, at, i as u32);
            put16(&mut bytes, at + 4, 1);
            put32(&mut bytes, at + 8, 60);
        }
        put16(&mut bytes, 54 * BLOCK + 2, leaf_extents as u16);
        let reader = Ext4Reader::open(bytes).unwrap();
        let inode = reader.inode(file).unwrap();
        assert!(reader.extents(&inode).is_err());
    }
}

#[test]
fn extents_out_of_order_over_each_other_or_past_the_disk_are_refused() {
    /// The first block of the file, the blocks, and the first block of the disk.
    type Run = (u32, u16, u32);
    let good: [Run; 2] = [(0, 2, 40), (5, 1, 50)];
    let cases: [(&[Run], bool); 6] = [
        (&good, true),
        (&[(5, 1, 50), (0, 2, 40)], false),
        (&[(0, 2, 40), (1, 1, 50)], false),
        (&[(0, 0, 40)], false),
        (&[(0, 2, 63)], false),
        (&[(0, 30, 10), (30, 30, 10), (60, 30, 10)], false),
    ];
    for (extents, is_sound) in cases {
        let (mut bytes, file) = one_file(b"x");
        let node = inode_at(file) + 0x28;
        put16(&mut bytes, node + 2, extents.len() as u16);
        for (i, (logical, len, physical)) in extents.iter().enumerate() {
            put32(&mut bytes, node + 12 + 12 * i, *logical);
            put16(&mut bytes, node + 16 + 12 * i, *len);
            put16(&mut bytes, node + 18 + 12 * i, 0);
            put32(&mut bytes, node + 20 + 12 * i, *physical);
        }
        let reader = Ext4Reader::open(bytes).unwrap();
        let inode = reader.inode(file).unwrap();
        assert_eq!(reader.extents(&inode).is_ok(), is_sound, "{extents:?}");
    }
}

#[test]
fn a_superblock_that_no_kernel_mounts_is_refused() {
    let field = |at: usize, value: u16| {
        let mut bytes = TinyExt4::new(0o755).build();
        put16(&mut bytes, 1024 + at, value);
        Ext4Reader::open(bytes)
    };
    for inode_size in [0, 64, 129, 255, 257, 8192] {
        assert!(field(0x58, inode_size).is_err(), "{inode_size}");
    }
    // 64-bit descriptors of a size past any.
    let mut bytes = TinyExt4::new(0o755).build();
    bytes[1024 + 0x60] |= 0x80;
    put16(&mut bytes, 1024 + 0xFE, 2048);
    assert!(Ext4Reader::open(bytes).is_err());
    // More blocks than the disk's bytes.
    assert!(field(0x4, BLOCKS as u16 + 1).is_err());
    assert!(field(0x4, BLOCKS as u16).is_ok());
}

#[test]
fn a_file_mapped_by_indirect_blocks_reads_with_its_holes() {
    let (mut bytes, file) = one_file(b"x");
    let at = inode_at(file);
    // `chattr -e` in a guest leaves such a file: block 1 in the inode, block 12 and block 14
    // under the first block of names, block 12 + 1,024 under the second level.
    put32(&mut bytes, at + 0x20, 0);
    bytes[at + 0x28..at + 0x64].fill(0);
    put32(&mut bytes, at + 0x28 + 4, 40);
    put32(&mut bytes, at + 0x28 + 48, 41);
    put32(&mut bytes, at + 0x28 + 52, 42);
    put32(&mut bytes, 41 * BLOCK, 43);
    put32(&mut bytes, 41 * BLOCK + 8, 44);
    put32(&mut bytes, 42 * BLOCK, 45);
    put32(&mut bytes, 45 * BLOCK, 46);
    let mapped = [(1usize, 40usize), (12, 43), (14, 44), (12 + 1024, 46)];
    for (i, (_, physical)) in mapped.iter().enumerate() {
        bytes[physical * BLOCK..(physical + 1) * BLOCK].fill(i as u8 + 1);
    }
    let size = (12 + 1024 + 1) * BLOCK;
    put32(&mut bytes, at + 0x4, size as u32);
    let reader = Ext4Reader::open(bytes.clone()).unwrap();
    let inode = reader.inode(file).unwrap();
    let mut wanted = vec![0u8; size];
    for (i, (logical, _)) in mapped.iter().enumerate() {
        wanted[logical * BLOCK..(logical + 1) * BLOCK].fill(i as u8 + 1);
    }
    assert!(reader.read_all(&inode, 1 << 30).unwrap() == wanted);

    // A block of names that names itself at every level.
    for i in 0..1024 {
        put32(&mut bytes, 41 * BLOCK + 4 * i, 41);
    }
    put32(&mut bytes, at + 0x28 + 56, 41);
    let reader = Ext4Reader::open(bytes).unwrap();
    assert!(reader.extents(&reader.inode(file).unwrap()).is_err());
}

#[test]
fn an_acl_is_answered_as_the_kernel_shows_it() {
    // user::rw-, user:1000:r--, group::r--, mask::r--, other::---
    let stored = [
        &1u32.to_le_bytes()[..],
        &[1, 0, 6, 0],
        &[2, 0, 4, 0, 0xE8, 3, 0, 0],
        &[4, 0, 4, 0],
        &[0x10, 0, 4, 0],
        &[0x20, 0, 0, 0],
    ]
    .concat();
    let none = [0xff; 4];
    let shown = [
        &2u32.to_le_bytes()[..],
        &[1, 0, 6, 0],
        &none,
        &[2, 0, 4, 0, 0xE8, 3, 0, 0],
        &[4, 0, 4, 0],
        &none,
        &[0x10, 0, 4, 0],
        &none,
        &[0x20, 0, 0, 0],
        &none,
    ]
    .concat();
    let mut disk = TinyExt4::new(0o755);
    let file = TinyExt4::file(b"x", vec![(2, Vec::new(), stored.clone())]);
    let file = disk.add(ROOT_INO, b"file", file);
    let reader = Ext4Reader::open(disk.build()).unwrap();
    let xattrs = reader.xattrs(&reader.inode(file).unwrap()).unwrap();
    assert_eq!(xattrs[&b"system.posix_acl_access"[..]], shown);

    assert!(acl_of_disk(&stored[..stored.len() - 1]).is_err());
    assert!(acl_of_disk(&stored[..10]).is_err());
    assert!(acl_of_disk(&shown).is_err());
    assert!(acl_of_disk(&[1, 0, 0, 0, 0x40, 0, 4, 0]).is_err());
}

#[test]
fn a_name_that_no_path_can_hold_is_refused() {
    for name in [&b"a/b"[..], b"..\0", b"/"] {
        let mut disk = TinyExt4::new(0o755);
        disk.add(ROOT_INO, name, TinyExt4::file(b"x", Vec::new()));
        let reader = Ext4Reader::open(disk.build()).unwrap();
        assert!(reader.read_dir(&reader.root().unwrap()).is_err());
    }
}

/// Reads all that a disk holds: every inode with its attributes, data, entries and target.
fn read_everything(bytes: Vec<u8>) {
    let Ok(reader) = Ext4Reader::open(bytes) else {
        return;
    };
    for ino in 1..=reader.superblock().inodes.min(INODES) {
        let Ok(inode) = reader.inode(ino) else {
            continue;
        };
        let _ = reader.xattrs(&inode);
        let _ = reader.read_dir(&inode);
        let _ = reader.read_link(&inode);
        if let Ok(extents) = reader.extents(&inode) {
            let blocks: u64 = extents.iter().map(|extent| extent.len).sum();
            assert!(blocks <= reader.superblock().blocks);
        }
        let _ = reader.read_all(&inode, 1 << 20);
    }
}

fn a_disk_of_every_kind() -> Vec<u8> {
    let mut disk = TinyExt4::new(0o755);
    let acl = [1, 0, 0, 0, 1, 0, 6, 0, 4, 0, 4, 0, 0x20, 0, 4, 0].to_vec();
    let etc = disk.add(ROOT_INO, b"etc", TinyExt4::dir(0o750, Vec::new()));
    let file = TinyExt4::file(&[7; 9000], vec![(2, Vec::new(), acl)]);
    let file = disk.add(etc, b"data", file);
    disk.link(etc, b"again", file, 1);
    disk.add(etc, b"gone", TinyExt4::whiteout());
    disk.add(ROOT_INO, b"link", TinyExt4::fast_link(b"etc/data"));
    disk.build()
}

/// Half the damage falls on the superblock, the descriptors and the inode table: the rest is data.
fn damage() -> impl Strategy<Value = Vec<(usize, u8)>> {
    let head = (TABLE + 2) * BLOCK;
    let place = prop_oneof![
        1024..2048usize,
        BLOCK..head,
        inode_at(2)..inode_at(3),
        head..BLOCKS * BLOCK
    ];
    proptest::collection::vec((place, any::<u8>()), 1..8)
}

proptest! {
    #[test]
    fn a_damaged_disk_is_read_or_refused_and_never_more(damage in damage()) {
        let mut bytes = a_disk_of_every_kind();
        for (at, byte) in damage {
            bytes[at] = byte;
        }
        read_everything(bytes);
    }

    #[test]
    fn a_read_of_many_extents_is_that_of_each_block(
        runs in proptest::collection::vec((0..3u64, 1..4u64, any::<bool>()), 0..12),
        offset in 0..200_000u64,
        length in 0..60_000usize,
        short in 0..5000u64,
    ) {
        let mut bytes = TinyExt4::new(0o755).build();
        for (block, chunk) in bytes.chunks_mut(BLOCK).enumerate().skip(8) {
            chunk.fill(block as u8);
        }
        let reader = Ext4Reader::open(bytes).unwrap();
        let (mut extents, mut logical, mut physical) = (Vec::new(), 0, 8);
        for (hole, len, unwritten) in runs {
            logical += hole;
            extents.push(Extent { logical, len, physical, unwritten });
            logical += len;
            physical += len;
        }
        let mut inode = reader.root().unwrap();
        inode.size = (logical * BLOCK as u64).saturating_sub(short);
        let mut read = vec![0xAA; length];
        reader.read_at(&inode, &extents, offset, &mut read).unwrap();
        for (i, byte) in read.iter().enumerate() {
            let at = offset + i as u64;
            let block = at / BLOCK as u64;
            let holder = extents.iter().find(|e| (e.logical..e.logical + e.len).contains(&block));
            let wanted = holder
                .filter(|e| at < inode.size && !e.unwritten)
                .map_or(0, |e| (e.physical + block - e.logical) as u8);
            prop_assert_eq!(*byte, wanted, "at {}", at);
        }
    }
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
