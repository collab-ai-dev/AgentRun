use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

/// A root where `/var/run` names `/run`, `/lib` names `usr/lib`, `/data/up` names
/// `../../../../..`, `a` and `b` name each other and `file` is a file.
fn root() -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("p").tempdir().unwrap();
    let p = dir.path();
    std::fs::create_dir_all(p.join("var")).unwrap();
    std::fs::create_dir_all(p.join("run")).unwrap();
    std::fs::create_dir_all(p.join("usr/lib")).unwrap();
    std::fs::create_dir_all(p.join("data")).unwrap();
    symlink("/run", p.join("var/run")).unwrap();
    symlink("usr/lib", p.join("lib")).unwrap();
    symlink("../../../../..", p.join("data/up")).unwrap();
    symlink("b", p.join("a")).unwrap();
    symlink("a", p.join("b")).unwrap();
    std::fs::write(p.join("file"), b"x").unwrap();
    dir
}

#[test]
fn places_resolve_through_the_roots_links() {
    let dir = root();
    let fd = open_root(dir.path()).unwrap();
    let r = |p: &str| resolve(fd.as_fd(), p).unwrap().0;
    assert_eq!(
        r("/var/run/secrets/kubernetes.io/serviceaccount"),
        "/run/secrets/kubernetes.io/serviceaccount"
    );
    assert_eq!(r("/lib/x86_64"), "/usr/lib/x86_64");
    assert_eq!(r("/data/up/etc"), "/etc");
    assert_eq!(r("/missing/../var/run"), "/run");
    assert_eq!(r("/new/./work//dir/."), "/new/work/dir");
    assert_eq!(r("/file/below"), "/file/below");
    assert_eq!(r("/"), "/");
    let err = resolve(fd.as_fd(), "/a/x").unwrap_err();
    assert_eq!(err.to_string(), "resolve /a/x: too many links");
}

#[test]
fn a_missing_working_directory_is_made_through_the_links() {
    let dir = root();
    let fd = open_root(dir.path()).unwrap();
    let place = resolve(fd.as_fd(), "/var/run/app/work").unwrap();
    assert_eq!(place.as_str(), "/run/app/work");
    let parts: Vec<&str> = place.parts().collect();
    assert_eq!(
        make(fd.as_fd(), &parts, Last::Directory, None).unwrap(),
        Made::Ready
    );
    let made = dir.path().join("run/app/work");
    assert!(made.is_dir());
    assert_eq!(
        std::fs::metadata(&made).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(
        std::fs::metadata(dir.path().join("run/app"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    assert_eq!(
        make(fd.as_fd(), &parts, Last::Directory, None).unwrap(),
        Made::Ready
    );
    let below_file = resolve(fd.as_fd(), "/file/below").unwrap();
    let parts: Vec<&str> = below_file.parts().collect();
    assert_eq!(
        make(fd.as_fd(), &parts, Last::Directory, None).unwrap_err(),
        Errno::NOTDIR
    );
    assert_eq!(
        make(fd.as_fd(), &["file"], Last::Directory, None).unwrap_err(),
        Errno::NOTDIR
    );
}

/// Only Linux has an open that follows a link and keeps it within the root. Elsewhere no link is
/// followed, so one is no directory there.
#[cfg(target_os = "linux")]
#[test]
fn a_link_to_a_directory_is_one() {
    let dir = root();
    let fd = open_root(dir.path()).unwrap();
    assert_eq!(
        make(fd.as_fd(), &["lib"], Last::Directory, None).unwrap(),
        Made::Ready
    );
}

#[test]
fn a_file_point_is_an_empty_file_and_a_link_there_stays() {
    let dir = root();
    let fd = open_root(dir.path()).unwrap();
    assert_eq!(
        make(fd.as_fd(), &["etc", "hosts"], Last::File, None).unwrap(),
        Made::Ready
    );
    let hosts = dir.path().join("etc/hosts");
    assert!(hosts.is_file());
    assert_eq!(std::fs::metadata(&hosts).unwrap().len(), 0);
    assert_eq!(
        make(fd.as_fd(), &["etc", "hosts"], Last::File, None).unwrap(),
        Made::Ready
    );
    // A link at the place stays as it is.
    assert_eq!(
        make(fd.as_fd(), &["lib"], Last::File, None).unwrap(),
        Made::Ready
    );
    assert!(
        std::fs::symlink_metadata(dir.path().join("lib"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        make(fd.as_fd(), &[], Last::Directory, None).unwrap(),
        Made::Ready
    );
}
