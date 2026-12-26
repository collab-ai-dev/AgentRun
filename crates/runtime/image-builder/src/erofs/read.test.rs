#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::OnceLock;

use proptest::prelude::*;

use crate::erofs::{COMPAT_SB_CHKSUM, ErofsImage, Inode, SUPER_OFFSET, le32, write_image};
use crate::recipe::{ImageRole, Recipe};
use crate::testkit::{Kit, dir, node, put, symlink, tree};
use crate::tree::NodeKind;

#[test]
fn an_entry_is_found_by_halves_as_the_listing_has_it() {
    let mut kit = Kit::new();
    let mut root = tree();
    // No entry, a few in the inode's own block, and names over many blocks.
    for (name, count) in [("empty", 0), ("few", 5), ("many", 1_500)] {
        put(&mut root, name, dir(0o755));
        for i in 0..count {
            let file = kit.file(b"", 0o644);
            put(&mut root, &format!("{name}/file-{:05}", i * 2), file);
        }
    }
    let options =
        Recipe::new("sha256:found", ImageRole::Layer(1), &[]).erofs_options(0, Vec::new());
    let mut bytes = Vec::new();
    write_image(&root, &kit.store, &options, &mut bytes, &kit.path("found")).unwrap();
    let image = ErofsImage::open(bytes).unwrap();
    let top = image.root().unwrap();
    for (name, count) in [("empty", 0), ("few", 5), ("many", 1_500)] {
        let found = image.find(&top, name.as_bytes()).unwrap().unwrap();
        let inode = image.inode(found.nid).unwrap();
        let listed = image.read_dir(&inode).unwrap();
        assert_eq!(listed.len(), count + 2);
        for entry in &listed {
            assert_eq!(
                image.find(&inode, &entry.name).unwrap().as_ref(),
                Some(entry)
            );
        }
        for i in 0..=count {
            let between = format!("file-{:05}", i * 2 + 1);
            assert_eq!(image.find(&inode, between.as_bytes()).unwrap(), None);
        }
        for absent in ["", "!", "zzz"] {
            assert_eq!(image.find(&inode, absent.as_bytes()).unwrap(), None);
        }
    }
    let file = image.find(&top, b"few").unwrap().unwrap();
    let few = image.inode(file.nid).unwrap();
    let file = image.find(&few, b"file-00000").unwrap().unwrap();
    assert!(image.find(&image.inode(file.nid).unwrap(), b"x").is_err());
}

/// An image of each kind of node: files in the inode's block, over whole blocks and of zeros only,
/// links, a device, a directory over many blocks, and attributes.
fn an_image_of_every_kind() -> &'static (Vec<u8>, Vec<Inode>) {
    static IMAGE: OnceLock<(Vec<u8>, Vec<Inode>)> = OnceLock::new();
    IMAGE.get_or_init(|| {
        let mut kit = Kit::new();
        let mut root = tree();
        for (name, bytes) in [
            ("etc/small", vec![1; 40]),
            ("etc/blocks", vec![2; 20_000]),
            ("etc/zeros", vec![0; 90_000]),
            ("etc/none", Vec::new()),
        ] {
            let mut file = kit.file(&bytes, 0o644);
            (file.meta.xattrs).insert(b"user.note".to_vec(), name.as_bytes().to_vec());
            put(&mut root, name, file);
        }
        put(&mut root, "bin/link", symlink(b"../etc/small"));
        let (major, minor) = (1, 3);
        let null = NodeKind::CharDevice { major, minor };
        put(&mut root, "dev/null", node(null, 0o666));
        for i in 0..400 {
            let file = kit.file(b"x", 0o600);
            put(&mut root, &format!("many/file-{i:04}"), file);
        }
        let options = Recipe::new("sha256:every", ImageRole::Layer(1), &[])
            .erofs_options(1_700_000_000, Vec::new());
        let mut bytes = Vec::new();
        write_image(&root, &kit.store, &options, &mut bytes, &kit.path("every")).unwrap();
        // Without its checksum, which would refuse every change of the first block.
        let at = SUPER_OFFSET as usize + 8;
        let compat = le32(&bytes, at) & !COMPAT_SB_CHKSUM;
        bytes[at..at + 4].copy_from_slice(&compat.to_le_bytes());
        let image = ErofsImage::open(bytes.clone()).unwrap();
        let mut nodes = vec![image.root().unwrap()];
        let mut next = 0;
        while let Some(inode) = nodes.get(next).cloned() {
            next += 1;
            if inode.is_dir() {
                for entry in image.read_dir(&inode).unwrap() {
                    if entry.name != b"." && entry.name != b".." {
                        nodes.push(image.inode(entry.nid).unwrap());
                    }
                }
            }
        }
        // The kinds first, then the many files that are alike.
        nodes.truncate(20);
        (bytes, nodes)
    })
}

/// Where a byte is overwritten: in the superblock, in an inode or what follows it, or anywhere.
#[derive(Clone, Debug)]
enum Place {
    Super(usize),
    Inode(prop::sample::Index, usize),
    Any(prop::sample::Index),
}

/// What is written there: a byte, or a field's extreme.
fn damage() -> impl Strategy<Value = Vec<(Place, Vec<u8>)>> {
    let place = prop_oneof![
        2 => (0..128usize).prop_map(Place::Super),
        3 => (any::<prop::sample::Index>(), 0..96usize)
            .prop_map(|(node, at)| Place::Inode(node, at)),
        // The size, and the format.
        3 => (any::<prop::sample::Index>(), prop::sample::select(vec![0, 8]))
            .prop_map(|(node, at)| Place::Inode(node, at)),
        2 => any::<prop::sample::Index>().prop_map(Place::Any),
    ];
    let written = prop_oneof![
        4 => any::<u8>().prop_map(|byte| vec![byte]),
        1 => Just(vec![0; 4]),
        1 => Just(vec![0xff; 4]),
        1 => (0..5_000u64).prop_map(|under| (u64::MAX - under).to_le_bytes().to_vec()),
        1 => (0..5_000u64).prop_map(|under| (i64::MAX as u64 - under).to_le_bytes().to_vec()),
    ];
    prop::collection::vec((place, written), 1..12)
}

#[test]
fn metadata_that_ends_past_the_image_is_refused() {
    let (bytes, nodes) = an_image_of_every_kind();
    let whole = ErofsImage::open(bytes.clone()).unwrap();
    whole.metadata_extents().unwrap();
    // The size of an inode, at its byte 8.
    let mut refused = 0;
    for node in nodes {
        for size in [i64::MAX as u64 - 4_096, bytes.len() as u64 * 2] {
            let mut bytes = bytes.clone();
            let at = node.offset as usize + 8;
            bytes[at..at + 8].copy_from_slice(&size.to_le_bytes());
            let length = bytes.len() as u64;
            match ErofsImage::open(bytes).unwrap().metadata_extents() {
                Ok(extents) => {
                    for (offset, bytes) in extents {
                        assert!(offset.checked_add(bytes).unwrap() <= length);
                    }
                }
                Err(_) => refused += 1,
            }
        }
    }
    assert!(refused > 0);
}

proptest! {
    #[test]
    fn a_damaged_image_is_read_or_refused_and_never_more(
        damage in damage(),
        at in any::<u64>(),
        noise in prop::collection::vec(any::<u8>(), 0..4_200),
    ) {
        let (bytes, nodes) = an_image_of_every_kind();
        let mut bytes = bytes.clone();
        let length = bytes.len() as u64;
        for (place, written) in damage {
            let at = match place {
                Place::Super(at) => SUPER_OFFSET as usize + at,
                Place::Inode(node, at) => node.get(nodes).offset as usize + at,
                Place::Any(at) => at.index(bytes.len()),
            };
            let at = at.min(bytes.len() - written.len());
            bytes[at..at + written.len()].copy_from_slice(&written);
        }
        prop_assert!(ErofsImage::open(noise).is_err());
        let Ok(image) = ErofsImage::open(bytes) else {
            return Ok(());
        };
        let _ = image.devices();
        if let Ok(extents) = image.metadata_extents() {
            let mut end = 0;
            for (offset, bytes) in extents {
                prop_assert!(offset >= end && bytes > 0);
                end = offset.checked_add(bytes).unwrap();
                prop_assert!(end <= length);
            }
        }
        let mut buffer = vec![0; 9_000];
        for node in nodes {
            let Ok(inode) = image.inode(node.nid) else {
                continue;
            };
            let _ = image.xattrs(&inode);
            let _ = image.read_dir(&inode);
            let _ = image.find(&inode, b"file-0200");
            let _ = image.read_all(&inode, 1 << 20);
            for offset in [0, 4_000, at, inode.size.saturating_sub(5)] {
                let wanted = inode.size.saturating_sub(offset).min(buffer.len() as u64) as usize;
                let _ = image.read_data(&inode, offset, &mut buffer[..wanted]);
            }
        }
    }
}
