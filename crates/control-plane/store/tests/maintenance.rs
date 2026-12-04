#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Store maintenance over a store with rows in it: an online backup, the integrity check and the
//! restore drill (on PostgreSQL too, where the harness runs there), and the maintenance binary's
//! command line.

mod support;

use std::path::Path;
use std::process::Command;

use agentrun_cp_store::logic::nodes;
use agentrun_cp_store::maintenance;
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::NodeRecord;
use support::*;

const MAINTENANCE: &str = env!("CARGO_BIN_EXE_agentrun-store-maintenance");
const STORE: &str = env!("CARGO_BIN_EXE_agentrun-store");

fn register(h: &Harness, n: &agentrun_internal_api::models::NodeInstanceKey, tag: &str) {
    let record: NodeRecord = boundary::from_value(node_record(n, tag)).unwrap();
    h.write(move |tx| nodes::register(tx, &record)).unwrap();
}

#[test]
fn a_store_with_rows_backs_up_checks_and_drills() {
    let h = Harness::new();
    register(&h, &node("node-a", 1), "tagaaaaa");
    register(&h, &node("node-b", 2), "tagbbbbb");
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("store.backup");
    let db = h.store.database();
    let summary = maintenance::backup(db, &to).unwrap();
    assert_eq!(summary.counts["nodes"], 2);
    assert!(summary.counts["node_tags"] >= 2);

    let report = maintenance::integrity(db).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(report.counts["nodes"], 2);

    let (read, drill) = maintenance::drill(&to, &dir.path().join("drill")).unwrap();
    assert!(drill.problems.is_empty(), "{:?}", drill.problems);
    assert_eq!(read.counts, summary.counts);
    assert_eq!(read.backend, db.backend());
}

fn run(binary: &str, args: &[&str]) -> (bool, String) {
    let out = Command::new(binary).args(args).output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

fn owner_only(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
}

#[test]
fn the_maintenance_binary_backs_up_and_drills_a_sqlite_file() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("store.db");
    let db = db.to_str().unwrap();
    let backup = dir.path().join("store.backup");
    let backup = backup.to_str().unwrap();
    let flags = ["--backend", "sqlite", "--sqlite-path", db];

    let (ok, help) = run(MAINTENANCE, &["--help"]);
    assert!(ok, "{help}");
    for word in ["backup", "integrity", "drill", "--check", "--backend"] {
        assert!(help.contains(word), "{word} in {help}");
    }
    let (ok, text) = run(
        MAINTENANCE,
        &[&flags[..], &["--check", "integrity"]].concat(),
    );
    assert!(ok && text.contains("valid"), "{text}");
    assert!(!Path::new(db).exists(), "--check opens no database");
    let (ok, text) = run(MAINTENANCE, &["--check", "drill", "--from", backup]);
    assert!(
        !ok,
        "a drill of a missing backup is refused by --check: {text}"
    );

    let (ok, text) = run(MAINTENANCE, &[&flags[..], &["integrity"]].concat());
    assert!(ok && text.contains("\"passed\":true"), "{text}");
    let (ok, text) = run(
        MAINTENANCE,
        &[&flags[..], &["backup", "--to", backup]].concat(),
    );
    assert!(ok && text.contains("\"command\":\"backup\""), "{text}");
    let (ok, text) = run(MAINTENANCE, &["drill", "--from", backup]);
    assert!(ok && text.contains("\"passed\":true"), "{text}");
}

#[test]
fn the_store_binary_checks_its_flags_without_opening_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("store.db");
    let mut args = vec![
        "--check".to_owned(),
        "--backend".to_owned(),
        "sqlite".to_owned(),
        "--sqlite-path".to_owned(),
        db.to_str().unwrap().to_owned(),
    ];
    for role in ["api-server", "admin-worker", "collector", "scraper"] {
        let path = dir.path().join(role);
        owner_only(&path, &format!("{role}-token-0123456789abcdef"));
        args.push(format!("--{role}-token-file"));
        args.push(path.to_str().unwrap().to_owned());
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (ok, text) = run(STORE, &args);
    assert!(ok && text.contains("valid"), "{text}");
    assert!(!db.exists(), "--check opens no database");

    let without_backend: Vec<&str> = args
        .iter()
        .copied()
        .filter(|a| *a != "--backend" && *a != "sqlite")
        .collect();
    let (ok, text) = run(STORE, &without_backend);
    assert!(!ok && text.contains("--backend"), "{text}");
}
