#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read as _, Write as _};

use super::tar_of_zip;

/// One entry a test archive holds: its name, its Unix mode (none for another host), its
/// bytes and whether they are deflated.
struct Spec<'a> {
    name: &'a str,
    mode: Option<u32>,
    data: &'a [u8],
    deflate: bool,
}

/// A zip archive of `entries`, as an archiver writes one.
fn zip(entries: &[Spec<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for entry in entries {
        let stored = if entry.deflate {
            let mut encoder =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(entry.data).unwrap();
            encoder.finish().unwrap()
        } else {
            entry.data.to_vec()
        };
        let mut crc = flate2::Crc::new();
        crc.update(entry.data);
        let method: u16 = if entry.deflate { 8 } else { 0 };
        let local = u32::try_from(out.len()).unwrap();
        let sizes = |buf: &mut Vec<u8>| {
            buf.extend_from_slice(&crc.sum().to_le_bytes());
            buf.extend_from_slice(&u32::try_from(stored.len()).unwrap().to_le_bytes());
            buf.extend_from_slice(&u32::try_from(entry.data.len()).unwrap().to_le_bytes());
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&[20, 0, 0, 0]);
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        sizes(&mut out);
        out.extend_from_slice(&u16::try_from(entry.name.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(entry.name.as_bytes());
        out.extend_from_slice(&stored);

        let host: u16 = if entry.mode.is_some() { 3 << 8 } else { 0 };
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&(host | 20).to_le_bytes());
        central.extend_from_slice(&[20, 0, 0, 0]);
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&[0; 4]);
        sizes(&mut central);
        central.extend_from_slice(&u16::try_from(entry.name.len()).unwrap().to_le_bytes());
        central.extend_from_slice(&[0; 8]);
        central.extend_from_slice(&(entry.mode.unwrap_or(0) << 16).to_le_bytes());
        central.extend_from_slice(&local.to_le_bytes());
        central.extend_from_slice(entry.name.as_bytes());
    }
    let offset = u32::try_from(out.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&u32::try_from(central.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

/// One entry of a tar stream: name, type, mode, link target and contents.
type Listed = (String, tar::EntryType, u32, Option<String>, Vec<u8>);

/// The tar stream's entries.
fn listed(stream: &[u8]) -> Vec<Listed> {
    let mut archive = tar::Archive::new(stream);
    archive
        .entries()
        .unwrap()
        .map(|entry| {
            let mut entry = entry.unwrap();
            let header = entry.header().clone();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (
                entry.path().unwrap().to_string_lossy().into_owned(),
                header.entry_type(),
                header.mode().unwrap(),
                entry
                    .link_name()
                    .unwrap()
                    .map(|target| target.to_string_lossy().into_owned()),
                data,
            )
        })
        .collect()
}

#[test]
fn a_zip_archive_becomes_one_tar_stream_keeping_unix_modes_and_links() {
    let text = b"#!/bin/sh\necho hello\n".repeat(20);
    let archive = zip(&[
        Spec {
            name: "bin/",
            mode: Some(0o040_755),
            data: b"",
            deflate: false,
        },
        Spec {
            name: "bin/tool",
            mode: Some(0o100_755),
            data: &text,
            deflate: true,
        },
        Spec {
            name: "bin/alias",
            mode: Some(0o120_777),
            data: b"tool",
            deflate: false,
        },
        Spec {
            name: "README",
            mode: None,
            data: b"plain",
            deflate: false,
        },
        Spec {
            name: "notes/",
            mode: None,
            data: b"",
            deflate: false,
        },
    ]);
    let entries = listed(&tar_of_zip(&archive, 1 << 20).unwrap());
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[0].0, "bin");
    assert_eq!(entries[0].1, tar::EntryType::Directory);
    assert_eq!(entries[0].2, 0o755);
    assert_eq!(entries[1].0, "bin/tool");
    assert_eq!(entries[1].2, 0o755);
    assert_eq!(entries[1].4, text);
    assert_eq!(entries[2].1, tar::EntryType::Symlink);
    assert_eq!(entries[2].3.as_deref(), Some("tool"));
    // Another host's entries: a file of mode 0644, a directory of mode 0755.
    assert_eq!(
        (entries[3].2, entries[3].4.as_slice()),
        (0o644, &b"plain"[..])
    );
    assert_eq!(
        (entries[4].1, entries[4].2),
        (tar::EntryType::Directory, 0o755)
    );
}

#[test]
fn a_torn_hostile_or_oversized_archive_is_refused() {
    let good = zip(&[Spec {
        name: "a",
        mode: None,
        data: &[7; 4096],
        deflate: true,
    }]);
    assert!(tar_of_zip(&good, 1 << 20).is_ok());
    // Past its bound; truncated; no archive; a corrupted byte of a stored entry.
    assert!(tar_of_zip(&good, 100).is_err());
    assert!(tar_of_zip(&good[..good.len() - 30], 1 << 20).is_err());
    assert!(tar_of_zip(b"not a zip at all, not even close", 1 << 20).is_err());
    let mut stored = zip(&[Spec {
        name: "a",
        mode: None,
        data: b"payload",
        deflate: false,
    }]);
    stored[31] ^= 0xff;
    assert!(tar_of_zip(&stored, 1 << 20).is_err());
    for name in ["../escape", "/absolute", "a//b"] {
        let hostile = zip(&[Spec {
            name,
            mode: None,
            data: b"x",
            deflate: false,
        }]);
        assert!(tar_of_zip(&hostile, 1 << 20).is_err(), "{name}");
    }
    // A Unix device node is no entry of an image.
    let device = zip(&[Spec {
        name: "dev",
        mode: Some(0o020_644),
        data: b"",
        deflate: false,
    }]);
    assert!(tar_of_zip(&device, 1 << 20).is_err());
}
