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

#[test]
fn the_metrics_flags_name_absolute_files_that_differ() {
    let flags = |exit: Option<&str>, file: Option<&str>, interval| MetricsFlags {
        metrics_exit_file: exit.map(PathBuf::from),
        metrics_file: file.map(PathBuf::from),
        metrics_file_interval_secs: interval,
    };
    assert_eq!(flags(None, None, 60).export().unwrap(), None);
    let export = flags(Some("/run/exit.prom"), Some("/run/now.prom"), 30)
        .export()
        .unwrap()
        .unwrap();
    assert!(export.exit_snapshot);
    assert_eq!(export.exit_file, Path::new("/run/exit.prom"));
    assert_eq!(export.periodic.unwrap().interval_secs, 30);
    assert!(flags(Some("exit.prom"), None, 60).export().is_err());
    assert!(flags(None, Some("/run/now.prom"), 9).export().is_err());
    assert!(
        flags(Some("/run/one.prom"), Some("/run/one.prom"), 60)
            .export()
            .is_err()
    );
}

#[test]
fn a_flag_of_the_other_backend_is_refused() {
    use clap::Parser;
    #[derive(Debug, Parser)]
    struct Flags {
        #[command(flatten)]
        database: DatabaseFlags,
    }
    let dir = tempfile::tempdir().unwrap();
    let url = write(&dir, "url", "host=127.0.0.1 user=x", 0o600);
    let url = url.to_str().unwrap();
    let settings = |flags: &[&str]| {
        let given = std::iter::once("store").chain(flags.iter().copied());
        Flags::try_parse_from(given)
            .unwrap()
            .database
            .settings(16, 2)
    };
    let sqlite = ["--backend", "sqlite", "--sqlite-path", "/tmp/store.db"];
    let cleartext = "loopback-cleartext";
    let postgres = [
        "--backend",
        "postgres",
        "--postgres-url-file",
        url,
        "--postgres-transport",
        cleartext,
    ];
    settings(&sqlite).unwrap();
    let opened = settings(&postgres).unwrap();
    let BackendSettings::Postgres(opened) = opened else {
        panic!("{opened:?}")
    };
    assert_eq!(
        (opened.schema.as_str(), opened.reserve_connections),
        ("agentrun", 0)
    );
    for (flag, value) in [
        ("--postgres-url-file", url),
        ("--postgres-transport", cleartext),
        ("--postgres-ca-file", "/tmp/ca"),
        ("--postgres-schema", "agentrun"),
        ("--reserve-connections", "4"),
    ] {
        let error = settings(&[&sqlite[..], &[flag, value]].concat()).unwrap_err();
        assert!(error.to_string().contains(flag), "{error}");
    }
    let error = settings(&[&postgres[..], &["--sqlite-path", "/tmp/store.db"]].concat());
    assert!(error.unwrap_err().to_string().contains("--sqlite-path"));
}
