use std::time::Duration;

use sha2::{Digest, Sha256};

use super::{
    DatabaseKind, PragmaName, WriterPragmas, checkpoint_passive, checkpoint_truncate,
    create_schema, get_metadata, journal_mode, layout, open_checkpointer, open_reader, open_writer,
    pragma_i64, put_metadata, schema_text, synchronous,
};
use crate::body::SHARD_DICTIONARY;
use crate::layout::{NODE_LAYOUT, SHARD_LAYOUT};

/// The schema each layout number stands for. A change of a table or an index changes the
/// digest: move the database's layout number and pin the new digest beside it.
const PINNED_NODE: (u32, &str) = (
    1,
    "a1a9919a84153dda2f2e738b32d3151abad970ab36a42ae44ea78143cd713263",
);
/// The shard's digest also covers the body dictionary: a new dictionary moves the number too.
const PINNED_SHARD: (u32, &str) = (
    1,
    "72527e0b7f2082ba231c45682bf627967a72591ef663534a12cfc8ff5b45cde4",
);

fn writer(path: &std::path::Path, kind: DatabaseKind) -> rusqlite::Connection {
    open_writer(
        path,
        WriterPragmas {
            kind,
            journal_size_limit: 8 << 20,
            busy_timeout: Duration::from_secs(5),
        },
    )
    .unwrap()
}

fn schema_digest(kind: DatabaseKind, layout_number: u32) -> String {
    let dir = tempfile::tempdir().unwrap();
    let conn = writer(&dir.path().join("db.sqlite"), kind);
    create_schema(&conn, kind, layout_number, &[]).unwrap();
    let mut hasher = Sha256::new();
    hasher.update(schema_text(&conn).unwrap().as_bytes());
    if kind == DatabaseKind::Shard {
        hasher.update(Sha256::digest(SHARD_DICTIONARY));
    }
    hex::encode(hasher.finalize())
}

#[test]
fn a_change_of_the_schema_fails_until_the_layout_number_moves() {
    let node = schema_digest(DatabaseKind::Node, NODE_LAYOUT);
    let shard = schema_digest(DatabaseKind::Shard, SHARD_LAYOUT);
    assert_eq!(
        (NODE_LAYOUT, node.as_str()),
        PINNED_NODE,
        "the node schema changed: move NODE_LAYOUT and pin the new digest"
    );
    assert_eq!(
        (SHARD_LAYOUT, shard.as_str()),
        PINNED_SHARD,
        "the shard schema or dictionary changed: move SHARD_LAYOUT and pin the new digest"
    );
}

#[test]
fn a_writer_runs_wal_with_nothing_synced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live-0.sqlite");
    let conn = writer(&path, DatabaseKind::Shard);
    assert_eq!(journal_mode(&conn).unwrap().to_ascii_lowercase(), "wal");
    assert_eq!(synchronous(&conn).unwrap(), 0, "synchronous=OFF");
    assert_eq!(pragma_i64(&conn, PragmaName::ForeignKeys).unwrap(), 1);
    assert_eq!(pragma_i64(&conn, PragmaName::WalAutocheckpoint).unwrap(), 0);
    assert_eq!(
        pragma_i64(&conn, PragmaName::JournalSizeLimit).unwrap(),
        8 << 20
    );
    assert_eq!(
        pragma_i64(&conn, PragmaName::TempStore).unwrap(),
        2,
        "MEMORY"
    );
    assert_eq!(pragma_i64(&conn, PragmaName::CacheSize).unwrap(), -2_000);

    let node = writer(&dir.path().join("node.sqlite"), DatabaseKind::Node);
    assert_eq!(
        pragma_i64(&node, PragmaName::TempStore).unwrap(),
        0,
        "the node database keeps the default temp store"
    );
}

#[test]
fn a_reader_is_query_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("node.sqlite");
    let conn = writer(&path, DatabaseKind::Node);
    create_schema(&conn, DatabaseKind::Node, NODE_LAYOUT, &[("layout", "1")]).unwrap();
    let reader = open_reader(&path, DatabaseKind::Node).unwrap();
    assert_eq!(pragma_i64(&reader, PragmaName::QueryOnly).unwrap(), 1);
    assert_eq!(
        synchronous(&reader).unwrap(),
        0,
        "a closing reader syncs nothing"
    );
    assert_eq!(
        get_metadata(&reader, "layout").unwrap().as_deref(),
        Some("1")
    );
    assert!(put_metadata(&reader, "layout", "2").is_err());
}

#[test]
fn the_checkpoint_connection_takes_the_writers_level_and_waits_for_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("node.sqlite");
    let conn = writer(&path, DatabaseKind::Node);
    create_schema(&conn, DatabaseKind::Node, NODE_LAYOUT, &[]).unwrap();
    let level = synchronous(&conn).unwrap();
    let checkpointer = open_checkpointer(&path, level, 8 << 20).unwrap();
    assert_eq!(synchronous(&checkpointer).unwrap(), 0);

    for index in 0..50 {
        put_metadata(&conn, &format!("key-{index}"), "value").unwrap();
    }
    let answer = checkpoint_passive(&checkpointer).unwrap();
    assert!(!answer.busy);
    assert!(answer.log_frames > 0);
    assert_eq!(answer.log_frames, answer.checkpointed_frames);

    // A reader in a transaction blocks a truncate, which answers at once.
    let reader = open_reader(&path, DatabaseKind::Node).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    get_metadata(&reader, "key-1").unwrap();
    put_metadata(&conn, "key-x", "value").unwrap();
    let started = std::time::Instant::now();
    let truncated = checkpoint_truncate(&checkpointer).unwrap();
    assert!(truncated.busy);
    assert!(started.elapsed() < Duration::from_secs(1));
    reader.execute_batch("COMMIT").unwrap();
    let truncated = checkpoint_truncate(&checkpointer).unwrap();
    assert!(!truncated.busy);
    let wal = std::fs::metadata(dir.path().join("node.sqlite-wal")).unwrap();
    assert_eq!(wal.len(), 0);
}

#[test]
fn layout_reads_the_number_and_whether_tables_exist() {
    let dir = tempfile::tempdir().unwrap();
    let conn = writer(&dir.path().join("db.sqlite"), DatabaseKind::Shard);
    assert_eq!(layout(&conn).unwrap(), (0, false));
    create_schema(&conn, DatabaseKind::Shard, 7, &[("layout", "7")]).unwrap();
    assert_eq!(layout(&conn).unwrap(), (7, true));
}
