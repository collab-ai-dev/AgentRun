use std::collections::BTreeMap;

use super::{check_metadata_image, import_layer, merge_layers};
use crate::erofs::{DeviceSlot, ErofsImage, ErofsOptions, PAD_BYTES, write_image};
use crate::testkit::{Kit, describe_image, describe_tree, dir, link, node, put, symlink, tree};
use crate::tree::{NodeKind, StagingTree};

fn options(uuid: u8, build_time: u64, devices: Vec<DeviceSlot>) -> ErofsOptions {
    ErofsOptions {
        uuid: [uuid; 16],
        label: b"ar-noinline".to_vec(),
        build_time,
        build_time_nsec: 0,
        devices,
        pad_to: PAD_BYTES,
    }
}

fn write(kit: &Kit, tree: &StagingTree, options: &ErofsOptions) -> Vec<u8> {
    let mut out = Vec::new();
    write_image(tree, &kit.store, options, &mut out, &kit.path("image")).unwrap();
    out
}

fn whiteout() -> crate::tree::Node {
    node(NodeKind::CharDevice { major: 0, minor: 0 }, 0)
}

struct Layers {
    kit: Kit,
    base: Vec<u8>,
    upper: Vec<u8>,
    expected: StagingTree,
}

/// A base, an upper layer as overlayfs lays one out, and the tree overlayfs shows over them.
fn layers() -> Layers {
    let mut kit = Kit::new();
    let mut base = tree();
    base.meta_mut(base.root()).unwrap().mtime = 1_000;
    put(&mut base, "d/a", kit.file(b"a", 0o644));
    put(&mut base, "d/b", kit.file(b"b", 0o644));
    put(&mut base, "e/x", kit.file(b"x", 0o644));
    put(&mut base, "e/y/z", kit.file(b"z", 0o644));
    put(&mut base, "f", kit.file(b"old f", 0o644));
    put(&mut base, "g/deep/z", kit.file(b"deep", 0o644));
    put(&mut base, "h1", kit.file(b"linked", 0o644));
    link(&mut base, "h2", "h1");
    put(&mut base, "keep", kit.file(b"keep", 0o600));
    put(&mut base, "s", symlink(b"/keep"));

    let mut upper = tree();
    upper.meta_mut(upper.root()).unwrap().mtime = 2_000;
    put(&mut upper, "d", dir(0o700));
    put(&mut upper, "d/a", whiteout());
    put(&mut upper, "d/c", kit.file(b"c", 0o644));
    let mut opaque = dir(0o755);
    opaque
        .meta
        .xattrs
        .insert(b"trusted.overlay.opaque".to_vec(), b"y".to_vec());
    opaque
        .meta
        .xattrs
        .insert(b"user.kept".to_vec(), b"1".to_vec());
    put(&mut upper, "e", opaque);
    put(&mut upper, "e/new", kit.file(b"new", 0o644));
    put(&mut upper, "f", kit.file(b"new f", 0o644));
    put(&mut upper, "g", kit.file(b"g is a file", 0o644));
    put(&mut upper, "h1", kit.file(b"replaced", 0o644));
    put(&mut upper, "n/m/file", kit.file(b"nested", 0o644));
    put(&mut upper, "n/gone", whiteout());

    let base_bytes = write(&kit, &base, &options(1, 0, Vec::new()));
    let upper_bytes = write(&kit, &upper, &options(2, 0, Vec::new()));

    let mut expected = tree();
    expected.meta_mut(expected.root()).unwrap().mtime = 1_000;
    put(&mut expected, "d", dir(0o700));
    put(&mut expected, "d/b", kit.file(b"b", 0o644));
    put(&mut expected, "d/c", kit.file(b"c", 0o644));
    let mut e = dir(0o755);
    e.meta.xattrs.insert(b"user.kept".to_vec(), b"1".to_vec());
    put(&mut expected, "e", e);
    put(&mut expected, "e/new", kit.file(b"new", 0o644));
    put(&mut expected, "f", kit.file(b"new f", 0o644));
    put(&mut expected, "g", kit.file(b"g is a file", 0o644));
    put(&mut expected, "h1", kit.file(b"replaced", 0o644));
    put(&mut expected, "h2", kit.file(b"linked", 0o644));
    put(&mut expected, "keep", kit.file(b"keep", 0o600));
    put(&mut expected, "n/m/file", kit.file(b"nested", 0o644));
    put(&mut expected, "s", symlink(b"/keep"));
    Layers {
        kit,
        base: base_bytes,
        upper: upper_bytes,
        expected,
    }
}

fn metadata_image(l: &Layers, mutate: impl FnOnce(&mut StagingTree, &mut ErofsOptions)) -> Vec<u8> {
    let base = ErofsImage::open(l.base.as_slice()).unwrap();
    let upper = ErofsImage::open(l.upper.as_slice()).unwrap();
    let trees = vec![
        import_layer(&base, 1).unwrap(),
        import_layer(&upper, 2).unwrap(),
    ];
    let mut merged = merge_layers(trees).unwrap();
    let mut opts = options(
        3,
        1_000,
        vec![
            DeviceSlot::for_layer(&base.superblock().uuid, u64::from(base.superblock().blocks)),
            DeviceSlot::for_layer(
                &upper.superblock().uuid,
                u64::from(upper.superblock().blocks),
            ),
        ],
    );
    mutate(&mut merged, &mut opts);
    write(&l.kit, &merged, &opts)
}

#[test]
fn the_merged_view_is_what_overlayfs_shows() {
    let l = layers();
    let bytes = metadata_image(&l, |_, _| {});
    let meta = ErofsImage::open(bytes.as_slice()).unwrap();
    let devices = [
        ErofsImage::open(l.base.as_slice()).unwrap(),
        ErofsImage::open(l.upper.as_slice()).unwrap(),
    ];
    check_metadata_image(&meta, &devices).unwrap();
    let got = describe_image(&meta, &devices);
    let want = describe_tree(&l.expected, &l.kit.store);
    assert_eq!(
        got.keys().collect::<Vec<_>>(),
        want.keys().collect::<Vec<_>>()
    );
    for (path, desc) in &want {
        assert_eq!(&got[path], desc, "{path}");
    }
}

#[test]
fn files_map_from_the_layer_that_holds_them() {
    let l = layers();
    let base = ErofsImage::open(l.base.as_slice()).unwrap();
    let upper = ErofsImage::open(l.upper.as_slice()).unwrap();
    let merged = merge_layers(vec![
        import_layer(&base, 1).unwrap(),
        import_layer(&upper, 2).unwrap(),
    ])
    .unwrap();
    let device_of = |path: &str| {
        let id = merged.find(path.as_bytes(), false).unwrap().unwrap();
        match merged.node(id).unwrap().kind {
            NodeKind::File(crate::tree::FileData::Mapped { device, .. }) => device,
            ref other => panic!("{other:?}"),
        }
    };
    assert_eq!(device_of("d/b"), 1);
    assert_eq!(device_of("d/c"), 2);
    assert_eq!(device_of("h2"), 1);
    assert_eq!(device_of("h1"), 2);
    assert_eq!(device_of("keep"), 1);
}

#[test]
fn hard_links_of_a_layer_stay_linked() {
    let l = layers();
    let base = ErofsImage::open(l.base.as_slice()).unwrap();
    let imported = import_layer(&base, 1).unwrap();
    let h1 = imported.find(b"h1", false).unwrap().unwrap();
    assert_eq!(imported.find(b"h2", false).unwrap(), Some(h1));
    assert_eq!(imported.node(h1).unwrap().links(), 2);
}

#[test]
fn a_device_table_out_of_order_is_refused() {
    let l = layers();
    let bytes = metadata_image(&l, |_, opts| opts.devices.reverse());
    let meta = ErofsImage::open(bytes.as_slice()).unwrap();
    let devices = [
        ErofsImage::open(l.base.as_slice()).unwrap(),
        ErofsImage::open(l.upper.as_slice()).unwrap(),
    ];
    let error = check_metadata_image(&meta, &devices).unwrap_err();
    assert!(error.to_string().contains("UUID"), "{error}");
}

#[test]
fn a_device_that_does_not_span_its_layer_is_refused() {
    let l = layers();
    let bytes = metadata_image(&l, |_, opts| opts.devices[1].blocks += 1);
    let meta = ErofsImage::open(bytes.as_slice()).unwrap();
    let devices = [
        ErofsImage::open(l.base.as_slice()).unwrap(),
        ErofsImage::open(l.upper.as_slice()).unwrap(),
    ];
    let error = check_metadata_image(&meta, &devices).unwrap_err();
    assert!(error.to_string().contains("spans"), "{error}");
}

#[test]
fn a_root_or_build_time_that_is_not_the_bases_is_refused() {
    let l = layers();
    let devices = [
        ErofsImage::open(l.base.as_slice()).unwrap(),
        ErofsImage::open(l.upper.as_slice()).unwrap(),
    ];
    let bytes = metadata_image(&l, |tree, _| {
        tree.meta_mut(tree.root()).unwrap().mode = 0o700;
    });
    let meta = ErofsImage::open(bytes.as_slice()).unwrap();
    assert!(check_metadata_image(&meta, &devices).is_err());

    let bytes = metadata_image(&l, |_, opts| opts.build_time = 5);
    let meta = ErofsImage::open(bytes.as_slice()).unwrap();
    let error = check_metadata_image(&meta, &devices).unwrap_err();
    assert!(error.to_string().contains("build time") || error.to_string().contains("root"));
}

#[test]
fn file_data_held_by_the_image_of_metadata_is_refused() {
    let mut l = layers();
    let stray = l.kit.file(b"stray", 0o644);
    let bytes = metadata_image(&l, |tree, _| {
        put(tree, "stray", stray);
    });
    let meta = ErofsImage::open(bytes.as_slice()).unwrap();
    let devices = [
        ErofsImage::open(l.base.as_slice()).unwrap(),
        ErofsImage::open(l.upper.as_slice()).unwrap(),
    ];
    let error = check_metadata_image(&meta, &devices).unwrap_err();
    assert!(
        error.to_string().contains("file data of its own"),
        "{error}"
    );
}

#[test]
fn a_chunk_past_its_layer_is_refused() {
    let l = layers();
    let bytes = metadata_image(&l, |tree, _| {
        put(
            tree,
            "far",
            node(
                NodeKind::File(crate::tree::FileData::Mapped {
                    device: 1,
                    blkaddr: 1 << 20,
                    size: 10,
                }),
                0o644,
            ),
        );
    });
    let meta = ErofsImage::open(bytes.as_slice()).unwrap();
    let devices = [
        ErofsImage::open(l.base.as_slice()).unwrap(),
        ErofsImage::open(l.upper.as_slice()).unwrap(),
    ];
    let error = check_metadata_image(&meta, &devices).unwrap_err();
    assert!(error.to_string().contains("past device"), "{error}");
}

#[test]
fn an_image_of_metadata_needs_two_to_four_layers() {
    let l = layers();
    let bytes = metadata_image(&l, |_, _| {});
    let meta = ErofsImage::open(bytes.as_slice()).unwrap();
    let one = [ErofsImage::open(l.base.as_slice()).unwrap()];
    assert!(check_metadata_image(&meta, &one).is_err());
    assert!(merge_layers(Vec::new()).is_err());
}

#[test]
fn a_merge_of_one_layer_drops_its_whiteouts_and_overlay_attributes() {
    let mut t = tree();
    put(&mut t, "w", whiteout());
    let mut d = dir(0o755);
    d.meta.xattrs = BTreeMap::from([
        (b"trusted.overlay.redirect".to_vec(), b"/x".to_vec()),
        (b"user.a".to_vec(), b"b".to_vec()),
    ]);
    put(&mut t, "d", d);
    let merged = merge_layers(vec![t]).unwrap();
    assert!(merged.find(b"w", false).unwrap().is_none());
    let d = merged.find(b"d", false).unwrap().unwrap();
    assert_eq!(
        merged
            .node(d)
            .unwrap()
            .meta
            .xattrs
            .keys()
            .collect::<Vec<_>>(),
        [&b"user.a".to_vec()]
    );
}

/// Needs Linux: `fsck.erofs` checks the image of metadata with its two layers as devices, and as
/// root the kernel mounts it over them and shows the merged view overlayfs would.
#[cfg(target_os = "linux")]
#[test]
fn the_kernel_mounts_the_image_of_metadata_over_its_layers() {
    let l = layers();
    let bytes = metadata_image(&l, |_, _| {});
    let (meta, base, upper) = (
        l.kit.path("meta.erofs"),
        l.kit.path("base.erofs"),
        l.kit.path("upper.erofs"),
    );
    std::fs::write(&meta, &bytes).unwrap();
    std::fs::write(&base, &l.base).unwrap();
    std::fs::write(&upper, &l.upper).unwrap();
    // Each layer is an image of its own too.
    crate::testkit::kernel::fsck(&base, &[]);
    crate::testkit::kernel::fsck(&upper, &[]);
    // The reader's view of the merged image is the expected tree (the test above); the
    // kernel's, the files' data read from the layers through the device table, must be too.
    let want = describe_tree(&l.expected, &l.kit.store);
    crate::testkit::kernel::check(&meta, &[&base, &upper], &want);
}
