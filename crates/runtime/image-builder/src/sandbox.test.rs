#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use tar::EntryType;

use super::{SandboxLayer, SandboxLayerBounds};
use crate::apply::apply_overlay_layer;
use crate::content::ContentStore;
use crate::erofs::{ErofsImage, write_image};
use crate::ext4read::tests::TinyExt4;
use crate::ext4read::{Ext4Reader, ROOT_INO};
use crate::recipe::{ImageRole, Recipe};
use crate::testkit::{Kit, dir, put, tree};
use crate::tree::{NodeKind, StagingTree};

/// The version's one layer: `/keep`, `/old/{a,b}`, `/bin/tool` and `/moved/{x}`.
fn version(kit: &mut Kit) -> Vec<u8> {
    let mut lower = tree();
    let keep = kit.file(b"kept", 0o644);
    put(&mut lower, "keep", keep);
    put(&mut lower, "old", dir(0o755));
    let a = kit.file(b"a", 0o644);
    put(&mut lower, "old/a", a);
    let b = kit.file(b"b", 0o644);
    put(&mut lower, "old/b", b);
    put(&mut lower, "bin", dir(0o755));
    let tool = kit.file(b"#!/bin/sh\necho version\n", 0o755);
    put(&mut lower, "bin/tool", tool);
    put(&mut lower, "moved", dir(0o755));
    let x = kit.file(b"x", 0o644);
    put(&mut lower, "moved/x", x);
    let options =
        Recipe::new("sha256:version", ImageRole::Layer(1), &[]).erofs_options(0, Vec::new());
    let mut bytes = Vec::new();
    write_image(&lower, &kit.store, &options, &mut bytes, &kit.path("lower")).unwrap();
    bytes
}

fn trusted(name: &[u8], value: &[u8]) -> (u8, Vec<u8>, Vec<u8>) {
    (4, name.to_vec(), value.to_vec())
}

/// A sandbox's disk over the version: a new file, a whiteout of `/keep`, `/old` made opaque
/// with one new entry, `/bin/tool` chmodded (a metadata copy), `/renamed` a redirect of
/// `/moved`, a hard link, and a direct subtree.
fn sandbox_disk() -> Vec<u8> {
    let mut disk = TinyExt4::new(0o755);
    let upper = disk.add(ROOT_INO, b"upper", TinyExt4::dir(0o755, Vec::new()));
    disk.add(ROOT_INO, b"work", TinyExt4::dir(0o700, Vec::new()));
    let direct = disk.add(ROOT_INO, b"direct", TinyExt4::dir(0o755, Vec::new()));
    let workspace = disk.add(direct, b"workspace", TinyExt4::dir(0o755, Vec::new()));
    disk.add(
        workspace,
        b"notes",
        TinyExt4::file(b"direct data", Vec::new()),
    );
    let new = disk.add(upper, b"new", TinyExt4::file(b"fresh", Vec::new()));
    disk.link(upper, b"new-again", new, 1);
    disk.add(upper, b"keep", TinyExt4::whiteout());
    let old = disk.add(
        upper,
        b"old",
        TinyExt4::dir(0o755, vec![trusted(b"overlay.opaque", b"y")]),
    );
    disk.add(old, b"c", TinyExt4::file(b"c", Vec::new()));
    let bin = disk.add(upper, b"bin", TinyExt4::dir(0o755, Vec::new()));
    let mut tool = TinyExt4::file(b"", vec![trusted(b"overlay.metacopy", b"")]);
    tool.mode = crate::tree::S_IFREG | 0o700;
    disk.add(bin, b"tool", tool);
    disk.add(
        upper,
        b"renamed",
        TinyExt4::dir(0o755, vec![trusted(b"overlay.redirect", b"/moved")]),
    );
    let mut bytes = disk.build();
    // Mark `new` as linked twice.
    let reader = Ext4Reader::open(bytes.clone()).unwrap();
    let ino = reader.inode(new).unwrap().ino;
    let at = 2 * 4096 + (ino as usize - 1) * 256 + 0x1A;
    bytes[at..at + 2].copy_from_slice(&2u16.to_le_bytes());
    bytes
}

/// A tar stream as `(path, kind, data, xattr names)`.
fn entries(stream: &[u8]) -> BTreeMap<String, (EntryType, Vec<u8>, Vec<String>)> {
    let mut archive = tar::Archive::new(stream);
    let mut out = BTreeMap::new();
    for entry in archive.entries().unwrap() {
        let mut entry = entry.unwrap();
        let path = String::from_utf8_lossy(&entry.path_bytes())
            .trim_end_matches('/')
            .to_owned();
        let kind = entry.header().entry_type();
        let mut names = Vec::new();
        if let Some(extensions) = entry.pax_extensions().unwrap() {
            for extension in extensions {
                let extension = extension.unwrap();
                names.push(String::from_utf8_lossy(extension.key_bytes()).into_owned());
            }
        }
        let data = if kind == EntryType::Link {
            entry.link_name_bytes().unwrap().into_owned()
        } else {
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut data).unwrap();
            data
        };
        out.insert(path, (kind, data, names));
    }
    out
}

#[test]
fn a_sandboxs_change_encodes_as_overlayfs_resolves_it() {
    let mut kit = Kit::new();
    let lower = ErofsImage::open(version(&mut kit)).unwrap();
    let disk = Ext4Reader::open(sandbox_disk()).unwrap();
    let mut layer = Vec::new();
    let mut direct = Vec::new();
    let stats = SandboxLayer::default()
        .encode(&disk, &[lower], &mut layer, &mut direct)
        .unwrap();
    assert_eq!(
        (stats.whiteouts, stats.opaque_dirs, stats.metacopies),
        (1, 2, 1)
    );
    let layer = entries(&layer);
    // A new file and its second name, linked to the first.
    assert_eq!(layer["new"].1, b"fresh");
    assert_eq!(layer["new-again"].0, EntryType::Link);
    assert_eq!(layer["new-again"].1, b"new");
    // A whiteout is a 0/0 character device.
    assert_eq!(layer["keep"].0, EntryType::Char);
    // An opaque directory keeps its marker; its own entry is there.
    assert!(
        layer["old"]
            .2
            .iter()
            .any(|n| n == "SCHILY.xattr.trusted.overlay.opaque")
    );
    assert_eq!(layer["old/c"].1, b"c");
    assert!(!layer.contains_key("old/a"));
    // A metadata copy carries the version's data with the upper's attributes, and no
    // overlay attribute.
    assert_eq!(layer["bin/tool"].1, b"#!/bin/sh\necho version\n");
    assert!(layer["bin/tool"].2.is_empty());
    // A redirected directory is whole and opaque.
    assert_eq!(layer["renamed/x"].1, b"x");
    assert!(
        layer["renamed"]
            .2
            .iter()
            .any(|n| n == "SCHILY.xattr.trusted.overlay.opaque")
    );
    // The second stream: upper and work empty, the direct subtrees whole.
    let direct = entries(&direct);
    assert_eq!(
        direct.keys().cloned().collect::<Vec<_>>(),
        [
            "direct",
            "direct/workspace",
            "direct/workspace/notes",
            "upper",
            "work"
        ]
    );
    assert_eq!(direct["direct/workspace/notes"].1, b"direct data");
}

#[test]
fn the_layer_stream_builds_an_overlay_layer_with_its_whiteouts_and_markers() {
    let mut kit = Kit::new();
    let lower = ErofsImage::open(version(&mut kit)).unwrap();
    let disk = Ext4Reader::open(sandbox_disk()).unwrap();
    let mut layer = Vec::new();
    let mut direct = Vec::new();
    SandboxLayer::default()
        .encode(&disk, &[lower], &mut layer, &mut direct)
        .unwrap();
    let mut built = StagingTree::new(crate::tree::Metadata::with_mode(0o755));
    let mut store = ContentStore::create(&kit.path("built")).unwrap();
    apply_overlay_layer(&mut built, &mut store, &mut layer.as_slice()).unwrap();
    let keep = built.find(b"keep", false).unwrap().unwrap();
    assert!(built.node(keep).unwrap().kind.is_whiteout());
    let old = built.find(b"old", false).unwrap().unwrap();
    assert_eq!(
        built
            .node(old)
            .unwrap()
            .meta
            .xattrs
            .get(&b"trusted.overlay.opaque"[..]),
        Some(&b"y".to_vec())
    );
    assert!(matches!(
        built
            .node(built.find(b"bin/tool", false).unwrap().unwrap())
            .unwrap()
            .kind,
        NodeKind::File(_)
    ));
}

#[test]
fn a_disk_with_no_upper_is_no_overlay_root_and_bounds_hold() {
    let mut kit = Kit::new();
    let bytes = version(&mut kit);
    let flat = Ext4Reader::open(TinyExt4::new(0o755).build()).unwrap();
    let mut sink = Vec::new();
    let mut other = Vec::new();
    assert!(
        SandboxLayer::default()
            .encode(
                &flat,
                &[ErofsImage::open(bytes.clone()).unwrap()],
                &mut sink,
                &mut other
            )
            .is_err()
    );
    let disk = Ext4Reader::open(sandbox_disk()).unwrap();
    let tight = SandboxLayer {
        bounds: SandboxLayerBounds {
            entries: 3,
            ..SandboxLayerBounds::default()
        },
    };
    let mut sink = Vec::new();
    let mut other = Vec::new();
    assert!(
        tight
            .encode(
                &disk,
                &[ErofsImage::open(bytes).unwrap()],
                &mut sink,
                &mut other
            )
            .is_err()
    );
}

/// A version whose `/lib/one`, `/lib/two`, `/etc/three` and `/deep/x/four` are one file.
fn linked_version(kit: &mut Kit) -> Vec<u8> {
    let mut lower = tree();
    put(&mut lower, "lib", dir(0o755));
    let one = kit.file(b"original", 0o644);
    put(&mut lower, "lib/one", one);
    crate::testkit::link(&mut lower, "lib/two", "lib/one");
    put(&mut lower, "etc", dir(0o755));
    crate::testkit::link(&mut lower, "etc/three", "lib/one");
    put(&mut lower, "deep", dir(0o711));
    put(&mut lower, "deep/x", dir(0o750));
    crate::testkit::link(&mut lower, "deep/x/four", "lib/one");
    let options =
        Recipe::new("sha256:linked", ImageRole::Layer(1), &[]).erofs_options(0, Vec::new());
    let mut bytes = Vec::new();
    write_image(
        &lower,
        &kit.store,
        &options,
        &mut bytes,
        &kit.path("linked"),
    )
    .unwrap();
    bytes
}

#[test]
fn a_copied_up_file_takes_each_other_name_the_guest_still_sees() {
    let mut kit = Kit::new();
    let lower = ErofsImage::open(linked_version(&mut kit)).unwrap();
    let mut disk = TinyExt4::new(0o755);
    let upper = disk.add(ROOT_INO, b"upper", TinyExt4::dir(0o755, Vec::new()));
    disk.add(ROOT_INO, b"work", TinyExt4::dir(0o700, Vec::new()));
    let lib = disk.add(upper, b"lib", TinyExt4::dir(0o755, Vec::new()));
    disk.add(
        lib,
        b"one",
        TinyExt4::file(b"changed", vec![trusted(b"overlay.origin", b"\x00\xfb")]),
    );
    let etc = disk.add(upper, b"etc", TinyExt4::dir(0o755, Vec::new()));
    disk.add(etc, b"three", TinyExt4::whiteout());
    let disk = Ext4Reader::open(disk.build()).unwrap();
    let mut layer = Vec::new();
    let mut direct = Vec::new();
    SandboxLayer::default()
        .encode(&disk, &[lower], &mut layer, &mut direct)
        .unwrap();
    let layer = entries(&layer);
    assert_eq!(layer["lib/one"].1, b"changed");
    // A name the guest sees is linked to the copy; one the guest removed stays removed.
    assert_eq!(layer["lib/two"].0, EntryType::Link);
    assert_eq!(layer["lib/two"].1, b"lib/one");
    assert_eq!(layer["etc/three"].0, EntryType::Char);
    // A name under directories the upper never named takes them with the version's modes.
    assert_eq!(layer["deep/x/four"].0, EntryType::Link);
    assert_eq!(layer["deep/x/four"].1, b"lib/one");
    assert_eq!(layer["deep"].0, EntryType::Directory);
    assert_eq!(layer["deep/x"].0, EntryType::Directory);
}

#[test]
fn a_file_written_anew_over_a_linked_name_links_nothing() {
    let mut kit = Kit::new();
    let lower = ErofsImage::open(linked_version(&mut kit)).unwrap();
    let mut disk = TinyExt4::new(0o755);
    let upper = disk.add(ROOT_INO, b"upper", TinyExt4::dir(0o755, Vec::new()));
    disk.add(ROOT_INO, b"work", TinyExt4::dir(0o700, Vec::new()));
    let lib = disk.add(upper, b"lib", TinyExt4::dir(0o755, Vec::new()));
    // No origin: the guest removed the name and made a new file under it.
    disk.add(lib, b"one", TinyExt4::file(b"new file", Vec::new()));
    let disk = Ext4Reader::open(disk.build()).unwrap();
    let mut layer = Vec::new();
    let mut direct = Vec::new();
    SandboxLayer::default()
        .encode(&disk, &[lower], &mut layer, &mut direct)
        .unwrap();
    let layer = entries(&layer);
    assert_eq!(layer["lib/one"].1, b"new file");
    assert!(!layer.contains_key("lib/two"));
    assert!(!layer.contains_key("deep"));
}
