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

#[test]
fn a_toolkit_image_reads_its_tree() {
    let image = open();
    let root = image.inode(image.root_nid()).unwrap();
    assert!(root.is_dir());
    let names: Vec<Vec<u8>> = image
        .read_dir(&root)
        .unwrap()
        .into_iter()
        .map(|entry| entry.name)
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
    let entries = image.read_dir(&many).unwrap();
    assert_eq!(entries.len(), 402);
    assert!(many.size > BLOCK_SIZE);
    for pair in entries.windows(2) {
        assert!(pair[0].position < pair[1].position);
    }
    assert!(entries.iter().any(|entry| entry.position >= BLOCK_SIZE));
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
}
