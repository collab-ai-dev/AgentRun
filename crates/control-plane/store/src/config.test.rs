use super::*;

fn write(dir: &tempfile::TempDir, name: &str, text: &str, mode: u32) -> std::path::PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = mode;
    path
}

#[test]
fn a_secret_is_read_trimmed_from_an_owner_only_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "token", "  secret-value\n", 0o600);
    assert_eq!(read_secret(&path).unwrap(), "secret-value");
}

#[cfg(unix)]
#[test]
fn a_secret_others_may_read_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "token", "secret-value", 0o644);
    let error = read_secret(&path).unwrap_err();
    assert!(error.to_string().contains("others"), "{error}");
}

#[test]
fn an_empty_or_missing_secret_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, "token", " \n", 0o600);
    assert!(read_secret(&path).is_err());
    assert!(read_secret(&dir.path().join("absent")).is_err());
}

#[test]
fn a_sqlite_backend_opens_from_its_settings() {
    let dir = tempfile::tempdir().unwrap();
    let settings = BackendSettings::Sqlite {
        path: dir.path().join("store.db"),
    };
    let db = open(&settings, Arc::new(crate::backend::SystemClock)).unwrap();
    assert_eq!(db.backend(), "sqlite");
}
