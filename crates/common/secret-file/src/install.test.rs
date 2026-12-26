use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;
use crate::read_secret_file;

/// A directory as a kubelet mounts a Secret: each key a link through `..data` into the directory
/// of the present version.
struct Mounted {
    dir: tempfile::TempDir,
}

impl Mounted {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let mounted = Mounted {
            dir: tempfile::tempdir().unwrap(),
        };
        mounted.publish("..2026_01", files);
        for (name, _) in files {
            symlink(Path::new("..data").join(name), mounted.path().join(name)).unwrap();
        }
        mounted
    }

    fn publish(&self, version: &str, files: &[(&str, &[u8])]) {
        let version_dir = self.path().join(version);
        std::fs::create_dir(&version_dir).unwrap();
        for (name, bytes) in files {
            let path = version_dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o440)).unwrap();
        }
        let link = self.path().join("..new");
        symlink(version, &link).unwrap();
        std::fs::rename(link, self.path().join("..data")).unwrap();
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn a_mounted_secret_becomes_files_that_the_rule_takes() {
    let from = Mounted::new(&[("service.token", b"token-1"), ("ca.crt", b"ca")]);
    assert!(read_secret_file(&from.path().join("service.token")).is_err());
    let into = tempfile::tempdir().unwrap();
    assert_eq!(
        install_secrets(from.path(), into.path()).unwrap(),
        ["ca.crt", "service.token"]
    );
    assert_eq!(names(into.path()), ["ca.crt", "service.token"]);
    let token = into.path().join("service.token");
    assert_eq!(read_secret_file(&token).unwrap(), b"token-1");
    let mode = std::fs::metadata(&token).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o400);
}

/// An init container runs again in the same pod, whose memory keeps the files of the first run.
#[test]
fn a_second_copy_puts_the_new_files_in_place() {
    let from = Mounted::new(&[("service.token", b"token-1")]);
    let into = tempfile::tempdir().unwrap();
    install_secrets(from.path(), into.path()).unwrap();
    std::fs::write(into.path().join(".service.token.new"), b"half").unwrap();
    from.publish("..2026_02", &[("service.token", b"token-2")]);
    install_secrets(from.path(), into.path()).unwrap();
    assert_eq!(names(into.path()), ["service.token"]);
    assert_eq!(
        read_secret_file(&into.path().join("service.token")).unwrap(),
        b"token-2"
    );
}

/// A Secret also carries certificate chains, which are larger than a secret may be.
#[test]
fn nothing_is_written_when_a_file_is_too_large() {
    let limit = usize::try_from(MAX_PUBLIC_BYTES).unwrap();
    let into = tempfile::tempdir().unwrap();
    let from = Mounted::new(&[("a", b"a"), ("ca.crt", &vec![b'c'; limit])]);
    install_secrets(from.path(), into.path()).unwrap();

    let into = tempfile::tempdir().unwrap();
    let from = Mounted::new(&[("a", b"a"), ("ca.crt", &vec![b'c'; limit + 1])]);
    let refused = install_secrets(from.path(), into.path()).unwrap_err();
    assert!(matches!(refused, Error::TooLarge { .. }));
    assert!(names(into.path()).is_empty());

    let whole = vec![b'c'; limit];
    let files: Vec<(String, &[u8])> = (0..5).map(|i| (format!("ca-{i}"), &whole[..])).collect();
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), *b)).collect();
    let from = Mounted::new(&files);
    let refused = install_secrets(from.path(), into.path()).unwrap_err();
    assert!(matches!(refused, Error::TooLarge { .. }));
    assert!(names(into.path()).is_empty());
}

#[test]
fn a_directory_that_is_not_there_is_named() {
    let into = tempfile::tempdir().unwrap();
    let missing = install_secrets(Path::new("/nonexistent/secrets"), into.path()).unwrap_err();
    assert!(missing.to_string().contains("/nonexistent/secrets"));
    let from = Mounted::new(&[("a", b"a")]);
    let missing = install_secrets(from.path(), Path::new("/nonexistent/into")).unwrap_err();
    assert!(matches!(missing, Error::Write { .. }));
}
