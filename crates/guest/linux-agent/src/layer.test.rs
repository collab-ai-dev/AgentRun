use super::*;

const OF_USER: Attributes = Attributes {
    mode: 0o640,
    uid: 1000,
    gid: 1000,
    changed: 1_700_000_000,
};

fn layer(write: impl FnOnce(&mut Layer<'_>)) -> Vec<u8> {
    let mut out = Vec::new();
    let mut layer = Layer::new(&mut out, 1 << 20);
    write(&mut layer);
    let bytes = layer.end().unwrap();
    assert_eq!(bytes, out.len() as u64);
    assert_eq!(out.len() % 512, 0);
    out
}

/// What the `tar` of the host lists of a layer; none where it has none.
fn listed(layer: &[u8]) -> Option<String> {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().join("layer.tar");
    std::fs::write(&at, layer).unwrap();
    let told = std::process::Command::new("tar")
        .arg("-tvf")
        .arg(&at)
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .output()
        .ok()?;
    assert!(told.status.success(), "{told:?}");
    Some(String::from_utf8_lossy(&told.stdout).into_owned())
}

#[test]
fn a_header_has_its_fields_in_their_places_and_its_sum() {
    let out = layer(|layer| {
        layer.entry(b"a/file", Kind::File(5), OF_USER).unwrap();
        layer.content(&mut &b"hello"[..], 5).unwrap();
    });
    let text = |at: usize, length: usize| std::str::from_utf8(&out[at..at + length]).unwrap();
    assert_eq!(text(0, 7), "a/file\0");
    assert_eq!(text(100, 8), "0000640\0");
    assert_eq!(text(108, 8), "0001750\0");
    assert_eq!(text(124, 12), "00000000005\0");
    assert_eq!(text(156, 1), "0");
    assert_eq!(text(257, 8), "ustar\x0000");
    let counted: u64 = (out[..512].iter().enumerate())
        .map(|(at, byte)| match at {
            148..156 => u64::from(b' '),
            _ => u64::from(*byte),
        })
        .sum();
    assert_eq!(text(148, 6), format!("{counted:06o}"));
    assert_eq!(text(512, 6), "hello\0");
    // The content's block, then the two that end the layer.
    assert_eq!(out.len(), 4 * 512);
}

#[test]
fn what_a_header_cannot_hold_stands_in_a_record_before_it() {
    let long = format!("{}/{}", "d".repeat(90), "f".repeat(60));
    let out = layer(|layer| {
        layer
            .entry(long.as_bytes(), Kind::Link("zi\u{e9}l".as_bytes()), OF_USER)
            .unwrap();
        let far = Attributes {
            uid: 3_000_000,
            ..OF_USER
        };
        layer.entry(b"far/", Kind::Directory, far).unwrap();
    });
    assert_eq!(out[156], b'x');
    let records = String::from_utf8_lossy(&out[512..1024]);
    // 3 digits, a space, `path=`, 151 bytes and the line's end.
    assert!(
        records.starts_with(&format!("161 path={long}\n18 linkpath=zi\u{e9}l\n")),
        "{records}"
    );
    assert!(String::from_utf8_lossy(&out).contains("15 uid=3000000\n"));
    if let Some(listed) = listed(&out) {
        assert!(listed.contains(&long), "{listed}");
        assert!(listed.contains("3000000"), "{listed}");
    }
}

#[test]
fn a_record_s_length_counts_its_own_digits() {
    for length in 1..1_100 {
        let mut records = Vec::new();
        record(&mut records, "path", &vec![b'n'; length]);
        let text = String::from_utf8(records.clone()).unwrap();
        let said: usize = text.split(' ').next().unwrap().parse().unwrap();
        assert_eq!(said, records.len());
    }
}

#[test]
fn a_file_that_became_shorter_is_filled_up_and_one_too_large_is_refused() {
    let out = layer(|layer| {
        layer.entry(b"short", Kind::File(600), OF_USER).unwrap();
        layer.content(&mut &b"ab"[..], 600).unwrap();
    });
    assert_eq!(&out[512..515], b"ab\0");
    assert_eq!(out.len(), 512 + 1024 + 1024);

    let mut out = Vec::new();
    let mut layer = Layer::new(&mut out, 4096);
    let refused = (layer.entry(b"large", Kind::File(1 << 40), OF_USER)).unwrap_err();
    let why = refused.get_ref().unwrap();
    assert_eq!(why.downcast_ref::<TooLarge>(), Some(&TooLarge(4096)));
    // Nothing of it was written.
    assert!(out.is_empty());
}
