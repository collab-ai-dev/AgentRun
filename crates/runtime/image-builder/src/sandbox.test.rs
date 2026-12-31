#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use proptest::prelude::*;
use tar::EntryType;

use super::{SandboxLayer, SandboxLayerBounds, SandboxLayerStats};
use crate::apply::apply_overlay_layer;
use crate::content::ContentStore;
use crate::erofs::{DeviceSlot, ErofsImage, import_layer, merge_layers, write_image};
use crate::error::Result;
use crate::ext4read::tests::{BLOCK, Entry, TABLE, TinyExt4, inode_at, put32};
use crate::ext4read::{Ext4Reader, ROOT_INO};
use crate::mounted::MountedVersion;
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

/// The version of the one layer `image`.
fn only(image: Vec<u8>) -> MountedVersion<Vec<u8>> {
    MountedVersion::open(image, Vec::new()).unwrap()
}

fn trusted(name: &[u8], value: &[u8]) -> (u8, Vec<u8>, Vec<u8>) {
    (4, name.to_vec(), value.to_vec())
}

/// A metadata copy of a file of `len` bytes: overlayfs gives it that size and no data.
fn metacopy(len: usize) -> Entry {
    TinyExt4::file(&vec![0; len], vec![trusted(b"overlay.metacopy", b"")])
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
    let mut tool = metacopy(b"#!/bin/sh\necho version\n".len());
    tool.mode = crate::tree::S_IFREG | 0o700;
    disk.add(bin, b"tool", tool);
    disk.add(
        upper,
        b"renamed",
        TinyExt4::dir(0o755, vec![trusted(b"overlay.redirect", b"/moved")]),
    );
    disk.build()
}

/// A sandbox's disk over [`linked_version`]: `/lib` moved and changed under its new name, one of its
/// file's names gone, and the file in the index.
fn moved_disk(version: &MountedVersion<Vec<u8>>) -> Vec<u8> {
    let mut disk = TinyExt4::new(0o755);
    let upper = disk.add(ROOT_INO, b"upper", plain());
    let work = disk.add(ROOT_INO, b"work", plain());
    let index = disk.add(work, b"index", plain());
    let name = handle(version, b"lib/one");
    disk.add(index, &name, TinyExt4::file(b"changed", Vec::new()));
    disk.add(upper, b"lib", TinyExt4::whiteout());
    let moved = disk.add(upper, b"moved", redirect(b"/lib"));
    disk.add(moved, b"one", TinyExt4::whiteout());
    let deep = disk.add(upper, b"deep", plain());
    disk.add(deep, b"y", redirect(b"x"));
    disk.build()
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
    let lower = only(version(&mut kit));
    let disk = Ext4Reader::open(sandbox_disk()).unwrap();
    let mut layer = Vec::new();
    let mut direct = Vec::new();
    let stats = SandboxLayer::default()
        .encode(&disk, &lower, &mut layer, &mut direct)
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
    let lower = only(version(&mut kit));
    let disk = Ext4Reader::open(sandbox_disk()).unwrap();
    let mut layer = Vec::new();
    let mut direct = Vec::new();
    SandboxLayer::default()
        .encode(&disk, &lower, &mut layer, &mut direct)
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
            .encode(&flat, &only(bytes.clone()), &mut sink, &mut other)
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
            .encode(&disk, &only(bytes), &mut sink, &mut other)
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

/// The change to `version` that a disk holds, as `entries` reads it. `change` makes the disk: it takes
/// `upper/` and `work/index/`.
fn changed(
    version: &MountedVersion<Vec<u8>>,
    change: impl FnOnce(&mut TinyExt4, u32, u32),
) -> BTreeMap<String, (EntryType, Vec<u8>, Vec<String>)> {
    let mut disk = TinyExt4::new(0o755).with_room(64);
    let upper = disk.add(ROOT_INO, b"upper", TinyExt4::dir(0o755, Vec::new()));
    let work = disk.add(ROOT_INO, b"work", TinyExt4::dir(0o700, Vec::new()));
    let index = disk.add(work, b"index", TinyExt4::dir(0o700, Vec::new()));
    change(&mut disk, upper, index);
    let disk = Ext4Reader::open(disk.build()).unwrap();
    let (mut layer, mut direct) = (Vec::new(), Vec::new());
    SandboxLayer::default()
        .encode(&disk, version, &mut layer, &mut direct)
        .unwrap();
    entries(&layer)
}

/// The name in `work/index/` of the guest's copy of the version's file at `path`.
fn handle(version: &MountedVersion<Vec<u8>>, path: &[u8]) -> Vec<u8> {
    let nid = version.at(path).unwrap().unwrap().nid;
    let mut handle = vec![0, 0xfb, 33, 0, 0x81];
    handle.extend_from_slice(&[7; 16]);
    for word in [(nid >> 32) as u32, nid as u32, 0] {
        handle.extend_from_slice(&word.to_le_bytes());
    }
    hex::encode(handle).into_bytes()
}

fn is_link(entry: &(EntryType, Vec<u8>, Vec<String>), to: &str) -> bool {
    entry.0 == EntryType::Link && entry.1 == to.as_bytes()
}

fn redirect(to: &[u8]) -> Entry {
    TinyExt4::dir(0o755, vec![trusted(b"overlay.redirect", to)])
}

fn plain() -> Entry {
    TinyExt4::dir(0o755, Vec::new())
}

#[test]
fn a_changed_file_takes_each_other_name_the_guest_still_sees() {
    let mut kit = Kit::new();
    let version = only(linked_version(&mut kit));
    let layer = changed(&version, |disk, upper, index| {
        let lib = disk.add(upper, b"lib", plain());
        let one = disk.add(lib, b"one", TinyExt4::file(b"changed", Vec::new()));
        disk.link(index, &handle(&version, b"lib/one"), one, 1);
        let etc = disk.add(upper, b"etc", plain());
        disk.add(etc, b"three", TinyExt4::whiteout());
    });
    assert_eq!(layer["lib/one"].1, b"changed");
    // A name the guest sees is linked to the copy; one the guest removed stays removed.
    assert!(is_link(&layer["lib/two"], "lib/one"));
    assert_eq!(layer["etc/three"].0, EntryType::Char);
    // A name under directories the upper never named takes them with the version's modes.
    assert!(is_link(&layer["deep/x/four"], "lib/one"));
    assert_eq!(layer["deep"].0, EntryType::Directory);
    assert_eq!(layer["deep/x"].0, EntryType::Directory);
}

#[test]
fn a_changed_file_keeps_its_other_names_when_its_own_goes() {
    let mut kit = Kit::new();
    let version = only(linked_version(&mut kit));
    // Written through `/lib/one`, which then took another name.
    let layer = changed(&version, |disk, upper, index| {
        let lib = disk.add(upper, b"lib", plain());
        disk.add(lib, b"one", TinyExt4::whiteout());
        let new = disk.add(upper, b"new", TinyExt4::file(b"changed", Vec::new()));
        disk.link(index, &handle(&version, b"lib/one"), new, 1);
    });
    assert_eq!(layer["new"].1, b"changed");
    assert_eq!(layer["lib/one"].0, EntryType::Char);
    for other in ["lib/two", "etc/three", "deep/x/four"] {
        assert!(is_link(&layer[other], "new"), "{other}");
    }
    // Written through `/lib/one`, which was then removed: only the index has it.
    let layer = changed(&version, |disk, upper, index| {
        let lib = disk.add(upper, b"lib", plain());
        disk.add(lib, b"one", TinyExt4::whiteout());
        let name = handle(&version, b"lib/one");
        disk.add(index, &name, TinyExt4::file(b"changed", Vec::new()));
        // What is no handle of a file of the version names nothing.
        disk.add(index, b"#1f", TinyExt4::file(b"temporary", Vec::new()));
        disk.add(index, b"00fb", TinyExt4::file(b"short", Vec::new()));
    });
    let written: Vec<&String> = (layer.iter())
        .filter(|(_, entry)| entry.1 == b"changed")
        .map(|(path, _)| path)
        .collect();
    let [first] = written[..] else {
        panic!("written at {written:?}");
    };
    let linked = layer.values().filter(|entry| is_link(entry, first)).count();
    assert_eq!(linked, 2);
    // Its data still the version's, its mode the guest's.
    let layer = changed(&version, |disk, upper, index| {
        let lib = disk.add(upper, b"lib", plain());
        disk.add(lib, b"one", TinyExt4::whiteout());
        disk.add(
            index,
            &handle(&version, b"lib/one"),
            metacopy(b"original".len()),
        );
    });
    assert!(layer.values().any(|entry| entry.1 == b"original"));
}

/// A version of two layers and the image of metadata over them. `/app` holds `bin/{run,stop}`,
/// `lib/{a,b}`, `lib/deep/{c,d}` and `notes`, of which `lib/b` and `lib/deep/d` are of the second
/// layer; `/app/bin/run` and `/usr/run` are one file, and so are `/app/x`, `/app/lib/y`.
fn layered_version(kit: &mut Kit) -> MountedVersion<Vec<u8>> {
    let mut base = tree();
    for path in ["app", "app/bin", "app/lib", "app/lib/deep", "usr"] {
        put(&mut base, path, dir(0o755));
    }
    for (path, data) in [
        ("app/bin/run", &b"run"[..]),
        ("app/bin/stop", b"stop"),
        ("app/lib/a", b"a"),
        ("app/lib/deep/c", b"c"),
        ("app/notes", b"notes"),
        ("app/x", b"x"),
    ] {
        let file = kit.file(data, 0o644);
        put(&mut base, path, file);
    }
    crate::testkit::link(&mut base, "usr/run", "app/bin/run");
    crate::testkit::link(&mut base, "app/lib/y", "app/x");
    let mut upper = tree();
    for path in ["app", "app/lib", "app/lib/deep"] {
        put(&mut upper, path, dir(0o755));
    }
    for (path, data) in [("app/lib/b", &b"b"[..]), ("app/lib/deep/d", b"d")] {
        let file = kit.file(data, 0o644);
        put(&mut upper, path, file);
    }
    let write = |tree: &StagingTree, role, devices| {
        let options = Recipe::new("sha256:layered", role, &[]).erofs_options(0, devices);
        let mut bytes = Vec::new();
        write_image(tree, &kit.store, &options, &mut bytes, &kit.path("image")).unwrap();
        bytes
    };
    let layers = [
        write(&base, ImageRole::Layer(1), Vec::new()),
        write(&upper, ImageRole::Layer(2), Vec::new()),
    ];
    let images = layers
        .each_ref()
        .map(|bytes| ErofsImage::open(&bytes[..]).unwrap());
    let trees = vec![
        import_layer(&images[0], 1).unwrap(),
        import_layer(&images[1], 2).unwrap(),
    ];
    let slots = images.each_ref().map(|image| {
        let sb = image.superblock();
        DeviceSlot::for_layer(&sb.uuid, u64::from(sb.blocks))
    });
    let merged = merge_layers(trees).unwrap();
    let metadata = write(&merged, ImageRole::Metadata, slots.to_vec());
    assert!(MountedVersion::open(metadata.clone(), Vec::new()).is_err());
    MountedVersion::open(metadata, layers.to_vec()).unwrap()
}

#[test]
fn a_directory_that_moved_is_whole_wherever_the_guest_changed_it() {
    let mut kit = Kit::new();
    let version = layered_version(&mut kit);
    let layer = changed(&version, |disk, upper, _| {
        // `/app` is `/srv`: a file made in `lib/deep`, `lib/a` with another mode, `bin` renamed in
        // its place, and the file of two names under it unchanged.
        disk.add(upper, b"app", TinyExt4::whiteout());
        let srv = disk.add(upper, b"srv", redirect(b"/app"));
        let lib = disk.add(srv, b"lib", plain());
        let mut mode = metacopy(b"a".len());
        mode.mode = crate::tree::S_IFREG | 0o600;
        disk.add(lib, b"a", mode);
        let deep = disk.add(lib, b"deep", plain());
        disk.add(deep, b"new", TinyExt4::file(b"new", Vec::new()));
        disk.add(deep, b"c", TinyExt4::whiteout());
        disk.add(srv, b"bin", TinyExt4::whiteout());
        let programs = disk.add(srv, b"programs", redirect(b"bin"));
        let mut stopped = metacopy(b"stop".len());
        stopped.xattrs.push(trusted(b"overlay.redirect", b"stop"));
        disk.add(programs, b"halt", stopped);
        disk.add(programs, b"stop", TinyExt4::whiteout());
    });
    let data = |path: &str| String::from_utf8_lossy(&layer[path].1).into_owned();
    let of = [
        ("srv/lib/a", "a"),
        ("srv/lib/b", "b"),
        ("srv/lib/deep/d", "d"),
        ("srv/lib/deep/new", "new"),
        ("srv/notes", "notes"),
        ("srv/programs/halt", "stop"),
        ("srv/programs/run", "run"),
    ];
    for (path, want) in of {
        assert_eq!(data(path), want, "{path}");
    }
    assert_eq!(layer["srv/lib/deep/c"].0, EntryType::Char);
    // One file still: in the directory that moved, and where the version has it.
    assert!(is_link(&layer["usr/run"], "srv/programs/run"));
    let pair = [&layer["srv/x"], &layer["srv/lib/y"]];
    assert!(
        pair[0].1 == b"x" && is_link(pair[1], "srv/x")
            || pair[1].1 == b"x" && is_link(pair[0], "srv/lib/y")
    );
    // Only the directory the guest moved hides what stood at its place.
    let is_opaque = |path: &str| layer[path].2.iter().any(|name| name.ends_with(".opaque"));
    assert!(is_opaque("srv") && is_opaque("srv/programs"));
    assert!(!is_opaque("srv/lib") && !is_opaque("srv/lib/deep"));
    let names = ["a", "b", "deep", "deep/c", "deep/d", "deep/new", "y"];
    let under: Vec<&str> = (layer.keys())
        .filter_map(|path| path.strip_prefix("srv/lib/"))
        .collect();
    assert_eq!(under, names);
}

#[test]
fn a_file_changed_in_a_directory_that_moved_is_changed_at_its_other_name() {
    let mut kit = Kit::new();
    let version = layered_version(&mut kit);
    let layer = changed(&version, |disk, upper, index| {
        // `/usr/run` written, then `/app/bin` moved: the name in it shows the change.
        let usr = disk.add(upper, b"usr", plain());
        let run = disk.add(usr, b"run", TinyExt4::file(b"changed", Vec::new()));
        disk.link(index, &handle(&version, b"usr/run"), run, 1);
        let app = disk.add(upper, b"app", plain());
        disk.add(app, b"bin", TinyExt4::whiteout());
        disk.add(upper, b"a-moved", redirect(b"/app/bin"));
    });
    assert_eq!(layer["usr/run"].1, b"changed");
    assert!(is_link(&layer["a-moved/run"], "usr/run"));
    assert_eq!(layer["a-moved/stop"].1, b"stop");
}

#[test]
fn a_directory_made_anew_shows_nothing_of_the_version() {
    let mut kit = Kit::new();
    let version = layered_version(&mut kit);
    let layer = changed(&version, |disk, upper, _| {
        let opaque = TinyExt4::dir(0o755, vec![trusted(b"overlay.opaque", b"y")]);
        let app = disk.add(upper, b"app", opaque);
        disk.add(app, b"lib", plain());
        // A directory of the version moved into the one made anew.
        disk.add(app, b"old", redirect(b"/app/lib/deep"));
    });
    let paths: Vec<&str> = layer.keys().map(String::as_str).collect();
    assert_eq!(
        paths,
        ["app", "app/lib", "app/old", "app/old/c", "app/old/d"]
    );
}

#[test]
fn a_link_and_a_pipe_of_two_names_stay_one_file_each() {
    let mut kit = Kit::new();
    let version = only(version(&mut kit));
    let layer = changed(&version, |disk, upper, _| {
        let link = disk.add(upper, b"to", TinyExt4::fast_link(b"keep"));
        disk.link(upper, b"to-too", link, 7);
    });
    assert_eq!(layer["to"].0, EntryType::Symlink);
    assert!(is_link(&layer["to-too"], "to"));
}

#[test]
fn a_file_written_anew_over_a_linked_name_links_nothing() {
    let mut kit = Kit::new();
    let lower = only(linked_version(&mut kit));
    let mut disk = TinyExt4::new(0o755);
    let upper = disk.add(ROOT_INO, b"upper", TinyExt4::dir(0o755, Vec::new()));
    disk.add(ROOT_INO, b"work", TinyExt4::dir(0o700, Vec::new()));
    let lib = disk.add(upper, b"lib", TinyExt4::dir(0o755, Vec::new()));
    // Not in the index: the guest removed the name and made a new file under it.
    disk.add(lib, b"one", TinyExt4::file(b"new file", Vec::new()));
    let disk = Ext4Reader::open(disk.build()).unwrap();
    let mut layer = Vec::new();
    let mut direct = Vec::new();
    SandboxLayer::default()
        .encode(&disk, &lower, &mut layer, &mut direct)
        .unwrap();
    let layer = entries(&layer);
    assert_eq!(layer["lib/one"].1, b"new file");
    assert!(!layer.contains_key("lib/two"));
    assert!(!layer.contains_key("deep"));
}

/// Encodes `disk` over the version `lower`; answers the change's stream too.
fn encode(disk: Vec<u8>, lower: &[u8]) -> Result<(SandboxLayerStats, Vec<u8>, Vec<u8>)> {
    let disk = Ext4Reader::open(disk)?;
    let (mut layer, mut direct) = (Vec::new(), Vec::new());
    let stats =
        SandboxLayer::default().encode(&disk, &only(lower.to_vec()), &mut layer, &mut direct)?;
    Ok((stats, layer, direct))
}

/// A sandbox's disk with room for `inodes` inodes, and its `upper/` and `direct/`.
fn empty_disk(inodes: u32) -> (TinyExt4, u32, u32) {
    let mut disk = TinyExt4::new(0o755).with_room(inodes);
    let upper = disk.add(ROOT_INO, b"upper", TinyExt4::dir(0o755, Vec::new()));
    disk.add(ROOT_INO, b"work", TinyExt4::dir(0o700, Vec::new()));
    let direct = disk.add(ROOT_INO, b"direct", TinyExt4::dir(0o755, Vec::new()));
    (disk, upper, direct)
}

#[test]
fn a_metadata_copy_of_another_size_than_the_file_it_copies_is_refused() {
    let mut kit = Kit::new();
    let lower = version(&mut kit);
    let size = b"#!/bin/sh\necho version\n".len();
    let disk = |len: usize| {
        let mut disk = TinyExt4::new(0o755);
        let upper = disk.add(ROOT_INO, b"upper", TinyExt4::dir(0o755, Vec::new()));
        disk.add(ROOT_INO, b"work", TinyExt4::dir(0o700, Vec::new()));
        let bin = disk.add(upper, b"bin", TinyExt4::dir(0o755, Vec::new()));
        disk.add(bin, b"tool", metacopy(len));
        disk.build()
    };
    assert!(encode(disk(size), &lower).is_ok());
    let refused = encode(disk(size + 1), &lower).unwrap_err().to_string();
    assert!(refused.contains("bin/tool"), "{refused}");
}

#[test]
fn a_directory_of_two_names_is_refused_in_either_tree() {
    let lower = version(&mut Kit::new());
    for is_upper in [true, false] {
        let (mut disk, upper, direct) = empty_disk(32);
        let top = if is_upper { upper } else { direct };
        let inner = disk.add(top, b"inner", TinyExt4::dir(0o755, Vec::new()));
        // A loop: each level of the walk would find the next.
        disk.link(inner, b"back", top, 2);
        assert!(encode(disk.build(), &lower).is_err());

        let (mut disk, upper, direct) = empty_disk(32);
        let top = if is_upper { upper } else { direct };
        let once = disk.add(top, b"once", TinyExt4::dir(0o755, Vec::new()));
        disk.link(top, b"twice", once, 2);
        assert!(encode(disk.build(), &lower).is_err());
    }
}

#[test]
fn a_file_larger_than_its_disk_is_refused_before_a_byte_of_it_is_written() {
    let lower = version(&mut Kit::new());
    for size in [1 << 40, u64::MAX, u64::MAX - 6] {
        for is_upper in [true, false] {
            let (mut disk, upper, direct) = empty_disk(32);
            let top = if is_upper { upper } else { direct };
            disk.add(top, b"a", TinyExt4::file(b"seven b", Vec::new()));
            let huge = disk.add(top, b"huge", TinyExt4::file(b"x", Vec::new()));
            let mut bytes = disk.build();
            put32(&mut bytes, inode_at(huge) + 0x4, size as u32);
            put32(&mut bytes, inode_at(huge) + 0x6C, (size >> 32) as u32);
            assert!(encode(bytes, &lower).is_err());
        }
    }
}

#[test]
fn files_that_share_their_blocks_are_refused() {
    let lower = version(&mut Kit::new());
    let (mut disk, upper, _) = empty_disk(64);
    let data = vec![1u8; 30 * BLOCK];
    let one = disk.add(upper, b"one", TinyExt4::file(&data, Vec::new()));
    let copies: Vec<u32> = (0..12)
        .map(|i| {
            disk.add(
                upper,
                format!("{i}").as_bytes(),
                TinyExt4::file(b"x", Vec::new()),
            )
        })
        .collect();
    let mut bytes = disk.build();
    assert!(encode(bytes.clone(), &lower).is_ok());
    let map = bytes[inode_at(one) + 0x28..inode_at(one) + 0x64].to_vec();
    for copy in copies {
        let at = inode_at(copy) + 0x28;
        bytes[at..at + 60].copy_from_slice(&map);
    }
    assert!(encode(bytes, &lower).is_err());
}

#[test]
fn a_tree_as_deep_as_a_path_reaches_is_encoded_and_a_deeper_one_refused() {
    let lower = version(&mut Kit::new());
    // Two bytes for each level: a path of 4,096 bytes ends at the 2,048th.
    for (levels, fits) in [(1_900, true), (2_100, false)] {
        let (mut disk, upper, direct) = empty_disk(4_400);
        for mut top in [upper, direct] {
            for _ in 0..levels {
                top = disk.add(top, b"d", TinyExt4::dir(0o755, Vec::new()));
            }
        }
        match encode(disk.build(), &lower) {
            Ok((stats, _, _)) => {
                assert!(fits);
                assert_eq!(stats.layer_entries, levels);
                assert_eq!(stats.direct_entries, levels + 3);
            }
            Err(error) => assert!(!fits, "{error:?}"),
        }
    }
}

#[test]
fn a_socket_is_left_out_and_counted_and_an_acl_keeps_its_meaning() {
    let lower = version(&mut Kit::new());
    let (mut disk, upper, direct) = empty_disk(32);
    let socket = || Entry {
        mode: crate::tree::S_IFSOCK | 0o755,
        ..TinyExt4::whiteout()
    };
    disk.add(upper, b"one.sock", socket());
    disk.add(direct, b"two.sock", socket());
    // user::rw-, group::r--, other::r-- as ext4 stores it.
    let acl = [1, 0, 0, 0, 1, 0, 6, 0, 4, 0, 4, 0, 0x20, 0, 4, 0];
    let file = TinyExt4::file(b"x", vec![(2, Vec::new(), acl.to_vec())]);
    disk.add(upper, b"file", file);
    let (stats, layer, _) = encode(disk.build(), &lower).unwrap();
    assert_eq!((stats.sockets, stats.layer_entries), (2, 1));
    let mut archive = tar::Archive::new(layer.as_slice());
    let mut entry = archive.entries().unwrap().next().unwrap().unwrap();
    let extensions = entry.pax_extensions().unwrap().unwrap();
    let acl = extensions
        .map(|extension| extension.unwrap())
        .find(|extension| extension.key() == Ok("SCHILY.xattr.system.posix_acl_access"))
        .unwrap();
    let none = 0xffu8;
    let shown = [
        [2, 0, 0, 0].as_slice(),
        &[1, 0, 6, 0, none, none, none, none],
        &[4, 0, 4, 0, none, none, none, none],
        &[0x20, 0, 4, 0, none, none, none, none],
    ]
    .concat();
    assert_eq!(acl.value_bytes(), shown);
}

#[test]
fn a_name_under_a_directory_the_guest_replaced_is_no_longer_the_version_s() {
    let mut kit = Kit::new();
    let version = only(linked_version(&mut kit));
    let layer = changed(&version, |disk, upper, index| {
        let lib = disk.add(upper, b"lib", plain());
        let one = disk.add(lib, b"one", TinyExt4::file(b"changed", Vec::new()));
        disk.link(index, &handle(&version, b"lib/one"), one, 1);
        // `/etc` is a file now, and `/deep` was made anew: neither shows the version's names.
        disk.add(upper, b"etc", TinyExt4::file(b"no directory", Vec::new()));
        let opaque = vec![trusted(b"overlay.opaque", b"y")];
        disk.add(upper, b"deep", TinyExt4::dir(0o755, opaque));
    });
    assert!(is_link(&layer["lib/two"], "lib/one"));
    assert!(!layer.contains_key("etc/three"));
    assert!(!layer.contains_key("deep/x"));
    assert!(!layer.contains_key("deep/x/four"));
}

proptest! {
    #[test]
    fn a_damaged_disk_encodes_within_its_size_or_is_refused(
        damage in proptest::collection::vec((0..14 * BLOCK, any::<u8>()), 1..8),
    ) {
        let mut bytes = sandbox_disk();
        for (at, byte) in damage {
            // The inode table and the directories, which lie after it.
            let at = TABLE * BLOCK + at;
            bytes[at] = byte;
        }
        let size = bytes.len();
        if let Ok((_, layer, direct)) = encode(bytes, &version(&mut Kit::new())) {
            // The headers of 32 inodes and what the version adds are far under the slack.
            prop_assert!(layer.len() <= size + (1 << 20) && direct.len() <= size + (1 << 20));
        }
    }

    #[test]
    fn a_damaged_disk_of_moved_directories_encodes_within_its_size_or_is_refused(
        damage in proptest::collection::vec((0..14 * BLOCK, any::<u8>()), 1..8),
    ) {
        let lower = linked_version(&mut Kit::new());
        let mut bytes = moved_disk(&only(lower.clone()));
        for (at, byte) in damage {
            bytes[TABLE * BLOCK + at] = byte;
        }
        let size = bytes.len();
        if let Ok((_, layer, direct)) = encode(bytes, &lower) {
            prop_assert!(layer.len() <= size + (1 << 20) && direct.len() <= size + (1 << 20));
        }
    }
}

#[test]
fn a_time_before_1970_is_one_signed_number() {
    for (sec, nsec, text) in [
        (-2, 250_000_000, "-1.750000000"),
        (-1, 250_000_000, "-0.750000000"),
        (-5, 0, "-5.000000000"),
        (0, 1, "0.000000001"),
        (1_700_000_000, 5, "1700000000.000000005"),
    ] {
        assert_eq!(super::pax_time(sec, nsec), text);
    }
}
