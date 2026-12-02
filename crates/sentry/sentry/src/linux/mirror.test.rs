use super::*;

#[test]
fn a_mirror_path_is_below_the_root_with_plain_names() {
    assert_eq!(
        mirror_path(b"/proc/7/status"),
        Some(b"/scratch/i/proc/7/status".to_vec())
    );
    assert_eq!(mirror_path(b"proc/7"), None);
    assert_eq!(mirror_path(b"/proc/../etc"), None);
}

#[test]
fn the_watches_of_an_fdinfo_are_its_inotify_lines() {
    let text = b"pos:\t0\nflags:\t00\nmnt_id:\t15\ninotify wd:1 ino:2a sdev:f mask:2 ignored_mask:0 fhandle-bytes:8\ninotify wd:1b ino:2b sdev:f mask:2 ignored_mask:0\n";
    assert_eq!(watch_descriptors(text), [1, 0x1b]);
}
