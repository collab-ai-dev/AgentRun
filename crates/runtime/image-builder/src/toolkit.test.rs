#![allow(clippy::unwrap_used, clippy::expect_used)]

use tar::{EntryType, Header};

use super::{ToolkitBounds, ToolkitImage, ToolkitOwner, filter_toolkit, names};
use crate::erofs::{ErofsImage, FileSource};

const OWNER: ToolkitOwner = ToolkitOwner {
    uid: 1000,
    gid: 1000,
};

/// A tar stream of `(path, kind, mode, data or link target)`.
fn source(entries: &[(&str, EntryType, u32, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, kind, mode, data) in entries {
        let mut header = Header::new_gnu();
        header.set_entry_type(*kind);
        header.set_mode(*mode);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(1);
        match kind {
            EntryType::Symlink | EntryType::Link => {
                header.set_size(0);
                builder
                    .append_link(&mut header, path, std::str::from_utf8(data).unwrap())
                    .unwrap();
            }
            _ => {
                header.set_size(data.len() as u64);
                // Raw names: the builder would refuse `..` and absolute paths itself.
                let name = header.as_old_mut();
                name.name[..path.len()].copy_from_slice(path.as_bytes());
                header.set_cksum();
                builder.append(&header, *data).unwrap();
            }
        }
    }
    builder.into_inner().unwrap()
}

fn filter(stream: &[u8]) -> crate::error::Result<Vec<u8>> {
    let mut out = Vec::new();
    filter_toolkit(&mut &stream[..], &mut out, OWNER, &ToolkitBounds::default())?;
    Ok(out)
}

#[test]
fn the_filter_makes_parents_clears_setuid_and_writes_the_owner() {
    let stream = source(&[
        ("bin/tool", EntryType::Regular, 0o4755, b"#!/bin/sh\n"),
        ("bin/alias", EntryType::Link, 0o755, b"bin/tool"),
        ("lib/link", EntryType::Symlink, 0o777, b"../bin/tool"),
    ]);
    let out = filter(&stream).unwrap();
    assert_eq!(
        names(&out),
        ["bin/", "bin/tool", "bin/alias", "lib/", "lib/link"]
    );
    let mut archive = tar::Archive::new(&out[..]);
    for entry in archive.entries().unwrap() {
        let entry = entry.unwrap();
        let header = entry.header();
        assert_eq!(header.uid().unwrap(), 1000);
        assert_eq!(header.gid().unwrap(), 1000);
        assert_eq!(
            header.mode().unwrap() & 0o6000,
            0,
            "setuid and setgid are cleared"
        );
        if header.entry_type() == EntryType::Directory {
            assert_eq!(header.mode().unwrap(), 0o755);
        }
    }
}

#[test]
fn the_filter_refuses_what_could_escape_or_collide() {
    for (case, stream) in [
        (
            "an absolute path",
            source(&[("/etc/x", EntryType::Regular, 0o644, b"x")]),
        ),
        (
            "a .. component",
            source(&[("a/../../x", EntryType::Regular, 0o644, b"x")]),
        ),
        (
            "a device node",
            source(&[("dev/null", EntryType::Char, 0o644, b"")]),
        ),
        (
            "a hard link to a name not written before",
            source(&[("a", EntryType::Link, 0o644, b"b")]),
        ),
        (
            "a path two entries name",
            source(&[
                ("a", EntryType::Regular, 0o644, b"1"),
                ("a", EntryType::Regular, 0o644, b"2"),
            ]),
        ),
        (
            "an entry below a file",
            source(&[
                ("a", EntryType::Regular, 0o644, b"1"),
                ("a/b", EntryType::Regular, 0o644, b"2"),
            ]),
        ),
        (
            "a whiteout's name",
            source(&[(".wh.x", EntryType::Regular, 0o644, b"")]),
        ),
    ] {
        assert!(filter(&stream).is_err(), "{case} is refused");
    }
}

#[test]
fn the_filter_stops_at_its_bounds() {
    let stream = source(&[
        ("a", EntryType::Regular, 0o644, b"1"),
        ("b", EntryType::Regular, 0o644, b"2"),
    ]);
    let mut out = Vec::new();
    let few = ToolkitBounds {
        entries: 1,
        ..ToolkitBounds::default()
    };
    assert!(filter_toolkit(&mut &stream[..], &mut out, OWNER, &few).is_err());
    let small = ToolkitBounds {
        source_bytes: 512,
        ..ToolkitBounds::default()
    };
    let mut out = Vec::new();
    assert!(filter_toolkit(&mut &stream[..], &mut out, OWNER, &small).is_err());
}

#[test]
fn a_build_again_makes_the_same_bytes_and_a_checked_profile() {
    let stream = source(&[
        (
            "bin/tool",
            EntryType::Regular,
            0o755,
            b"#!/bin/sh\necho hi\n",
        ),
        ("share/readme", EntryType::Regular, 0o644, b"hello"),
    ]);
    let build = ToolkitImage {
        operation: [7; 16],
        owner: OWNER,
        bounds: ToolkitBounds::default(),
    };
    let first_dir = tempfile::tempdir().unwrap();
    let second_dir = tempfile::tempdir().unwrap();
    let first = build
        .build(
            &mut &stream[..],
            first_dir.path(),
            &first_dir.path().join("image"),
        )
        .unwrap();
    let second = build
        .build(
            &mut &stream[..],
            second_dir.path(),
            &second_dir.path().join("image"),
        )
        .unwrap();
    assert_eq!(first.digest, second.digest);
    assert_eq!(first.uuid, build.uuid());
    assert_eq!(first.size_bytes % 4096, 0);
    let image = ErofsImage::open(FileSource::open(&first.path).unwrap()).unwrap();
    assert_eq!(image.superblock().uuid, build.uuid());
    // Another operation is another image.
    let other = ToolkitImage {
        operation: [8; 16],
        ..build
    };
    assert_ne!(other.uuid(), build.uuid());
    // An image past its bound is refused.
    let tiny = ToolkitImage {
        bounds: ToolkitBounds {
            image_bytes: 4096,
            ..ToolkitBounds::default()
        },
        ..build
    };
    let dir = tempfile::tempdir().unwrap();
    assert!(
        tiny.build(&mut &stream[..], dir.path(), &dir.path().join("image"))
            .is_err()
    );
}
