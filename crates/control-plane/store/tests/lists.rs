//! The operations over many rows, on both databases: one statement whatever the list's length, and
//! no order of two writers that ends in a circle.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_store::backend::{Cond, Lock, Of, Row, Select, Tx, Value};
use agentrun_cp_store::metrics::{METRICS, RerunCause};
use agentrun_cp_store::schema::Table;
use support::*;

fn copy(key: &str, state: &str) -> Row {
    let object = key.split('.').next().unwrap();
    Row::new(
        Table::ArtifactCopies,
        vec![
            "origin-a".into(),
            key.into(),
            object.into(),
            Value::Null,
            state.into(),
            Value::Null,
            Value::Int(1),
        ],
    )
    .unwrap()
}

fn keys(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|r| r.text("copy_key").unwrap()).collect()
}

fn list(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| Value::text(*n)).collect()
}

#[test]
fn rows_are_inserted_read_and_changed_as_lists() {
    let h = Harness::new();
    let odd = "it's \"an\" ö, {\\} 名";
    h.write(|tx| {
        assert_eq!(tx.insert_all(Table::ArtifactCopies, &[])?, 0);
        let rows = [
            copy("a.1", "present"),
            copy("a.1", "deleted"),
            copy(odd, "present"),
        ];
        assert_eq!(tx.insert_all(Table::ArtifactCopies, &rows)?, 2);
        // A row that is there stays as it is.
        let rows = [copy("a.1", "condemned"), copy("a.2", "condemned")];
        assert_eq!(tx.insert_all(Table::ArtifactCopies, &rows)?, 1);
        assert!(!tx.insert_new(&copy("a.2", "present"))?);
        Ok(())
    })
    .unwrap();
    let named = |names: &[&str]| {
        h.read(|tx| {
            tx.select(
                &Select::from(Table::ArtifactCopies)
                    .when(Cond::In("copy_key", list(names)))
                    .asc("copy_key"),
            )
        })
        .unwrap()
    };
    assert!(named(&[]).is_empty());
    assert_eq!(keys(&named(&[odd])), [odd]);
    assert_eq!(named(&[odd])[0].opt_text("artifact_id").unwrap(), None);
    let both = named(&["a.2", "a.1", "a.1", "none"]);
    assert_eq!(keys(&both), ["a.1", "a.2"]);
    assert_eq!(both[0].text("state").unwrap(), "present");
    h.write(|tx| {
        let changed = tx.update_where(
            Table::ArtifactCopies,
            &[
                Cond::In("copy_key", list(&["a.1", "a.2", odd])),
                Cond::Eq("state", "present".into()),
            ],
            &[("state", "deleted".into()), ("artifact_id", "x".into())],
        )?;
        assert_eq!(changed, 2);
        assert_eq!(
            tx.update_where(
                Table::ArtifactCopies,
                &[Cond::In("copy_key", Vec::new())],
                &[("state", "present".into())]
            )?,
            0
        );
        let deleted = Select::from(Table::ArtifactCopies)
            .when(Cond::Eq("state", "deleted".into()))
            .asc("copy_key")
            .limit(5)
            .lock(Lock::Update);
        assert_eq!(tx.pluck(&deleted, "copy_key")?, list(&["a.1", odd]));
        let objects = tx.distinct(Table::ArtifactCopies, "object", &[])?;
        assert_eq!(objects.len(), 2);
        // The rows of one table whose column is among another's.
        let within = [Cond::Within(
            "tenant_id",
            Of {
                table: Table::ArtifactCopies,
                column: "object",
                filter: vec![Cond::Eq("state", "deleted".into())],
            },
        )];
        assert_eq!(tx.count(Table::Tenants, &within)?, 0);
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_list_of_any_length_is_one_statement() {
    let h = Harness::new();
    for n in [1, 10, 4_096] {
        let rows: Vec<Row> = (0..n)
            .map(|i| copy(&format!("n{n}.{i:05}"), "present"))
            .collect();
        let names: Vec<Value> = rows.iter().map(|r| r.values()[1].clone()).collect();
        h.write(|tx| {
            let before = tx.statements();
            tx.insert_all(Table::ArtifactCopies, &rows)?;
            let read = tx.select(
                &Select::from(Table::ArtifactCopies)
                    .when(Cond::In("copy_key", names.clone()))
                    .lock(Lock::Share),
            )?;
            assert_eq!(read.len(), n);
            assert_eq!(tx.statements() - before, 2);
            Ok(())
        })
        .unwrap();
    }
}

/// Two writers whose lists overlap, given in opposite orders, sort them: neither waits for the
/// other in a circle, so no call runs again.
#[test]
fn sorted_lists_never_meet_in_a_circle() {
    let h = Harness::new();
    let before = METRICS.reruns_total.get(RerunCause::Contended);
    for round in 0..50 {
        let results = h.race(4, |i, tx: &mut dyn Tx| {
            let mut names: Vec<usize> = (0..64).map(|n| (n * (i + 1)) % 64).collect();
            names.sort_unstable();
            names.dedup();
            let rows: Vec<Row> = names
                .iter()
                .map(|n| copy(&format!("r{round}.{n:03}"), "present"))
                .collect();
            tx.insert_all(Table::ArtifactCopies, &rows)?;
            let locked = Select::from(Table::ArtifactCopies)
                .when(Cond::In(
                    "copy_key",
                    rows.iter().map(|r| r.values()[1].clone()).collect(),
                ))
                .asc("copy_key")
                .lock(Lock::Update);
            assert_eq!(tx.select(&locked)?.len(), rows.len());
            Ok(())
        });
        assert!(results.iter().all(Result::is_ok), "{results:?}");
    }
    assert_eq!(METRICS.reruns_total.get(RerunCause::Contended), before);
}
