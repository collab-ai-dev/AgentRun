#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Store maintenance over a store with rows in it: an online backup, the integrity check and the
//! restore drill (on PostgreSQL too, where the harness runs there), and the maintenance binary's
//! command line.

mod support;

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_cp_store::backend::{Access, SystemClock};
use agentrun_cp_store::config::{self, BackendSettings};
use agentrun_cp_store::logic::nodes;
use agentrun_cp_store::{CallBounds, Store, maintenance};
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::NodeRecord;
use support::*;

const MAINTENANCE: &str = env!("CARGO_BIN_EXE_agentrun-store-maintenance");
const STORE: &str = env!("CARGO_BIN_EXE_agentrun-store");

fn register(h: &Harness, n: &agentrun_internal_api::models::NodeInstanceKey, tag: &str) {
    let record: NodeRecord = boundary::from_value(node_record(n, tag)).unwrap();
    h.write(move |tx| nodes::register(tx, &record)).unwrap();
}

/// A backup is one moment of the store, whatever is written while it is read out.
#[test]
fn a_backup_is_whole_while_the_store_goes_on_writing() {
    let h = Harness::new();
    for n in 0..200 {
        register(
            &h,
            &node(&format!("node-{n:03}"), n + 1),
            &format!("tag{n:05}"),
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("store.backup");
    let stop = AtomicBool::new(false);
    let (summary, written) = std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let mut written = 0;
            // Each registration writes the node and withdraws its incarnation before: a backup
            // that read two moments would hold one half of a pair.
            while !stop.load(Ordering::SeqCst) || written == 0 {
                written += 1;
                register(&h, &node("node-000", 1_000 + written), "tag00000");
            }
            written
        });
        let summary = maintenance::backup(h.store.database(), &to);
        stop.store(true, Ordering::SeqCst);
        (summary, writer.join().unwrap())
    });
    let summary = summary.unwrap();
    assert!(written > 0);
    assert!(summary.counts["nodes"] >= 200, "{:?}", summary.counts);
    let settings = BackendSettings::Sqlite {
        path: dir.path().join("restored.db"),
    };
    let read = maintenance::restore(&to, &settings, Arc::new(SystemClock)).unwrap();
    assert_eq!(read.counts, summary.counts);
    let restored = Store::new(
        config::open(&settings, Arc::new(SystemClock)).unwrap(),
        CallBounds::default(),
    );
    let report = maintenance::integrity(restored.database()).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let nodes = restored.call_blocking(Access::Read, &|tx| nodes::snapshot(tx));
    let admitted = nodes.unwrap().nodes.iter().filter(|n| n.admitted).count();
    assert_eq!(admitted, 200, "one incarnation of each node");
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

    let on = |db: &str, args: &[&str]| {
        let flags = ["--backend", "sqlite", "--sqlite-path", db];
        run(MAINTENANCE, &[&flags[..], args].concat())
    };
    // A mistyped path is no empty store that passes its check.
    let (ok, text) = on(db, &["integrity"]);
    assert!(!ok, "{text}");
    assert!(!Path::new(db).exists(), "an inspection makes no database");
    let settings = BackendSettings::Sqlite { path: db.into() };
    drop(config::open(&settings, Arc::new(SystemClock)).unwrap());

    let (ok, text) = on(db, &["integrity"]);
    assert!(ok && text.contains("\"passed\":true"), "{text}");
    let (ok, text) = on(db, &["backup", "--to", backup]);
    assert!(ok && text.contains("\"command\":\"backup\""), "{text}");
    let (ok, text) = run(MAINTENANCE, &["drill", "--from", backup]);
    assert!(ok && text.contains("\"passed\":true"), "{text}");

    // Into a directory, with a file of metrics; the newest is drilled, and restored beside.
    let kept = dir.path().join("kept");
    std::fs::create_dir(&kept).unwrap();
    let kept = kept.to_str().unwrap();
    let metrics = dir.path().join("backup.prom");
    let metrics = metrics.to_str().unwrap();
    let into = ["backup", "--into", kept, "--keep", "1"];
    let (ok, text) = on(db, &[&into[..], &["--metrics-file", metrics]].concat());
    assert!(ok, "{text}");
    assert!(std::fs::read_to_string(metrics).unwrap().contains("backup"));
    let (ok, text) = run(MAINTENANCE, &["drill", "--newest-in", kept]);
    assert!(ok, "{text}");
    let other = dir.path().join("restored.db");
    let other = other.to_str().unwrap();
    let (ok, text) = on(other, &["restore", "--from", backup]);
    assert!(ok, "{text}");
    let (ok, text) = on(other, &["restore", "--from", backup]);
    assert!(!ok, "a restore over a store: {text}");
    let (ok, text) = on(other, &["new-epoch"]);
    assert!(ok, "{text}");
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
