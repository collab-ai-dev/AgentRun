use super::*;
use crate::backend::sqlite::SqliteDatabase;
use crate::backend::{Cond, ManualClock, Purpose};

fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(1_800_000_000_000))
}

fn settings(path: PathBuf) -> BackendSettings {
    BackendSettings::Sqlite { path }
}

fn open(dir: &Path) -> Database {
    config::open(&settings(dir.join("store.db")), clock()).unwrap()
}

fn text(v: &str) -> Value {
    Value::text(v)
}

fn artifact(id: &str, parent: Option<&str>) -> Row {
    Row::new(
        Table::Artifacts,
        vec![
            text(id),
            text("tenant01"),
            text("checkpoint"),
            text("ready"),
            Value::Null,
            Value::opt_text(parent),
            Value::Int(1),
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Int(0),
            Value::Int(7),
            text("{}"),
        ],
    )
    .unwrap()
}

/// Two tenants and three artifacts, one of which names a parent whose key sorts after it.
fn fill(db: &Database) {
    db.transaction(Access::Write, &mut |tx: &mut dyn Tx| {
        tx.stamp()?;
        for (id, name) in [("tenant01", "acme"), ("tenant02", "other")] {
            tx.insert(
                &Row::new(
                    Table::Tenants,
                    vec![text(id), text(name), Value::Int(1), Value::Int(1)],
                )
                .unwrap(),
            )?;
        }
        tx.insert(&artifact("art-z", None))?;
        tx.insert(&artifact("art-a", Some("art-z")))?;
        tx.insert(&artifact("art-m", Some("art-a")))?;
        Ok(())
    })
    .unwrap();
}

/// A backup of a filled store, and the directory it is in.
fn backed() -> (tempfile::TempDir, PathBuf, BackupSummary) {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    fill(&db);
    let to = dir.path().join("store.backup");
    let summary = backup(&db, &to).unwrap();
    (dir, to, summary)
}

/// The lines of a backup, unpacked.
fn lines(of: &Path) -> Vec<String> {
    let packed = std::fs::read(of).unwrap();
    let plain = zstd::decode_all(&packed[..]).unwrap();
    let text = String::from_utf8(plain).unwrap();
    text.lines().map(str::to_owned).collect()
}

fn write_lines(to: &Path, lines: &[String]) {
    let text = lines.join("\n") + "\n";
    std::fs::write(to, zstd::encode_all(text.as_bytes(), 3).unwrap()).unwrap();
}

/// The names in a directory.
fn names(of: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(of).unwrap();
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_backup_restores_in_a_drill_with_every_row() {
    let (dir, to, summary) = backed();
    assert_eq!(summary.counts["tenants"], 2);
    assert_eq!(summary.counts["artifacts"], 3);
    assert_eq!(summary.backend, "sqlite");
    assert!(
        !names(dir.path()).iter().any(|n| n.ends_with(".partial")),
        "the partial file took the backup's name"
    );
    let (read, report) = drill(&to, &dir.path().join("drill")).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(read.counts, summary.counts);
    assert_eq!(report.counts["artifacts"], 3);
    assert!(
        !dir.path().join("drill").exists(),
        "the drill removes its scratch database"
    );
}

#[test]
fn a_restored_store_holds_the_same_rows_in_an_epoch_of_its_own() {
    let (dir, to, summary) = backed();
    let restored = settings(dir.path().join("restored.db"));
    restore(&to, &restored, clock()).unwrap();
    let db = config::open(&restored, clock()).unwrap();
    let again = dir.path().join("again.backup");
    let second = backup(&db, &again).unwrap();
    assert_eq!(second.counts, summary.counts);
    assert_ne!(second.epoch, summary.epoch);
    // All but the header, and the trailer whose digest covers it, are the same lines.
    let (one, two) = (lines(&to), lines(&again));
    assert_eq!(one[1..one.len() - 1], two[1..two.len() - 1]);
}

#[test]
fn a_restore_refuses_a_database_that_holds_a_table() {
    let (dir, to, _) = backed();
    let held = settings(dir.path().join("store.db"));
    let error = restore(&to, &held, clock()).unwrap_err();
    assert!(error.to_string().contains("holds tables"), "{error}");
    let report = integrity(&open(dir.path())).unwrap();
    assert_eq!(report.counts["tenants"], 2, "nothing changed");
}

#[test]
fn an_integrity_check_of_a_sound_database_finds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    fill(&db);
    let report = integrity(&db).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(report.counts["tenants"], 2);
}

#[test]
fn an_inspection_reads_beside_the_store_and_makes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    fill(&db);
    let path = dir.path().join("store.db");
    let beside = SqliteDatabase::open_for(&path, clock(), Purpose::Read).unwrap();
    let summary = backup(&Database::Sqlite(beside), &dir.path().join("b")).unwrap();
    assert_eq!(
        summary.counts["tenants"], 2,
        "the store holds its file open"
    );

    let absent = dir.path().join("absent.db");
    for purpose in [Purpose::Read, Purpose::Repair] {
        SqliteDatabase::open_for(&absent, clock(), purpose).unwrap_err();
        assert!(!absent.exists());
    }
    let empty = dir.path().join("empty.db");
    std::fs::write(&empty, "").unwrap();
    let error = SqliteDatabase::open_for(&empty, clock(), Purpose::Read).unwrap_err();
    assert!(error.to_string().contains("holds no store"), "{error}");
}

#[test]
fn a_backup_never_replaces_one() {
    let (dir, to, _) = backed();
    let before = std::fs::read(&to).unwrap();
    let error = backup(&open_again(&dir), &to).unwrap_err();
    assert!(error.to_string().contains("store.backup"), "{error}");
    assert_eq!(std::fs::read(&to).unwrap(), before);
}

fn open_again(dir: &tempfile::TempDir) -> Database {
    open(dir.path())
}

/// Checks that the drill, the restore and a verification all refuse the file at `to` for `reason`,
/// and that nothing is written.
fn refused(dir: &Path, to: &Path, reason: &str) {
    let error = drill(to, &dir.join("drill")).unwrap_err();
    assert!(error.to_string().contains(reason), "{error}");
    assert!(!dir.join("drill").exists());
    let target = dir.join("refused.db");
    restore(to, &settings(target.clone()), clock()).unwrap_err();
    assert!(!target.exists(), "the file is checked before a write");
}

#[test]
fn a_backup_cut_short_is_refused() {
    let (dir, to, _) = backed();
    let whole = lines(&to);
    write_lines(&to, &whole[..whole.len() - 1]);
    refused(dir.path(), &to, "the trailer is missing");
    let packed = std::fs::read(&to).unwrap();
    std::fs::write(&to, &packed[..packed.len() / 2]).unwrap();
    refused(dir.path(), &to, "does not unpack");
}

#[test]
fn a_changed_line_is_refused() {
    let (dir, to, _) = backed();
    let mut changed = lines(&to);
    let at = changed.iter().position(|l| l.contains("acme")).unwrap();
    changed[at] = changed[at].replace("acme", "acmf");
    write_lines(&to, &changed);
    refused(dir.path(), &to, "not those the trailer was written after");
    changed.push("{}".to_owned());
    write_lines(&to, &changed);
    refused(dir.path(), &to, "not those the trailer was written after");
}

#[test]
fn a_file_that_is_not_a_backup_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("not-a-backup");
    write_lines(&to, &["{\"format\":\"something-else\"}".to_owned()]);
    refused(dir.path(), &to, "not a backup header");
    std::fs::write(&to, "text").unwrap();
    refused(dir.path(), &to, "does not unpack");
}

#[test]
fn rows_ahead_of_the_counter_stop_a_store_until_a_new_epoch() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    fill(&db);
    // A copy loaded by its rows alone brings stamps that this database has not come to.
    db.transaction(Access::Write, &mut |tx: &mut dyn Tx| {
        let one = Cond::Eq("tenant_id", Value::text("tenant01"));
        let ahead = [("policy_stamp", Value::Int(90))];
        tx.update_where(Table::Tenants, &[one], &ahead).map(drop)
    })
    .unwrap();
    drop(db);
    let at = settings(dir.path().join("store.db"));
    let error = config::open(&at, clock()).unwrap_err();
    assert!(error.to_string().contains("new-epoch"), "{error}");
    let repair = config::open_for(&at, clock(), Purpose::Repair).unwrap();
    assert!(!integrity(&repair).unwrap().problems.is_empty());
    let mut horizon = None;
    repair
        .transaction(Access::Write, &mut |tx: &mut dyn Tx| {
            tx.new_epoch()?;
            horizon = Some(tx.horizon()?);
            Ok(())
        })
        .unwrap();
    assert!(horizon.unwrap().stamp >= 90);
    drop(repair);
    let db = config::open(&at, clock()).unwrap();
    assert!(integrity(&db).unwrap().problems.is_empty());
}

#[test]
fn a_directory_keeps_the_newest_backups() {
    let dir = tempfile::tempdir().unwrap();
    let mut made = Vec::new();
    for hour in 0..4 {
        let path = dated(dir.path(), 1_800_000_000_000 + hour * 3_600_000);
        std::fs::write(&path, "b").unwrap();
        made.push(path);
    }
    std::fs::write(dir.path().join("notes"), "n").unwrap();
    assert_eq!(dated_in(dir.path()).unwrap(), made, "names sort by time");
    assert_eq!(keep_newest(dir.path(), 2).unwrap(), made[..2]);
    assert_eq!(dated_in(dir.path()).unwrap(), made[2..]);
    assert!(dir.path().join("notes").exists());
    assert!(keep_newest(dir.path(), 9).unwrap().is_empty());
}
