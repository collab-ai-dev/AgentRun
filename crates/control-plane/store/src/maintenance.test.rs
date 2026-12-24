use super::*;
use crate::backend::ManualClock;

fn open(dir: &Path) -> Database {
    let clock = Arc::new(ManualClock::new(1_800_000_000_000));
    Database::Sqlite(SqliteDatabase::open(&dir.join("store.db"), clock).unwrap())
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
            Value::Int(7),
            text("{}"),
        ],
    )
    .unwrap()
}

/// Two tenants and three artifacts, one of which names a parent whose key sorts after it.
fn fill(db: &Database) {
    db.transaction(Access::Write, &mut |tx: &mut dyn Tx| {
        for (id, name) in [("tenant01", "acme"), ("tenant02", "other")] {
            tx.insert(
                &Row::new(
                    Table::Tenants,
                    vec![text(id), text(name), Value::Int(1), Value::Int(2)],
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

#[test]
fn a_backup_restores_in_a_drill_with_every_row() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    fill(&db);
    let to = dir.path().join("store.backup");
    let summary = backup(&db, &to).unwrap();
    assert_eq!(summary.counts["tenants"], 2);
    assert_eq!(summary.counts["artifacts"], 3);
    assert_eq!(summary.backend, "sqlite");
    assert!(
        !partial_path(&to).exists(),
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
fn an_integrity_check_of_a_sound_database_finds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    fill(&db);
    let report = integrity(&db).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(report.counts["tenants"], 2);
}

#[test]
fn a_backup_cut_short_is_refused_by_the_drill() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    fill(&db);
    let to = dir.path().join("store.backup");
    backup(&db, &to).unwrap();
    let text = std::fs::read_to_string(&to).unwrap();
    let cut: Vec<&str> = text.lines().collect();
    std::fs::write(&to, cut[..cut.len() - 1].join("\n")).unwrap();
    let error = drill(&to, &dir.path().join("drill")).unwrap_err();
    assert!(
        error.to_string().contains("not a whole store backup"),
        "{error}"
    );
    assert!(!dir.path().join("drill").exists());
}

#[test]
fn a_backup_whose_trailer_disagrees_with_its_rows_fails_the_drill() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(dir.path());
    fill(&db);
    let to = dir.path().join("store.backup");
    backup(&db, &to).unwrap();
    let text = std::fs::read_to_string(&to).unwrap();
    let text = text.replace("\"tenants\":2", "\"tenants\":3");
    std::fs::write(&to, text).unwrap();
    let (_read, report) = drill(&to, &dir.path().join("drill")).unwrap();
    assert!(
        report.problems.iter().any(|p| p.starts_with("tenants:")),
        "{:?}",
        report.problems
    );
}

#[test]
fn a_file_that_is_not_a_backup_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("not-a-backup");
    std::fs::write(&to, "{\"format\":\"something-else\"}\n").unwrap();
    let error = drill(&to, &dir.path().join("drill")).unwrap_err();
    assert!(error.to_string().contains("not a backup header"), "{error}");
}
