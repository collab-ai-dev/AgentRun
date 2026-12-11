use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixListener;

use super::{LENT_MODE, LentSockets};

fn mode(path: &std::path::Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

#[test]
fn a_socket_is_lent_to_the_vmm_s_group_while_it_connects_and_given_back_as_it_was() {
    let dir = tempfile::Builder::new().prefix("ls").tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let _listener = UnixListener::bind(&socket).unwrap();
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).unwrap();
    let gid = std::fs::metadata(&socket).unwrap().gid();
    {
        // The node's own group: a group any process may give its own files.
        let lent = LentSockets::lend([socket.as_path()], Some(gid)).unwrap();
        assert_eq!(lent.len(), 1);
        assert_eq!(mode(&socket), LENT_MODE);
        assert_eq!(std::fs::metadata(&socket).unwrap().gid(), gid);
    }
    assert_eq!(mode(&socket), 0o600);
    // None lends nothing.
    let none = LentSockets::lend([socket.as_path()], None).unwrap();
    assert!(none.is_empty());
    drop(none);
    assert_eq!(mode(&socket), 0o600);
}

#[test]
fn what_is_not_a_socket_is_not_lent_and_what_was_lent_before_it_goes_back() {
    let dir = tempfile::Builder::new().prefix("ls").tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let _listener = UnixListener::bind(&socket).unwrap();
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).unwrap();
    let file = dir.path().join("plain");
    std::fs::write(&file, b"x").unwrap();
    let gid = std::fs::metadata(&socket).unwrap().gid();
    let error = LentSockets::lend([socket.as_path(), file.as_path()], Some(gid)).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert_eq!(mode(&socket), 0o600, "the socket lent first went back");
    // A socket the daemon removed while lent is no fault.
    let lent = LentSockets::lend([socket.as_path()], Some(gid)).unwrap();
    std::fs::remove_file(&socket).unwrap();
    drop(lent);
}
