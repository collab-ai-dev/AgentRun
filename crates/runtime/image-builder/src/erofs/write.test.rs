use std::collections::BTreeMap;

use agentrun_layer_codec::ByteSource;

use super::{ErofsOptions, WriteSummary, write_image};
use crate::erofs::{
    BLOCK_SIZE, DeviceSlot, ErofsImage, InodeData, LAYOUT_CHUNK_BASED, LAYOUT_FLAT_INLINE,
    LAYOUT_FLAT_PLAIN, NULL_ADDR, PAD_BYTES, superblock_checksum,
};
use crate::testkit::{Kit, describe_image, describe_tree, dir, link, node, put, symlink, tree};
use crate::tree::{FileData, NodeKind, StagingTree};

fn options() -> ErofsOptions {
    ErofsOptions {
        uuid: [0x42; 16],
        label: b"ar-noinline".to_vec(),
        build_time: 0,
        build_time_nsec: 0,
        devices: Vec::new(),
        pad_to: PAD_BYTES,
    }
}

fn write(kit: &Kit, tree: &StagingTree, options: &ErofsOptions) -> (Vec<u8>, WriteSummary) {
    let mut out = Vec::new();
    let summary = write_image(tree, &kit.store, options, &mut out, &kit.path("image")).unwrap();
    (out, summary)
}

/// A tree of every kind of entry, the sizes around a block, hard links, attributes and owners
/// past 16 bits.
fn rich_tree(kit: &mut Kit) -> StagingTree {
    let mut t = tree();
    for (name, size) in [
        ("empty", 0usize),
        ("one", 1),
        ("under", 4095),
        ("block", 4096),
    ] {
        let bytes: Vec<u8> = (0..size).map(|i| (i % 253) as u8 + 1).collect();
        put(&mut t, &format!("data/{name}"), kit.file(&bytes, 0o644));
    }
    let big: Vec<u8> = (0..(1 << 20) + 3).map(|i| (i * 7 % 255) as u8).collect();
    put(&mut t, "data/big", kit.file(&big, 0o600));
    put(&mut t, "data/over", kit.file(&[9u8; 4097], 0o640));
    link(&mut t, "data/big-link", "data/big");
    link(&mut t, "other/big-link", "data/big");

    put(&mut t, "links/short", symlink(b"../data/one"));
    put(&mut t, "links/long", symlink(&vec![b'x'; 3000]));
    put(&mut t, "links/full", symlink(&vec![b'y'; 4096]));

    put(
        &mut t,
        "dev/null",
        node(NodeKind::CharDevice { major: 1, minor: 3 }, 0o666),
    );
    put(
        &mut t,
        "dev/sda",
        node(
            NodeKind::BlockDevice {
                major: 8,
                minor: 300,
            },
            0o660,
        ),
    );
    put(&mut t, "run/fifo", node(NodeKind::Fifo, 0o600));
    put(&mut t, "run/socket", node(NodeKind::Socket, 0o755));

    let mut owned = kit.file(b"owned", 0o4711);
    owned.meta.uid = 100_000;
    owned.meta.gid = 70_000;
    owned.meta.mtime = 1_700_000_123;
    owned.meta.mtime_nsec = 456;
    owned.meta.xattrs = BTreeMap::from([
        (b"user.mime".to_vec(), b"text/plain".to_vec()),
        // A well-formed capability set (revision 2, effective, `CAP_NET_BIND_SERVICE`): the
        // kernel refuses to read a malformed one.
        (
            b"security.capability".to_vec(),
            vec![1, 0, 0, 2, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ),
        (b"trusted.x".to_vec(), Vec::new()),
        // A valid access ACL of the file's mode (its owner, group and others): the kernel answers
        // every permission check of a file whose ACL is malformed with an I/O error.
        (
            b"system.posix_acl_access".to_vec(),
            vec![
                2, 0, 0, 0, // version
                1, 0, 7, 0, 0xff, 0xff, 0xff, 0xff, // the owner: rwx
                4, 0, 1, 0, 0xff, 0xff, 0xff, 0xff, // the group: --x
                0x20, 0, 1, 0, 0xff, 0xff, 0xff, 0xff, // others: --x
            ],
        ),
    ]);
    put(&mut t, "owned", owned);

    let mut negative = kit.file(b"old", 0o644);
    negative.meta.mtime = -86_400;
    put(&mut t, "old", negative);

    // A directory of many entries spans several blocks; names that sort before `.` too.
    for i in 0..600 {
        put(
            &mut t,
            &format!("many/entry-with-a-longish-name-{i:04}"),
            kit.file(&[], 0o644),
        );
    }
    put(&mut t, "many/+plus", kit.file(b"+", 0o644));
    put(&mut t, "many/-dash", kit.file(b"-", 0o644));
    put(&mut t, "many/sub", dir(0o700));
    t
}

#[test]
fn every_entry_reads_back_as_it_was_staged() {
    let mut kit = Kit::new();
    let t = rich_tree(&mut kit);
    let (bytes, summary) = write(&kit, &t, &options());
    let image = ErofsImage::open(bytes.as_slice()).unwrap();
    let staged = describe_tree(&t, &kit.store);
    let read = describe_image::<_, &[u8]>(&image, &[]);
    assert_eq!(staged.len(), read.len());
    for (path, want) in &staged {
        let got = read.get(path).unwrap_or_else(|| panic!("{path} missing"));
        assert_eq!(got, want, "{path}");
    }
    assert_eq!(summary.inodes, image.superblock().inos);
    // One inode per node: a file's extra names share its inode.
    assert_eq!(summary.inodes, t.node_count());
    assert_eq!(read["data/big-link"].group, "data/big");
    assert_eq!(read["other/big-link"].group, "data/big");
}

#[test]
fn the_image_is_padded_and_its_superblock_states_the_recipe() {
    let mut kit = Kit::new();
    let t = rich_tree(&mut kit);
    let (bytes, summary) = write(&kit, &t, &options());
    assert_eq!(bytes.len() as u64, summary.size);
    assert!(summary.size.is_multiple_of(PAD_BYTES));
    let image = ErofsImage::open(bytes.as_slice()).unwrap();
    let sb = image.superblock();
    assert_eq!(u64::from(sb.blocks) * BLOCK_SIZE, summary.size);
    assert_eq!(sb.uuid, [0x42; 16]);
    assert_eq!(sb.label(), b"ar-noinline");
    assert_eq!(sb.build_time, 0);
    assert_eq!(sb.root_nid, 36, "the root follows the superblock");
    assert_eq!(sb.feature_incompat, 0);
    assert_eq!(sb.feature_compat, 1);
    assert_eq!(sb.checksum, superblock_checksum(&bytes[..4096]));
    assert!(image.source().len().is_multiple_of(BLOCK_SIZE));
}

#[test]
fn file_data_is_plain_and_block_aligned_after_all_metadata() {
    let mut kit = Kit::new();
    let t = rich_tree(&mut kit);
    let (bytes, summary) = write(&kit, &t, &options());
    let image = ErofsImage::open(bytes.as_slice()).unwrap();
    let mut pending = vec![image.root().unwrap()];
    let mut seen = 0;
    while let Some(dir) = pending.pop() {
        for entry in image.read_dir(&dir).unwrap() {
            if entry.name == b"." || entry.name == b".." {
                continue;
            }
            let inode = image.inode(entry.nid).unwrap();
            seen += 1;
            if inode.is_dir() {
                pending.push(inode.clone());
            }
            if inode.is_file() {
                assert_eq!(inode.layout, LAYOUT_FLAT_PLAIN, "file data never inlined");
                if inode.size == 0 {
                    assert_eq!(inode.raw, NULL_ADDR);
                } else {
                    let start = u64::from(inode.raw) * BLOCK_SIZE;
                    assert!(start >= summary.metadata_bytes);
                    let mut back = vec![0u8; inode.size as usize];
                    image.read_data(&inode, 0, &mut back).unwrap();
                    assert_eq!(&bytes[start as usize..][..back.len()], back.as_slice());
                    // The rest of the last block is zero.
                    let end = start + inode.size;
                    let block_end = end.next_multiple_of(BLOCK_SIZE);
                    assert!(
                        bytes[end as usize..block_end as usize]
                            .iter()
                            .all(|&b| b == 0)
                    );
                }
            }
            if let InodeData::Inline { tail_at, tail, .. } = image.data(&inode).unwrap() {
                assert_eq!(inode.layout, LAYOUT_FLAT_INLINE);
                assert!(
                    tail_at % BLOCK_SIZE + tail <= BLOCK_SIZE,
                    "a tail crosses a block"
                );
                assert!(tail_at + tail <= summary.metadata_bytes);
            }
            // Every inode starts on a slot and never straddles a block with its body.
            assert_eq!(inode.offset % 32, 0);
            let body = inode.inode_bytes() + inode.xattr_bytes();
            if body <= BLOCK_SIZE {
                assert!(inode.offset % BLOCK_SIZE + body <= BLOCK_SIZE);
            }
        }
    }
    assert!(seen > 600);
}

#[test]
fn compact_inodes_hold_what_fits_and_extended_the_rest() {
    let mut kit = Kit::new();
    let t = rich_tree(&mut kit);
    let (bytes, _) = write(&kit, &t, &options());
    let image = ErofsImage::open(bytes.as_slice()).unwrap();
    let root = image.root().unwrap();
    let find = |name: &[u8]| {
        let entry = image
            .read_dir(&root)
            .unwrap()
            .into_iter()
            .find(|e| e.name == name)
            .unwrap();
        image.inode(entry.nid).unwrap()
    };
    // Root's, at the build time: compact.
    assert!(!root.extended);
    // Owners past 16 bits and a time of its own: extended.
    let owned = find(b"owned");
    assert!(owned.extended);
    assert_eq!((owned.uid, owned.gid), (100_000, 70_000));
    assert_eq!((owned.mtime, owned.mtime_nsec), (1_700_000_123, 456));
    let old = find(b"old");
    assert!(old.extended);
    assert_eq!(old.mtime, -86_400);
}

#[test]
fn directories_count_their_links_and_name_their_parents() {
    let mut kit = Kit::new();
    let t = rich_tree(&mut kit);
    let (bytes, _) = write(&kit, &t, &options());
    let image = ErofsImage::open(bytes.as_slice()).unwrap();
    let root = image.root().unwrap();
    let entries = image.read_dir(&root).unwrap();
    let names: Vec<&[u8]> = entries.iter().map(|e| e.name.as_slice()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "entries are in byte order");
    let dot = entries.iter().find(|e| e.name == b".").unwrap();
    let dotdot = entries.iter().find(|e| e.name == b"..").unwrap();
    assert_eq!(dot.nid, root.nid);
    assert_eq!(dotdot.nid, root.nid);
    let subdirs = entries
        .iter()
        .filter(|e| e.name != b"." && e.name != b".." && e.file_type == 2)
        .count() as u32;
    assert_eq!(root.nlink, subdirs + 2);

    let many = entries.iter().find(|e| e.name == b"many").unwrap();
    let many = image.inode(many.nid).unwrap();
    assert!(many.size > BLOCK_SIZE, "spans blocks");
    let listed = image.read_dir(&many).unwrap();
    assert_eq!(listed.len(), 600 + 3 + 2);
    assert_eq!(listed[0].name, b"+plus");
    assert_eq!(listed[1].name, b"-dash");
    assert_eq!(listed[2].name, b".");
    assert_eq!(listed[3].name, b"..");
    assert_eq!(listed[3].nid, root.nid);
    assert_eq!(many.nlink, 3);
}

#[test]
fn one_tree_writes_one_image_byte_for_byte() {
    let mut kit = Kit::new();
    let t = rich_tree(&mut kit);
    let (a, _) = write(&kit, &t, &options());
    let (b, _) = write(&kit, &t.clone(), &options());
    assert_eq!(a, b);
    let mut other = options();
    other.uuid = [1; 16];
    let (c, _) = write(&kit, &t, &other);
    assert_ne!(a, c);
}

#[test]
fn an_image_of_metadata_maps_files_by_one_chunk_from_its_devices() {
    let kit = Kit::new();
    let mut t = tree();
    put(
        &mut t,
        "a",
        node(
            NodeKind::File(FileData::Mapped {
                device: 2,
                blkaddr: 77,
                size: 10_000,
            }),
            0o644,
        ),
    );
    put(
        &mut t,
        "empty",
        node(
            NodeKind::File(FileData::Mapped {
                device: 1,
                blkaddr: 0,
                size: 0,
            }),
            0o644,
        ),
    );
    let mut opts = options();
    opts.devices = vec![
        DeviceSlot::for_layer(&[1; 16], 512),
        DeviceSlot::for_layer(&[2; 16], 1024),
    ];
    opts.build_time = 1_000;
    let (bytes, _) = write(&kit, &t, &opts);
    let image = ErofsImage::open(bytes.as_slice()).unwrap();
    let sb = image.superblock();
    assert_eq!(sb.extra_devices, 2);
    assert_eq!(sb.feature_incompat, 0x4 | 0x8);
    assert_eq!(sb.devt_slotoff, 9);
    assert_eq!(image.devices().unwrap(), opts.devices);
    assert_eq!(sb.root_nid, (1152 + 256) / 32);
    let root = image.root().unwrap();
    let entry = image
        .read_dir(&root)
        .unwrap()
        .into_iter()
        .find(|e| e.name == b"a")
        .unwrap();
    let inode = image.inode(entry.nid).unwrap();
    assert_eq!(inode.layout, LAYOUT_CHUNK_BASED);
    let InodeData::Chunks(chunks) = image.data(&inode).unwrap() else {
        panic!("not chunked");
    };
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].device, 2);
    assert_eq!(chunks[0].blkaddr, Some(77));
    assert_eq!(chunks[0].length, 10_000);
    assert_eq!(inode.raw, 0x20 | 2, "chunks of 16 KiB: 2^(12 + 2)");
    // The image itself cannot serve the data.
    let mut buf = [0u8; 4];
    assert!(image.read_data(&inode, 0, &mut buf).is_err());
}

#[test]
fn a_mapped_file_needs_its_device_in_the_table() {
    let kit = Kit::new();
    let mut t = tree();
    put(
        &mut t,
        "a",
        node(
            NodeKind::File(FileData::Mapped {
                device: 1,
                blkaddr: 0,
                size: 1,
            }),
            0o644,
        ),
    );
    let mut out = Vec::new();
    assert!(write_image(&t, &kit.store, &options(), &mut out, &kit.path("x")).is_err());
}

#[test]
fn unrepresentable_attributes_and_options_are_refused() {
    let mut kit = Kit::new();
    let mut t = tree();
    let mut f = kit.file(b"x", 0o644);
    f.meta.xattrs.insert(b"system.other".to_vec(), Vec::new());
    put(&mut t, "f", f);
    let mut out = Vec::new();
    assert!(write_image(&t, &kit.store, &options(), &mut out, &kit.path("x")).is_err());

    let t = tree();
    let mut long = options();
    long.label = vec![b'x'; 17];
    assert!(write_image(&t, &kit.store, &long, &mut out, &kit.path("x")).is_err());
    let mut pad = options();
    pad.pad_to = 1000;
    assert!(write_image(&t, &kit.store, &pad, &mut out, &kit.path("x")).is_err());
}

#[test]
fn an_empty_tree_is_a_root_alone() {
    let kit = Kit::new();
    let mut t = tree();
    t.meta_mut(t.root()).unwrap().mtime = 5;
    let (bytes, summary) = write(&kit, &t, &options());
    assert_eq!(summary.size, PAD_BYTES);
    let image = ErofsImage::open(bytes.as_slice()).unwrap();
    let root = image.root().unwrap();
    assert_eq!(root.mtime, 5);
    assert_eq!(image.read_dir(&root).unwrap().len(), 2);
    assert_eq!(root.layout, LAYOUT_FLAT_INLINE);
}

/// Needs Linux: `fsck.erofs` from erofs-utils checks the image, and as root the kernel mounts it
/// (a file-backed EROFS mount) and shows every entry as it was staged.
#[cfg(target_os = "linux")]
#[test]
fn the_kernel_and_fsck_read_the_image_as_it_was_staged() {
    let mut kit = Kit::new();
    let t = rich_tree(&mut kit);
    let (bytes, _) = write(&kit, &t, &options());
    let path = kit.path("rich.erofs");
    std::fs::write(&path, &bytes).unwrap();
    crate::testkit::kernel::check(&path, &[], &describe_tree(&t, &kit.store));
}

/// Needs Linux: the empty tree's image (a root alone) passes `fsck.erofs` and mounts.
#[cfg(target_os = "linux")]
#[test]
fn the_kernel_and_fsck_read_an_empty_image() {
    let kit = Kit::new();
    let t = tree();
    let (bytes, _) = write(&kit, &t, &options());
    let path = kit.path("empty.erofs");
    std::fs::write(&path, &bytes).unwrap();
    crate::testkit::kernel::check(&path, &[], &describe_tree(&t, &kit.store));
}
