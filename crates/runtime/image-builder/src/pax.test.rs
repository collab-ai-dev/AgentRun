use proptest::prelude::*;

use super::*;

/// What the tar reader answers of an entry, with the attributes taken out before it.
#[derive(Debug, PartialEq)]
struct Seen {
    path: Vec<u8>,
    link: Option<Vec<u8>>,
    data: Vec<u8>,
    attributes: Vec<Record>,
}

fn read(stream: &[u8]) -> io::Result<Vec<Seen>> {
    let attributes = Attributes::default();
    let mut archive = tar::Archive::new(PaxReader::new(stream, attributes.clone()));
    let mut seen = Vec::new();
    for entry in archive.entries()? {
        let mut entry = entry?;
        let attributes = attributes.take();
        let mut data = Vec::new();
        (&mut entry).take(1 << 20).read_to_end(&mut data)?;
        seen.push(Seen {
            path: entry.path_bytes().into_owned(),
            link: entry.link_name_bytes().map(|link| link.into_owned()),
            data,
            attributes,
        });
    }
    Ok(seen)
}

fn raw(out: &mut Vec<u8>, kind: EntryType, name: &str, data: &[u8]) {
    let mut header = Header::new_ustar();
    header.set_entry_type(kind);
    header.set_path(name).unwrap();
    header.set_mode(0o644);
    header.set_size(data.len() as u64);
    header.set_cksum();
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(BLOCK), 0);
}

fn extended(out: &mut Vec<u8>, records: &[(&[u8], &[u8])]) {
    let mut data = Vec::new();
    for (key, value) in records {
        put_record(&mut data, key, value);
    }
    raw(out, EntryType::XHeader, "pax", &data);
}

#[test]
fn an_attribute_may_hold_any_byte() {
    // The second value holds what reads as a record of its own.
    let values: [&[u8]; 3] = [b"\n", b"a\n14 path=other\nb", &[0, 10, 255, 10, 10]];
    let mut stream = Vec::new();
    extended(
        &mut stream,
        &[
            (b"SCHILY.xattr.user.a", values[0]),
            (b"mtime", b"5.25"),
            (b"SCHILY.xattr.user.b", values[1]),
            (b"LIBARCHIVE.xattr.user.c", values[2]),
        ],
    );
    raw(&mut stream, EntryType::Regular, "file", b"data");
    raw(&mut stream, EntryType::Regular, "plain", b"");
    stream.resize(stream.len() + 2 * BLOCK, 0);

    let seen = read(&stream).unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].path, b"file");
    assert_eq!(seen[0].data, b"data");
    let taken: Vec<&[u8]> = seen[0].attributes.iter().map(|(_, v)| &v[..]).collect();
    assert_eq!(taken, values);
    assert_eq!(seen[1].path, b"plain");
    assert!(seen[1].attributes.is_empty());
}

#[test]
fn a_path_and_a_target_may_hold_a_newline() {
    let mut stream = Vec::new();
    extended(
        &mut stream,
        &[
            (b"path", b"two\nlines"),
            (b"linkpath", b"to\nhere"),
            (b"comment", b"a\nb"),
        ],
    );
    raw(&mut stream, EntryType::Symlink, "short", b"");
    let seen = read(&stream).unwrap();
    assert_eq!(seen[0].path, b"two\nlines");
    assert_eq!(seen[0].link.as_deref(), Some(&b"to\nhere"[..]));
}

#[test]
fn a_stated_size_is_the_entrys() {
    // The header says 0 and the record 700: the next header stands after the 700 bytes.
    let mut stream = Vec::new();
    extended(
        &mut stream,
        &[(b"size", b"700"), (b"SCHILY.xattr.user.a", b"1")],
    );
    let mut data = Vec::new();
    raw(&mut data, EntryType::Regular, "sized", &[7; 700]);
    let mut header = Header::from_byte_slice(&data[..BLOCK]).clone();
    header.set_size(0);
    header.set_cksum();
    data[..BLOCK].copy_from_slice(header.as_bytes());
    stream.extend_from_slice(&data);
    raw(&mut stream, EntryType::Regular, "next", b"n");

    let seen = read(&stream).unwrap();
    assert_eq!(seen[0].data, [7; 700]);
    assert_eq!(seen[0].attributes.len(), 1);
    assert_eq!(
        (&seen[1].path[..], &seen[1].data[..]),
        (&b"next"[..], &b"n"[..])
    );
}

#[test]
fn records_that_lie_of_their_length_are_refused() {
    for data in [
        &b"9 a=b\n"[..],
        b"5 a=b\n",
        b"6 a=bc",
        b"6 a.b\n",
        b"x a=b\n",
        b"0 a=b\n",
        b"99999999999999999999999 a=b\n",
        b"6 a=b\n\0\0x",
    ] {
        let mut stream = Vec::new();
        raw(&mut stream, EntryType::XHeader, "pax", data);
        raw(&mut stream, EntryType::Regular, "file", b"");
        assert!(read(&stream).is_err(), "{}", String::from_utf8_lossy(data));
    }
    assert_eq!(
        records(b"6 a=b\n\0\0").unwrap(),
        [(b"a".to_vec(), b"b".to_vec())]
    );

    let mut twice = Vec::new();
    extended(&mut twice, &[(b"mtime", b"1")]);
    extended(&mut twice, &[(b"mtime", b"2")]);
    raw(&mut twice, EntryType::Regular, "file", b"");
    assert!(read(&twice).is_err());

    // The size is refused before a byte of it is read.
    let mut header = Header::new_ustar();
    header.set_entry_type(EntryType::XHeader);
    header.set_size(MAX_RECORDS + 1);
    header.set_cksum();
    assert!(read(header.as_bytes()).is_err());
}

#[test]
fn a_file_with_holes_keeps_its_map() {
    // Six pieces: four in the header, two in the extension of the map after it.
    let pieces = 6u64;
    let mut header = Header::new_gnu();
    header.set_entry_type(EntryType::GNUSparse);
    header.set_path("holes").unwrap();
    header.set_size(pieces * 512);
    let octal = |field: &mut [u8], value: u64| {
        let digits = format!("{value:0width$o}\0", width = field.len() - 1);
        field.copy_from_slice(digits.as_bytes());
    };
    let mut more = [0u8; BLOCK];
    {
        let gnu = header.as_gnu_mut().unwrap();
        for i in 0..pieces {
            let (offset, length) = (i * 1024, 512);
            if let Some(piece) = gnu.sparse.get_mut(i as usize) {
                octal(&mut piece.offset, offset);
                octal(&mut piece.numbytes, length);
            } else {
                let at = (i as usize - 4) * 24;
                octal(&mut more[at..at + 12], offset);
                octal(&mut more[at + 12..at + 24], length);
            }
        }
        gnu.isextended[0] = 1;
        octal(&mut gnu.realsize, (pieces - 1) * 1024 + 512);
    }
    header.set_cksum();
    let mut stream = Vec::new();
    extended(&mut stream, &[(b"SCHILY.xattr.user.a", b"\n")]);
    stream.extend_from_slice(header.as_bytes());
    stream.extend_from_slice(&more);
    for i in 0..pieces {
        stream.extend_from_slice(&[i as u8 + 1; 512]);
    }
    raw(&mut stream, EntryType::Regular, "after", b"a");

    let seen = read(&stream).unwrap();
    let mut whole = Vec::new();
    for i in 0..pieces {
        whole.extend_from_slice(&[i as u8 + 1; 512]);
        whole.extend_from_slice(&[0; 512]);
    }
    whole.truncate(whole.len() - 512);
    assert_eq!(seen[0].data, whole);
    assert_eq!(seen[0].attributes.len(), 1);
    assert_eq!(seen[1].path, b"after");
}

fn bytes(most: usize) -> impl Strategy<Value = Vec<u8>> {
    // Newlines, digits, spaces and equals signs are what a line reader trips over.
    let byte = prop_oneof![
        Just(b'\n'),
        Just(b' '),
        Just(b'='),
        b'0'..=b'9',
        any::<u8>()
    ];
    prop::collection::vec(byte, 0..most)
}

proptest! {
    #[test]
    fn every_record_reads_back(
        entries in prop::collection::vec(
            (prop::collection::vec(bytes(300), 0..4), bytes(1500)),
            0..6,
        ),
    ) {
        let mut stream = Vec::new();
        let mut written = Vec::new();
        for (i, (values, data)) in entries.iter().enumerate() {
            let attributes: Vec<Record> = (values.iter().enumerate())
                .map(|(n, v)| (format!("SCHILY.xattr.user.{n}").into_bytes(), v.clone()))
                .collect();
            if !attributes.is_empty() {
                let records: Vec<(&[u8], &[u8])> =
                    attributes.iter().map(|(k, v)| (&k[..], &v[..])).collect();
                extended(&mut stream, &records);
            }
            let name = format!("f{i}");
            raw(&mut stream, EntryType::Regular, &name, data);
            let path = name.into_bytes();
            written.push(Seen { path, link: None, data: data.clone(), attributes });
        }
        stream.resize(stream.len() + 2 * BLOCK, 0);
        prop_assert_eq!(read(&stream).unwrap(), written);
    }

    /// A stream without extended records goes through as it is, and a damaged one ends.
    #[test]
    fn what_holds_no_record_is_not_changed(
        files in prop::collection::vec(bytes(1500), 0..5),
        damage in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..4),
        tail in bytes(1200),
    ) {
        let mut stream = Vec::new();
        for (i, data) in files.iter().enumerate() {
            raw(&mut stream, EntryType::Regular, &format!("f{i}"), data);
        }
        stream.resize(stream.len() + 2 * BLOCK, 0);
        stream.extend_from_slice(&tail);
        let mut out = Vec::new();
        PaxReader::new(&stream[..], Attributes::default()).read_to_end(&mut out).unwrap();
        prop_assert_eq!(&out, &stream);

        for (at, byte) in damage {
            let at = at.index(stream.len());
            stream[at] = byte;
        }
        let _ = read(&stream);
    }
}
