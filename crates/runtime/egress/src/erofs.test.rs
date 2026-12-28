use super::*;
use crate::support::sample_toolkit;

fn open() -> Erofs<Vec<u8>> {
    Erofs::open(sample_toolkit()).unwrap()
}

fn walk(image: &Erofs<Vec<u8>>, path: &str) -> Inode {
    let mut inode = image.inode(image.root_nid()).unwrap();
    for component in path.split('/').filter(|c| !c.is_empty()) {
        let nid = image
            .lookup(&inode, component.as_bytes())
            .unwrap()
            .unwrap_or_else(|| panic!("no {component}"));
        inode = image.inode(nid).unwrap();
    }
    inode
}

/// An entry of a directory: its name, node, position and the position after it.
pub(crate) type Listed = (Vec<u8>, u64, u64, u64);

/// Every entry of directory `inode`.
pub(crate) fn entries<S: ImageBytes>(image: &Erofs<S>, inode: &Inode) -> io::Result<Vec<Listed>> {
    let mut entries = Vec::new();
    let ended = image.list(inode, 0, |entry| {
        entries.push((entry.name.to_vec(), entry.nid, entry.position, entry.next));
        true
    })?;
    assert!(ended);
    Ok(entries)
}

#[test]
fn a_toolkit_image_reads_its_tree() {
    let image = open();
    let root = image.inode(image.root_nid()).unwrap();
    assert!(root.is_dir());
    let names: Vec<Vec<u8>> = entries(&image, &root)
        .unwrap()
        .into_iter()
        .map(|entry| entry.0)
        .collect();
    for name in [&b"."[..], b"..", b"bin", b"data", b"lib", b"many"] {
        assert!(names.contains(&name.to_vec()), "{names:?}");
    }

    let tool = walk(&image, "bin/tool");
    assert!(tool.is_file());
    assert_eq!(tool.mode & 0o7777, 0o755);
    assert_eq!((tool.uid, tool.gid), (1000, 1000));
    let mut buf = vec![0u8; 64];
    let read = image.read(&tool, 0, &mut buf).unwrap();
    assert_eq!(&buf[..read], b"#!/bin/sh\necho tool\n");

    let link = walk(&image, "lib/tool");
    assert!(link.is_symlink());
    assert_eq!(image.read_link(&link).unwrap(), b"../bin/tool");
}

#[test]
fn a_read_crosses_blocks_and_stops_at_the_end() {
    let image = open();
    let big = walk(&image, "data/big.bin");
    assert_eq!(big.size, 10_000);
    let mut buf = vec![0u8; 8_192];
    let read = image.read(&big, 4_000, &mut buf).unwrap();
    assert_eq!(read, 6_000);
    for (i, byte) in buf[..read].iter().enumerate() {
        assert_eq!(u32::from(*byte), (4_000 + i as u32) % 251);
    }
    assert_eq!(image.read(&big, 10_000, &mut buf).unwrap(), 0);
}

#[test]
fn a_large_directory_spans_blocks_with_rising_positions() {
    let image = open();
    let many = walk(&image, "many");
    let entries = entries(&image, &many).unwrap();
    assert_eq!(entries.len(), 402);
    assert!(many.size > BLOCK_SIZE);
    for pair in entries.windows(2) {
        assert!(pair[0].2 < pair[1].2);
        assert_eq!(pair[0].3, pair[1].2, "the next entry's position");
    }
    assert_eq!(entries[401].3, many.size);
    assert!(entries.iter().any(|entry| entry.2 >= BLOCK_SIZE));
    assert!(image.lookup(&many, b"file-0399").unwrap().is_some());
    assert!(image.lookup(&many, b"file-0400").unwrap().is_none());
}

#[test]
fn a_damaged_image_refuses_rather_than_reading_past_itself() {
    let mut bytes = sample_toolkit();
    bytes[1_024] ^= 0xff;
    assert!(Erofs::open(bytes).is_err());

    let mut bytes = sample_toolkit();
    // Another block size.
    bytes[1_024 + 12] = 9;
    assert!(Erofs::open(bytes).is_err());

    let image = open();
    // A node far past the image answers an error.
    assert!(image.inode(1 << 40).is_err());
    assert!(image.inode(u64::MAX).is_err());

    let short = sample_toolkit()[..8_192].to_vec();
    assert!(Erofs::open(short).is_err());

    // Files in chunks, and a device table: refused before a guest meets such a file.
    for feature in [0x4, 0x8, 0x100] {
        let mut bytes = sample_toolkit();
        bytes[1_024 + 80..1_024 + 84].copy_from_slice(&u32::to_le_bytes(feature));
        assert!(Erofs::open(bytes).is_err(), "{feature:#x}");
    }
}

#[test]
fn a_directory_whose_names_do_not_rise_is_refused_and_not_searched() {
    let names = |names: &[&str]| -> Vec<Vec<u8>> {
        names.iter().map(|name| name.as_bytes().to_vec()).collect()
    };
    let found = |names: &[Vec<u8>], name: &[u8]| {
        let image = Erofs::open(directory(names)).unwrap();
        let root = image.inode(image.root_nid()).unwrap();
        (image.lookup(&root, name), entries(&image, &root).is_ok())
    };
    let (found_a, listed) = found(&names(&[".", "a", "b"]), b"a");
    assert!(matches!(found_a, Ok(Some(101))) && listed);
    for wrong in [&["b", "a"][..], &["a", "a"], &["a", "b/c"], &["a\0", "b"]] {
        let (found_a, listed) = found(&names(wrong), b"a");
        assert!(found_a.is_err() && !listed, "{wrong:?}");
    }
}

#[test]
fn an_inode_is_one_read_and_a_directory_without_its_dot_has_its_links() {
    let mut bytes = directory(&[b"a".to_vec()]);
    // A compact inode after the root's 64 bytes, whose format says one link or no `.`.
    let mut put = |at: usize, value: &[u8]| {
        let at = BLOCK_BYTES + 64 + at;
        bytes[at..at + value.len()].copy_from_slice(value);
    };
    put(0, &0x10u16.to_le_bytes());
    put(4, &(S_IFDIR | 0o755).to_le_bytes());
    put(6, &5u16.to_le_bytes());
    let file = {
        let mut bytes = bytes.clone();
        let mode = (S_IFREG | 0o644).to_le_bytes();
        bytes[BLOCK_BYTES + 68..BLOCK_BYTES + 70].copy_from_slice(&mode);
        Erofs::open(bytes).unwrap()
    };
    assert_eq!(file.inode(2).unwrap().nlink, 1);
    let image = Erofs::open(Counted(bytes, 0.into())).unwrap();
    image.bytes.take();
    assert_eq!(image.inode(2).unwrap().nlink, 5);
    assert_eq!(image.bytes.take(), 1);
    assert!(image.inode(image.root_nid()).unwrap().is_dir());
    assert_eq!(image.bytes.take(), 1, "an extended inode too");
    // The last slot of the image holds a compact inode and no more.
    let last = (image.bytes.len() - BLOCK_SIZE) / SLOT_BYTES - 1;
    assert!(image.inode(last).is_ok());
    assert!(image.inode(last + 1).is_err());
}

/// An image of one directory with `names`, which are sorted: its root, whose blocks begin at
/// block 2. The node of a name is its place among them plus 100.
pub(crate) fn directory(names: &[Vec<u8>]) -> Vec<u8> {
    let mut blocks: Vec<Vec<u8>> = Vec::new();
    let mut rest = names;
    let mut nid = 100u64;
    while !rest.is_empty() {
        let mut bytes = 0;
        let count = rest
            .iter()
            .take_while(|name| {
                bytes += name.len() + DIRENT_BYTES as usize;
                bytes <= BLOCK_BYTES
            })
            .count();
        let mut block = Vec::with_capacity(BLOCK_BYTES);
        let mut name_at = count * DIRENT_BYTES as usize;
        for name in &rest[..count] {
            block.extend(nid.to_le_bytes());
            block.extend((name_at as u16).to_le_bytes());
            block.extend([0, 0]);
            name_at += name.len();
            nid += 1;
        }
        block.extend(rest[..count].concat());
        blocks.push(block);
        rest = &rest[count..];
    }
    let size = blocks
        .last()
        .map_or(0, |last| (blocks.len() - 1) * BLOCK_BYTES + last.len());
    let mut image = vec![0u8; 2 * BLOCK_BYTES];
    let mut put = |at: usize, bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
    put(1_024, &MAGIC.to_le_bytes());
    put(1_024 + 12, &[12]);
    put(1_024 + 36, &((blocks.len() + 2) as u32).to_le_bytes());
    put(1_024 + 40, &1u32.to_le_bytes());
    // The root: an extended inode, node 0, with its data in plain blocks.
    put(BLOCK_BYTES, &1u16.to_le_bytes());
    put(BLOCK_BYTES + 4, &(S_IFDIR | 0o755).to_le_bytes());
    put(BLOCK_BYTES + 8, &(size as u64).to_le_bytes());
    put(BLOCK_BYTES + 16, &2u32.to_le_bytes());
    for mut block in blocks {
        block.resize(BLOCK_BYTES, 0);
        image.extend(block);
    }
    image
}

/// An image that counts its reads.
struct Counted(Vec<u8>, std::sync::atomic::AtomicUsize);

impl ImageBytes for Counted {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.0.read_exact_at(offset, buf)
    }
}

impl Counted {
    fn take(&self) -> usize {
        self.1.swap(0, std::sync::atomic::Ordering::Relaxed)
    }
}

#[test]
fn a_name_is_found_in_a_directory_of_any_size_in_few_reads() {
    for (count, most) in [(1, 1), (2, 1), (170, 2), (5_000, 6), (65_536, 11)] {
        let names: Vec<Vec<u8>> = (0..count)
            .map(|i| format!("name-of-a-file-{i:08}").into_bytes())
            .collect();
        let image = Erofs::open(Counted(directory(&names), 0.into())).unwrap();
        let root = image.inode(image.root_nid()).unwrap();
        let listed = entries(&image, &root).unwrap();
        assert_eq!(listed.len(), names.len());
        assert_eq!(listed[count - 1].3, root.size);
        // The first and the last name of each block, and some between them.
        let edges = |at: usize| {
            [at.checked_sub(1), Some(at), at.checked_add(1)]
                .into_iter()
                .flatten()
                .any(|at| {
                    listed
                        .get(at)
                        .is_some_and(|entry| entry.2 % BLOCK_SIZE == 0)
                })
        };
        for (at, name) in names.iter().enumerate() {
            if at % 97 != 0 && !edges(at) {
                continue;
            }
            image.bytes.take();
            assert_eq!(image.lookup(&root, name).unwrap(), Some(at as u64 + 100));
            let reads = image.bytes.take();
            assert!(reads <= most, "{reads} reads for name {at} of {count}");
            // Its beginning, and a name between it and the next.
            assert_eq!(image.lookup(&root, &name[..name.len() - 1]).unwrap(), None);
            assert_eq!(
                image.lookup(&root, &[name, &b"-"[..]].concat()).unwrap(),
                None
            );
        }
        for absent in [&b""[..], b"a", b"name", b"z", &[0xff; 255]] {
            image.bytes.take();
            assert_eq!(image.lookup(&root, absent).unwrap(), None);
            assert!(image.bytes.take() <= most);
        }
    }
}

#[test]
fn a_listing_goes_on_from_a_position_and_reads_no_more_than_it_takes() {
    let names: Vec<Vec<u8>> = (0..5_000).map(|i| format!("{i:04}").into_bytes()).collect();
    let image = Erofs::open(Counted(directory(&names), 0.into())).unwrap();
    let root = image.inode(image.root_nid()).unwrap();
    image.bytes.take();
    let whole = entries(&image, &root).unwrap();
    let blocks = image.bytes.take() as u64;
    assert_eq!(blocks, root.size.div_ceil(BLOCK_SIZE));
    // Pages of 100 names list every name once.
    let (mut listed, mut position) = (Vec::new(), 0);
    loop {
        let mut left = 100;
        let ended = image
            .list(&root, position, |entry| {
                if left == 0 {
                    return false;
                }
                left -= 1;
                listed.push((entry.name.to_vec(), entry.nid, entry.position, entry.next));
                true
            })
            .unwrap();
        assert!(image.bytes.take() <= 2, "100 names are in two blocks");
        if ended {
            break;
        }
        position = listed.last().unwrap().3;
    }
    assert!(listed == whole, "the pages list what one listing does");
    // A position between two records goes on at the next one, and one past the end at none.
    let mut first = None;
    image
        .list(&root, 13, |entry| {
            first = Some(entry.position);
            false
        })
        .unwrap();
    assert_eq!(first, Some(24));
    assert!(image.list(&root, u64::MAX, |_| panic!("an entry")).unwrap());
}
