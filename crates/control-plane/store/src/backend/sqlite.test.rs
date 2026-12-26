use std::sync::Arc;

use super::*;
use crate::backend::{Cond, Database, Lock, ManualClock, Select};
use crate::error::StoreError;

fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(1_000))
}

fn tenant_row(id: &str, name: &str, at: i64) -> Row {
    Row::new(
        Table::Tenants,
        vec![
            Value::text(id),
            Value::text(name),
            Value::Int(at),
            Value::Int(0),
        ],
    )
    .unwrap()
}

fn write<T>(db: &SqliteDatabase, body: impl Fn(&mut dyn Tx) -> Result<T>) -> Result<T> {
    let mut out = None;
    db.transaction_by(Access::Write, None, &mut |tx| {
        out = Some(body(tx)?);
        Ok(())
    })?;
    Ok(out.unwrap())
}

fn read<T>(db: &SqliteDatabase, body: impl Fn(&mut dyn Tx) -> Result<T>) -> Result<T> {
    let mut out = None;
    db.transaction_by(Access::Read, None, &mut |tx| {
        out = Some(body(tx)?);
        Ok(())
    })?;
    Ok(out.unwrap())
}

#[test]
fn a_new_file_is_declared_and_reopens_at_its_layout() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.db");
    {
        let db = SqliteDatabase::open(&path, clock()).unwrap();
        write(&db, |tx| tx.insert(&tenant_row("aaaaaaaa", "one", 1))).unwrap();
    }
    let db = SqliteDatabase::open(&path, clock()).unwrap();
    let rows = read(&db, |tx| tx.select(&Select::from(Table::Tenants))).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(db.path(), Some(path.as_path()));
}

#[test]
fn a_closed_file_opens_again_while_a_child_still_has_its_descriptors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.db");
    let db = SqliteDatabase::open(&path, clock()).unwrap();
    // What a child between its fork and its program holds: the same open file.
    let of_child = db._lock.as_ref().unwrap().0.try_clone().unwrap();
    drop(db);
    SqliteDatabase::open(&path, clock()).unwrap();
    drop(of_child);
}

#[test]
fn a_second_process_cannot_hold_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.db");
    let held = SqliteDatabase::open(&path, clock()).unwrap();
    let error = SqliteDatabase::open(&path, clock()).unwrap_err();
    assert!(matches!(error, StoreError::FileLocked { .. }), "{error:?}");
    assert!(error.to_string().contains("store.db.lock"), "{error}");
    drop(held);
    SqliteDatabase::open(&path, clock()).unwrap();
}

#[test]
fn a_database_of_another_layout_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.db");
    {
        let _db = SqliteDatabase::open(&path, clock()).unwrap();
    }
    for of_another_build in [LAYOUT - 1, LAYOUT + 1] {
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute("UPDATE store_layout SET layout = ?1", [of_another_build])
                .unwrap();
        }
        let error = SqliteDatabase::open(&path, clock()).unwrap_err();
        match &error {
            StoreError::LayoutMismatch {
                found, expected, ..
            } => {
                assert_eq!(*found, of_another_build.to_string());
                assert_eq!(*expected, LAYOUT);
            }
            other => panic!("{other:?}"),
        }
        assert!(
            error.to_string().contains("rebuild the database"),
            "{error}"
        );
    }
}

#[test]
fn a_database_with_tables_and_no_layout_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.db");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE other (x INTEGER)")
            .unwrap();
    }
    let error = SqliteDatabase::open(&path, clock()).unwrap_err();
    assert!(
        matches!(error, StoreError::LayoutMismatch { .. }),
        "{error:?}"
    );
}

#[test]
fn rows_are_inserted_read_updated_and_deleted_by_key() {
    let db = SqliteDatabase::open_in_memory(clock()).unwrap();
    write(&db, |tx| {
        tx.insert(&tenant_row("aaaaaaaa", "one", 1))?;
        tx.insert(&tenant_row("bbbbbbbb", "two", 2))?;
        tx.insert(&tenant_row("cccccccc", "three", 3))
    })
    .unwrap();
    let row = read(&db, |tx| {
        tx.get(Table::Tenants, &[Value::text("bbbbbbbb")], Lock::None)
    })
    .unwrap()
    .unwrap();
    assert_eq!(row.text("name").unwrap(), "two");
    assert_eq!(row.int("created_at").unwrap(), 2);
    let mut changed = row.clone();
    changed.set("name", "deux").unwrap();
    assert!(write(&db, |tx| tx.update(&changed)).unwrap());
    let missing = tenant_row("zzzzzzzz", "none", 0);
    assert!(!write(&db, |tx| tx.update(&missing)).unwrap());
    let row = read(&db, |tx| {
        tx.get(Table::Tenants, &[Value::text("bbbbbbbb")], Lock::Update)
    })
    .unwrap()
    .unwrap();
    assert_eq!(row.text("name").unwrap(), "deux");
    assert!(
        write(&db, |tx| tx
            .delete(Table::Tenants, &[Value::text("aaaaaaaa")]))
        .unwrap()
    );
    assert!(
        !write(&db, |tx| tx
            .delete(Table::Tenants, &[Value::text("aaaaaaaa")]))
        .unwrap()
    );
    assert_eq!(read(&db, |tx| tx.count(Table::Tenants, &[])).unwrap(), 2);
}

#[test]
fn selects_filter_order_and_limit() {
    let db = SqliteDatabase::open_in_memory(clock()).unwrap();
    write(&db, |tx| {
        for (i, id) in ["aaaaaaaa", "bbbbbbbb", "cccccccc", "dddddddd"]
            .iter()
            .enumerate()
        {
            tx.insert(&tenant_row(id, &format!("n{i}"), i as i64 * 10))?;
        }
        Ok(())
    })
    .unwrap();
    let ids = |rows: Vec<Row>| -> Vec<String> {
        rows.iter()
            .map(|r| r.text("tenant_id").unwrap().to_owned())
            .collect()
    };
    let rows = read(&db, |tx| {
        tx.select(
            &Select::from(Table::Tenants)
                .when(Cond::Ge("created_at", Value::Int(10)))
                .desc("created_at")
                .limit(2),
        )
    })
    .unwrap();
    assert_eq!(ids(rows), ["dddddddd", "cccccccc"]);
    let rows = read(&db, |tx| {
        tx.select(
            &Select::from(Table::Tenants)
                .when(Cond::In(
                    "tenant_id",
                    vec![Value::text("aaaaaaaa"), Value::text("dddddddd")],
                ))
                .asc("tenant_id"),
        )
    })
    .unwrap();
    assert_eq!(ids(rows), ["aaaaaaaa", "dddddddd"]);
    let rows = read(&db, |tx| {
        tx.select(&Select::from(Table::Tenants).when(Cond::In("tenant_id", Vec::new())))
    })
    .unwrap();
    assert!(rows.is_empty());
    let rows = read(&db, |tx| {
        tx.select(
            &Select::from(Table::Tenants)
                .when(Cond::Ne("tenant_id", Value::text("aaaaaaaa")))
                .when(Cond::Lt("created_at", Value::Int(30)))
                .when(Cond::Gt("created_at", Value::Int(0)))
                .when(Cond::Le("created_at", Value::Int(20)))
                .asc("tenant_id"),
        )
    })
    .unwrap();
    assert_eq!(ids(rows), ["bbbbbbbb", "cccccccc"]);
    let max = read(&db, |tx| tx.max(Table::Tenants, "created_at", &[])).unwrap();
    assert_eq!(max, Some(30));
    let none = read(&db, |tx| {
        tx.max(
            Table::Tenants,
            "created_at",
            &[Cond::Gt("created_at", Value::Int(99))],
        )
    })
    .unwrap();
    assert_eq!(none, None);
    let deleted = write(&db, |tx| {
        tx.delete_where(Table::Tenants, &[Cond::Lt("created_at", Value::Int(15))])
    })
    .unwrap();
    assert_eq!(deleted, 2);
}

#[test]
fn null_columns_read_and_filter_as_null() {
    let db = SqliteDatabase::open_in_memory(clock()).unwrap();
    let row = |id: &str, failure: Option<&str>| {
        Row::new(
            Table::WarmProfiles,
            vec![
                Value::text("aaaaaaaa"),
                Value::text(id),
                Value::text(format!("source-{id}")),
                Value::text("{}"),
                Value::opt_text(failure),
                Value::Int(1),
                Value::Int(1),
            ],
        )
        .unwrap()
    };
    write(&db, |tx| {
        tx.insert(&tenant_row("aaaaaaaa", "one", 1))?;
        tx.insert(&row("p1", None))?;
        tx.insert(&row("p2", Some("x")))
    })
    .unwrap();
    let nulls = read(&db, |tx| {
        tx.select(&Select::from(Table::WarmProfiles).when(Cond::IsNull("last_failure")))
    })
    .unwrap();
    assert_eq!(nulls.len(), 1);
    assert_eq!(nulls[0].opt_text("last_failure").unwrap(), None);
    let set = read(&db, |tx| {
        tx.select(&Select::from(Table::WarmProfiles).when(Cond::NotNull("last_failure")))
    })
    .unwrap();
    assert_eq!(set[0].opt_text("last_failure").unwrap(), Some("x"));
    let by = read(&db, |tx| tx.count_by(Table::WarmProfiles, "tenant_id", &[])).unwrap();
    assert_eq!(by, vec![(Value::text("aaaaaaaa"), 2)]);
}

#[test]
fn a_key_inserted_first_is_contended_and_nothing_of_the_transaction_stays() {
    let db = SqliteDatabase::open_in_memory(clock()).unwrap();
    write(&db, |tx| tx.insert(&tenant_row("aaaaaaaa", "one", 1))).unwrap();
    let error = write(&db, |tx| {
        tx.insert(&tenant_row("bbbbbbbb", "two", 2))?;
        tx.insert(&tenant_row("aaaaaaaa", "again", 3))
    })
    .unwrap_err();
    assert!(matches!(error, StoreError::Contended { .. }), "{error:?}");
    assert_eq!(read(&db, |tx| tx.count(Table::Tenants, &[])).unwrap(), 1);
}

/// The database itself refuses a row that breaks a table's check, whatever wrote it, and keeps
/// nothing of the transaction: a template name's settled form at a level that cannot hold it.
#[test]
fn a_row_that_breaks_a_check_is_refused_and_nothing_of_the_transaction_stays() {
    let db = SqliteDatabase::open_in_memory(clock()).unwrap();
    let name = |name: &str, level: Option<&str>, disk: i64, memory: i64| {
        Row::new(
            Table::TemplateNames,
            vec![
                Value::text("t0a1b2c3"),
                Value::text(name),
                Value::opt_text(level),
                Value::Int(disk),
                Value::Int(memory),
                Value::Int(1),
                Value::text("art1-t0a1b2c3-v1"),
                Value::Null,
                Value::Int(1),
            ],
        )
        .unwrap()
    };
    let kept = [
        (Some("disk"), 1, 0),
        (Some("full"), 1, 1),
        (Some("hot"), 0, 0),
        (None, 0, 0),
    ];
    for (i, (level, disk, memory)) in kept.into_iter().enumerate() {
        write(&db, |tx| {
            tx.insert(&name(&format!("kept-{i}"), level, disk, memory))
        })
        .unwrap();
    }
    let refused = [
        (Some("hot"), 1, 0),
        (Some("head"), 1, 0),
        (None, 1, 0),
        (Some("disk"), 0, 1),
        (None, 0, 1),
        (Some("full"), 2, 0),
    ];
    for (level, disk, memory) in refused {
        let error = write(&db, |tx| {
            tx.insert(&name("first", Some("full"), 0, 0))?;
            tx.insert(&name("refused", level, disk, memory))
        })
        .unwrap_err();
        assert!(
            matches!(&error, StoreError::Backend { reason, .. } if reason.contains("CHECK constraint")),
            "{level:?} {disk} {memory}: {error:?}"
        );
    }
    // An update that breaks the check is refused as well.
    let error = write(&db, |tx| tx.update(&name("kept-2", Some("hot"), 1, 0))).unwrap_err();
    assert!(
        matches!(&error, StoreError::Backend { reason, .. } if reason.contains("CHECK constraint")),
        "{error:?}"
    );
    assert_eq!(
        read(&db, |tx| tx.count(Table::TemplateNames, &[])).unwrap(),
        kept.len() as i64
    );
}

#[test]
fn a_column_moves_in_place() {
    let db = SqliteDatabase::open_in_memory(clock()).unwrap();
    write(&db, |tx| tx.insert(&tenant_row("aaaaaaaa", "one", 1))).unwrap();
    let after = write(&db, |tx| {
        tx.add(
            Table::Tenants,
            &[Value::text("aaaaaaaa")],
            "policy_stamp",
            5,
        )
    })
    .unwrap();
    assert_eq!(after, Some(5));
    let after = write(&db, |tx| {
        tx.add(
            Table::Tenants,
            &[Value::text("aaaaaaaa")],
            "policy_stamp",
            -2,
        )
    })
    .unwrap();
    assert_eq!(after, Some(3));
    let none = write(&db, |tx| {
        tx.add(
            Table::Tenants,
            &[Value::text("zzzzzzzz")],
            "policy_stamp",
            1,
        )
    })
    .unwrap();
    assert_eq!(none, None);
}

#[test]
fn each_write_takes_the_next_stamp_once_and_the_horizon_is_the_counter() {
    let db = SqliteDatabase::open_in_memory(clock()).unwrap();
    let first = write(&db, |tx| {
        let a = tx.stamp()?;
        let b = tx.stamp()?;
        assert_eq!(a, b);
        Ok(a)
    })
    .unwrap();
    let second = write(&db, |tx| tx.stamp()).unwrap();
    assert_eq!(second, first + 1);
    let horizon = read(&db, |tx| tx.horizon()).unwrap();
    assert_eq!(horizon.stamp, second);
    // A failed write gives its stamp back.
    let _ = write(&db, |tx| {
        tx.stamp()?;
        crate::error::refuse::<()>(crate::error::Refusal::Gone, "no")
    });
    assert_eq!(read(&db, |tx| tx.horizon()).unwrap(), horizon);
}

#[test]
fn the_clock_is_read_once_per_transaction() {
    let clock = clock();
    let db = SqliteDatabase::open_in_memory(clock.clone()).unwrap();
    let (a, b) = write(&db, |tx| {
        let a = tx.now_ms()?;
        clock.advance(500);
        let b = tx.now_ms()?;
        Ok((a, b))
    })
    .unwrap();
    assert_eq!(a, b);
    let c = read(&db, |tx| tx.now_ms()).unwrap();
    assert_eq!(c, a + 500);
}

#[test]
fn a_wrapped_database_runs_the_same_transactions() {
    let db = Database::Sqlite(SqliteDatabase::open_in_memory(clock()).unwrap());
    assert_eq!(db.backend(), "sqlite");
    db.drop_idle();
    let mut seen = 0;
    db.transaction_by(Access::Write, None, &mut |tx| {
        assert_eq!(tx.access(), Access::Write);
        tx.insert(&tenant_row("aaaaaaaa", "one", 1))?;
        seen += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(seen, 1);
}

#[test]
fn every_declared_table_is_created_with_its_indexes() {
    let db = SqliteDatabase::open_in_memory(clock()).unwrap();
    let conn = db.conn.lock();
    for table in Table::ALL {
        let def = table.def();
        let n: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [def.name],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "{}", def.name);
        for index in def.indexes {
            let n: i64 = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
                    [index.name],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "{}", index.name);
        }
    }
}

#[test]
fn a_read_only_database_is_unavailable_and_a_value_of_another_type_is_a_defect() {
    let db = SqliteDatabase::open_in_memory(clock()).unwrap();
    db.conn
        .lock()
        .execute_batch("PRAGMA query_only=ON")
        .unwrap();
    // What a write meets once the file system went read-only after a disk error: it succeeds after
    // the operator acted.
    let error = write(&db, |tx| tx.insert(&tenant_row("aaaaaaaa", "a", 1))).unwrap_err();
    assert!(matches!(error, StoreError::Unavailable { .. }), "{error:?}");
    let conn = db.conn.lock();
    conn.execute_batch(
        "PRAGMA query_only=OFF; PRAGMA foreign_keys=OFF; DROP TABLE tenants;
         CREATE TABLE tenants AS SELECT
           'bbbbbbbb' AS tenant_id, x'ff' AS name, 1 AS created_at, 0 AS policy_stamp",
    )
    .unwrap();
    drop(conn);
    let error = write(&db, |tx| tx.select(&Select::from(Table::Tenants))).unwrap_err();
    assert!(matches!(error, StoreError::Invariant { .. }), "{error:?}");
    assert!(!error.reruns() && !error.retryable());
}
