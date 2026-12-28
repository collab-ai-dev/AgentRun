use super::*;

fn metadata(said: &[(&str, &str)]) -> Metadata {
    let said = said.iter().map(|(k, v)| ((*k).into(), (*v).into()));
    said.collect()
}

const ALL: Stated = Stated {
    link: false,
    mode: Some(0o4750),
    uid: Some(1000),
    gid: Some(100),
    mtime: Some(Time {
        seconds: 1_595_002_920,
        nanos: 5,
    }),
    atime: Some(Time {
        seconds: 1,
        nanos: 0,
    }),
};

#[test]
fn metadata_have_the_names_and_the_forms_of_other_tools() {
    let said = metadata(&[
        ("file-permissions", "0104750"),
        ("file-owner", "1000"),
        ("file-group", "100"),
        ("file-mtime", "1595002920000000005ns"),
        ("file-atime", "1000000000ns"),
    ]);
    assert_eq!(ALL.metadata(Kind::File), said);
    assert_eq!(Stated::of(&said), ALL);
    let mode = |kind| ALL.metadata(kind)["file-permissions"].clone();
    assert_eq!(mode(Kind::Dir), "0044750");
    assert_eq!(mode(Kind::Link), "0124750");
    assert!(Stated::of(&ALL.metadata(Kind::Link)).link);
    assert!(Stated::default().metadata(Kind::File).is_empty());
}

#[test]
fn what_does_not_read_says_nothing() {
    let said = metadata(&[
        ("file-permissions", "rw-r--r--"),
        ("file-owner", "root"),
        ("file-group", "-1"),
        ("file-mtime", "99999999999999999999ns"),
        ("file-atime", ""),
        ("other", "0100644"),
    ]);
    assert_eq!(Stated::of(&said), Stated::default());
    // Milliseconds, a mode without a kind, and a kind that is none of a mount's.
    let said = metadata(&[("file-mtime", "1500"), ("file-permissions", "755")]);
    let read = Stated::of(&said);
    let half = Time {
        seconds: 1,
        nanos: 500_000_000,
    };
    assert_eq!(
        (read.mtime, read.mode, read.link),
        (Some(half), Some(0o755), false)
    );
    let fifo = Stated::of(&metadata(&[("file-permissions", "0010644")]));
    assert_eq!((fifo.mode, fifo.link), (Some(0o644), false));
}
