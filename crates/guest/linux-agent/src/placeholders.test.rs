#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::mounts::parse_mountinfo;

const MOUNTINFO: &str = "\
22 1 254:1 / / rw,relatime - ext4 /dev/vda rw
30 22 0:40 / /data ro,nosuid,nodev - tmpfs agentrun-placeholder ro,size=4k
31 30 0:41 / /data rw - nfs 169.254.0.21:/vol rw,vers=3
32 22 0:42 / /cache ro - tmpfs agentrun-placeholder ro
";

#[test]
fn a_path_with_a_placeholder_or_an_export_over_one_is_left_as_it_is() {
    let mounts = parse_mountinfo(MOUNTINFO);
    let paths = vec![
        "/data".to_owned(),
        "/cache".to_owned(),
        "/fresh/one".to_owned(),
    ];
    assert_eq!(
        needed(&paths, &mounts).unwrap(),
        vec!["/fresh/one".to_owned()]
    );
}

#[test]
fn a_path_that_is_not_absolute_and_plain_is_refused() {
    for path in [
        "data",
        "/a/../b",
        "/a//b",
        "/",
        "/a/./b",
        "/proc/x",
        "/run/agentrun/x",
        "/run",
    ] {
        assert!(
            needed(&[path.to_owned()], &[]).is_err(),
            "{path} is refused"
        );
    }
    // A trailing slash names the same directory.
    assert_eq!(
        needed(&["/mnt/x/".to_owned()], &[]).unwrap(),
        vec!["/mnt/x".to_owned()]
    );
}

#[test]
fn more_than_sixteen_paths_are_refused() {
    let paths: Vec<String> = (0..17).map(|i| format!("/m{i}")).collect();
    assert!(needed(&paths, &[]).is_err());
}
