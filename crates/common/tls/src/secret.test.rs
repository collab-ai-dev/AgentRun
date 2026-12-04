use std::os::unix::fs::PermissionsExt;

use super::*;

fn write(path: &Path, bytes: &[u8], mode: u32) {
    std::fs::write(path, bytes).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn reason(error: Error) -> String {
    match error {
        Error::SecretFile { reason, .. } => reason,
        other => panic!("not a secret-file refusal: {other:?}"),
    }
}

#[test]
fn a_private_regular_file_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("key.pem");
    write(&path, b"secret", 0o600);
    assert_eq!(read_secret_file(&path).unwrap(), b"secret");
    write(&path, b"secret", 0o400);
    assert_eq!(read_secret_file(&path).unwrap(), b"secret");
}

#[test]
fn group_or_other_permissions_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("key.pem");
    for mode in [0o640, 0o604, 0o620, 0o602, 0o644] {
        write(&path, b"secret", mode);
        let refused = reason(read_secret_file(&path).unwrap_err());
        assert!(refused.contains("group or others"), "{mode:o}: {refused}");
    }
}

#[test]
fn a_symbolic_link_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("key.pem");
    write(&target, b"secret", 0o600);
    let link = dir.path().join("link.pem");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert_eq!(
        reason(read_secret_file(&link).unwrap_err()),
        "it is a symbolic link"
    );
}

#[test]
fn only_a_regular_file_is_a_secret_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        reason(read_secret_file(dir.path()).unwrap_err()),
        "it is not a regular file"
    );
    let missing = read_secret_file(&dir.path().join("missing")).unwrap_err();
    assert!(matches!(missing, Error::ReadFile { .. }));
}

#[test]
fn a_secret_file_is_at_most_16_kib() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("key.pem");
    let limit = usize::try_from(MAX_SECRET_BYTES).unwrap();
    write(&path, &vec![b'k'; limit], 0o600);
    assert_eq!(read_secret_file(&path).unwrap().len(), limit);
    write(&path, &vec![b'k'; limit + 1], 0o600);
    assert!(reason(read_secret_file(&path).unwrap_err()).contains("larger than 16384"));
}

#[test]
fn a_public_file_is_bounded_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ca.pem");
    let limit = usize::try_from(MAX_PUBLIC_BYTES).unwrap();
    write(&path, &vec![b'c'; limit + 1], 0o644);
    assert!(matches!(
        read_public_file(&path).unwrap_err(),
        Error::FileTooLarge { .. }
    ));
    write(&path, b"ca", 0o644);
    assert_eq!(read_public_file(&path).unwrap(), b"ca");
}
