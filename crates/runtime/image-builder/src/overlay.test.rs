use super::{DirectSubtree, OverlayBuild, OverlayRoot, prepare_direct};
use crate::base::ExplicitBase;
use crate::erofs::{ErofsImage, FileSource, check_metadata_image};
use crate::recipe::{ImageRole, Recipe};
use crate::testkit::{Kit, describe_image, describe_tree, put, symlink, tree};
use crate::tree::{Metadata, StagingTree};

#[test]
fn direct_subtrees_parse_with_and_without_owners() {
    assert_eq!(
        DirectSubtree::parse("/home/user").unwrap(),
        DirectSubtree {
            path: "/home/user".into(),
            owner: None
        }
    );
    assert_eq!(
        DirectSubtree::parse("/workspace:1000:1001:2775")
            .unwrap()
            .owner,
        Some((1000, 1001, 0o2775))
    );
    for bad in [
        "workspace",
        "/tmp/x",
        "/a/../b",
        "/a:1:2",
        "/a:x:1:755",
        "/a:1:1:9",
        "/a:1:1:17777",
        "/a b",
    ] {
        assert!(DirectSubtree::parse(bad).is_err(), "{bad}");
    }
}

fn image(kit: &mut Kit) -> StagingTree {
    let mut t = tree();
    let mut user = crate::testkit::dir(0o750);
    user.meta.uid = 1000;
    user.meta.gid = 1000;
    user.meta.mtime = 1_234;
    put(&mut t, "home/user", user);
    put(&mut t, "home/user/.bashrc", kit.file(b"rc", 0o644));
    put(&mut t, "home/user/notes/a", kit.file(b"a", 0o644));
    put(&mut t, "etc/os-release", kit.file(b"ID=test", 0o644));
    put(&mut t, "linked", symlink(b"/home"));
    put(&mut t, "file", kit.file(b"f", 0o644));
    t
}

#[test]
fn prepare_direct_makes_mount_points_and_takes_the_images_attributes() {
    let mut kit = Kit::new();
    let mut t = image(&mut kit);
    let direct = [
        DirectSubtree::parse("/workspace:1000:1000:2770").unwrap(),
        DirectSubtree::parse("/home/user").unwrap(),
        DirectSubtree::parse("/var/lib/data").unwrap(),
    ];
    let prepared = prepare_direct(&mut t, &direct).unwrap();
    let paths: Vec<&str> = prepared.iter().map(|(p, _, _)| p.as_str()).collect();
    assert_eq!(paths, ["/home/user", "/var/lib/data", "/workspace"]);
    let (_, user, hidden) = &prepared[0];
    assert_eq!(
        (user.uid, user.gid, user.mode, user.mtime),
        (1000, 1000, 0o750, 1_234)
    );
    assert_eq!(*hidden, 3, ".bashrc, notes, notes/a");
    assert_eq!(prepared[1].1, Metadata::with_mode(0o755));
    assert_eq!(prepared[1].2, 0);
    let workspace = &prepared[2].1;
    assert_eq!((workspace.uid, workspace.mode), (1000, 0o2770));
    // The mount points are directories of the image now.
    for path in ["workspace", "var/lib/data"] {
        let id = t.find(path.as_bytes(), false).unwrap().unwrap();
        assert!(t.node(id).unwrap().kind.is_dir(), "{path}");
    }
}

#[test]
fn a_mount_point_through_a_link_or_at_a_file_is_refused() {
    let mut kit = Kit::new();
    let mut t = image(&mut kit);
    let error =
        prepare_direct(&mut t, &[DirectSubtree::parse("/linked/user").unwrap()]).unwrap_err();
    assert!(error.to_string().contains("symbolic link"), "{error}");
    let error = prepare_direct(&mut t, &[DirectSubtree::parse("/file").unwrap()]).unwrap_err();
    assert!(error.to_string().contains("not a directory"), "{error}");
    let nested = [
        DirectSubtree::parse("/a").unwrap(),
        DirectSubtree::parse("/a/b").unwrap(),
    ];
    assert!(prepare_direct(&mut t, &nested).is_err());
}

fn layer_bytes(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

#[test]
fn an_image_without_a_base_is_one_layer() {
    let mut kit = Kit::new();
    let mut t = image(&mut kit);
    let direct = prepare_direct(&mut t, &[DirectSubtree::parse("/home/user").unwrap()]).unwrap();
    let direct: Vec<_> = direct.into_iter().map(|(p, m, _)| (p, m)).collect();
    let out = kit.path("out");
    std::fs::create_dir(&out).unwrap();
    let built = OverlayRoot::build_lowers(
        &OverlayBuild {
            input: "sha256:image".into(),
            tree: &t,
            base: None,
            direct: &direct,
            size: 1 << 30,
            store: &kit.store,
        },
        &out,
    )
    .unwrap();
    assert_eq!(built.layers.len(), 1);
    assert!(built.metadata.is_none());
    let layer = &built.layers[0];
    assert_eq!(layer.path, out.join("lower.erofs"));
    assert_eq!(layer.role, ImageRole::Layer(1));
    assert_eq!(
        layer.uuid,
        Recipe::new(
            "sha256:image",
            ImageRole::Layer(1),
            &["/home/user".to_owned()]
        )
        .uuid()
    );
    assert!(matches!(
        layer.profile,
        agentrun_artifact_format::FilesystemProfile::Erofs {
            inline_data: false,
            extra_devices: 0,
            ..
        }
    ));
    let image = ErofsImage::open(FileSource::open(&layer.path).unwrap()).unwrap();
    assert_eq!(
        describe_image::<_, FileSource>(&image, &[]),
        describe_tree(&t, &kit.store)
    );
    // The writable disk: the image root's attributes, the direct subtree's own.
    assert_eq!(built.upper.size, 1 << 30);
    assert_eq!(built.upper.root, t.node(t.root()).unwrap().meta);
    assert_eq!(built.upper.direct, direct);
}

struct Based {
    kit: Kit,
    base: ExplicitBase,
}

fn based() -> Based {
    let mut kit = Kit::new();
    let mut base_tree = image(&mut kit);
    base_tree.meta_mut(base_tree.root()).unwrap().mtime = 777;
    Based {
        base: ExplicitBase {
            identity: "sha256:base".into(),
            diff_ids: vec![[1; 32]],
            tree: base_tree,
        },
        kit,
    }
}

fn build_over_base(
    b: &Based,
    tree: &StagingTree,
    input: &str,
    out_name: &str,
) -> (std::path::PathBuf, super::OverlayOutput) {
    let out = b.kit.path(out_name);
    std::fs::create_dir(&out).unwrap();
    let built = OverlayRoot::build_lowers(
        &OverlayBuild {
            input: input.into(),
            tree,
            base: Some(&b.base),
            direct: &[],
            size: 1 << 30,
            store: &b.kit.store,
        },
        &out,
    )
    .unwrap();
    (out, built)
}

#[test]
fn over_a_base_the_image_is_the_bases_layer_its_own_and_an_image_of_metadata() {
    let mut b = based();
    let mut merged = b.base.tree.clone();
    put(
        &mut merged,
        "etc/os-release",
        b.kit.file(b"ID=child", 0o644),
    );
    put(&mut merged, "opt/app/run", b.kit.file(b"#!/bin/sh", 0o755));
    let home = merged.find(b"home/user", false).unwrap().unwrap();
    merged.detach(home, b"notes").unwrap();
    let (out, built) = build_over_base(&b, &merged, "sha256:child", "out");
    assert_eq!(built.layers.len(), 2);
    assert_eq!(built.layers[0].path, out.join("lower.erofs"));
    assert_eq!(built.layers[1].path, out.join("layer-2.erofs"));
    let metadata = built.metadata.as_ref().unwrap();
    assert_eq!(metadata.path, out.join("metadata.erofs"));
    assert!(matches!(
        metadata.profile,
        agentrun_artifact_format::FilesystemProfile::Erofs {
            inline_data: false,
            extra_devices: 2,
            ..
        }
    ));

    let layers = [
        ErofsImage::open(FileSource::open(&built.layers[0].path).unwrap()).unwrap(),
        ErofsImage::open(FileSource::open(&built.layers[1].path).unwrap()).unwrap(),
    ];
    let meta = ErofsImage::open(FileSource::open(&metadata.path).unwrap()).unwrap();
    check_metadata_image(&meta, &layers).unwrap();
    // The merged view is the image's tree, its root the base's.
    let mut want = describe_tree(&merged, &b.kit.store);
    want.get_mut("").unwrap().mtime = 777;
    let got = describe_image(&meta, &layers);
    assert_eq!(got, want);
    // The base's layer is the base alone.
    let base_layer = ErofsImage::open(FileSource::open(&built.layers[0].path).unwrap()).unwrap();
    assert_eq!(
        describe_image::<_, FileSource>(&base_layer, &[]),
        describe_tree(&b.base.tree, &b.kit.store)
    );
}

#[test]
fn every_image_on_one_base_shares_layer_one_byte_for_byte() {
    let mut b = based();
    let mut first = b.base.tree.clone();
    put(&mut first, "one", b.kit.file(b"1", 0o644));
    let mut second = b.base.tree.clone();
    put(&mut second, "two", b.kit.file(b"2", 0o644));
    let (_, a) = build_over_base(&b, &first, "sha256:first", "a");
    let (_, c) = build_over_base(&b, &second, "sha256:second", "c");
    assert_eq!(
        layer_bytes(&a.layers[0].path),
        layer_bytes(&c.layers[0].path)
    );
    assert_ne!(
        layer_bytes(&a.layers[1].path),
        layer_bytes(&c.layers[1].path)
    );
    // One input builds one image byte for byte.
    let (_, again) = build_over_base(&b, &first, "sha256:first", "again");
    assert_eq!(
        layer_bytes(&a.metadata.as_ref().unwrap().path),
        layer_bytes(&again.metadata.as_ref().unwrap().path)
    );
}

#[test]
fn an_image_that_changes_nothing_of_its_base_is_the_base_alone() {
    let b = based();
    let same = b.base.tree.clone();
    let (out, built) = build_over_base(&b, &same, "sha256:same", "out");
    assert_eq!(built.layers.len(), 1);
    assert!(built.metadata.is_none());
    assert!(!out.join("layer-2.erofs").exists());
}

#[test]
fn a_disk_size_that_is_not_whole_blocks_is_refused() {
    let mut kit = Kit::new();
    let t = image(&mut kit);
    let out = kit.path("out");
    std::fs::create_dir(&out).unwrap();
    let error = OverlayRoot::build_lowers(
        &OverlayBuild {
            input: "sha256:x".into(),
            tree: &t,
            base: None,
            direct: &[],
            size: (1 << 30) + 1,
            store: &kit.store,
        },
        &out,
    )
    .unwrap_err();
    assert!(error.to_string().contains("4,096"), "{error}");
    assert!(!out.join("lower.erofs").exists());
}
