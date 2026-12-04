use std::sync::Arc;

use agentrun_identity::{ObjectDigest, Uuid};

use super::*;
use crate::backend::sqlite::SqliteDatabase;
use crate::backend::{Access, Database, ManualClock};
use crate::call::run;

fn database() -> Database {
    Database::Sqlite(SqliteDatabase::open_in_memory(Arc::new(ManualClock::new(1_000))).unwrap())
}

fn name(seed: u8) -> ObjectName {
    ObjectName::Content(ObjectDigest::from_bytes([seed; 32]))
}

/// A UUIDv7 copy ID minted at `ms`.
fn copy(ms: u64, tail: u8) -> CopyId {
    let mut bytes = [tail; 16];
    bytes[..6].copy_from_slice(&ms.to_be_bytes()[2..]);
    bytes[6] = 0x70 | (tail & 0x0f);
    bytes[8] = 0x80 | (tail & 0x3f);
    CopyId::from_uuid(Uuid::from_bytes(bytes))
}

fn row(db: &Database, origin: &str, key: &str, object: &str, state: &str) {
    let (origin, key, object, state) = (
        origin.to_owned(),
        key.to_owned(),
        object.to_owned(),
        state.to_owned(),
    );
    run(db, Access::Write, &|tx| {
        tx.insert(&Row::new(
            Table::ArtifactCopies,
            vec![
                Value::text(&origin),
                Value::text(&key),
                Value::text(&object),
                Value::Null,
                Value::text(&state),
            ],
        )?)
    })
    .unwrap();
}

fn ask(db: &Database, origin: &str, names: &[ObjectName]) -> Vec<Option<String>> {
    let request = OriginCopiesRequest {
        names: names.iter().map(ToString::to_string).collect(),
    };
    let answer = run(db, Access::Read, &|tx| present(tx, origin, &request)).unwrap();
    assert_eq!(answer.copies.len(), names.len());
    for (item, name) in answer.copies.iter().zip(names) {
        assert_eq!(
            item.name,
            name.to_string(),
            "answers keep the request's order"
        );
    }
    answer.copies.into_iter().map(|item| item.copy).collect()
}

#[test]
fn a_name_answers_its_newest_present_copy_on_its_origin_alone() {
    let db = database();
    let (a, b, c) = (name(1), name(2), name(3));
    let (old, new) = (copy(1_000, 1), copy(2_000, 2));
    for (key, state) in [
        (copy_key(&a.to_string(), &old), "present"),
        (copy_key(&a.to_string(), &new), "present"),
        (copy_key(&b.to_string(), &new), "condemned"),
        (copy_key(&b.to_string(), &old), "deleted"),
    ] {
        let object = key
            .strip_prefix("objects/")
            .and_then(|k| k.split_once('.'))
            .map(|(object, _)| object.to_owned())
            .unwrap();
        row(&db, "o1", &key, &object, state);
    }
    row(
        &db,
        "o2",
        &copy_key(&c.to_string(), &old),
        &c.to_string(),
        "present",
    );
    assert_eq!(
        ask(&db, "o1", &[c, b, a]),
        vec![None, None, Some(new.to_string())],
        "absent, condemned or deleted, and the newest present copy"
    );
    assert_eq!(ask(&db, "o2", &[c]), vec![Some(old.to_string())]);
}

#[test]
fn an_object_a_condemnation_took_whole_answers_none() {
    let db = database();
    let a = name(4);
    let present_copy = copy(5_000, 3);
    row(
        &db,
        "o1",
        &copy_key(&a.to_string(), &present_copy),
        &a.to_string(),
        "present",
    );
    row(
        &db,
        "o1",
        &format!("blobs/{a}"),
        &a.to_string(),
        "condemned",
    );
    assert_eq!(ask(&db, "o1", &[a]), vec![None]);
    // A kept object's row is present again: its copies answer.
    run(&db, Access::Write, &|tx| {
        let mut row = tx
            .get(
                Table::ArtifactCopies,
                &[Value::text("o1"), Value::text(format!("blobs/{a}"))],
                Lock::Update,
            )?
            .unwrap();
        row.set("state", "present")?;
        tx.update(&row)
    })
    .unwrap();
    assert_eq!(ask(&db, "o1", &[a]), vec![Some(present_copy.to_string())]);
}

#[test]
fn a_row_that_names_no_copy_of_the_name_is_ignored() {
    let db = database();
    let a = name(5);
    row(
        &db,
        "o1",
        &format!("objects/{a}.not-a-copy"),
        &a.to_string(),
        "present",
    );
    row(
        &db,
        "o1",
        &format!("objects/{a}"),
        &a.to_string(),
        "present",
    );
    assert_eq!(ask(&db, "o1", &[a]), vec![None]);
}

#[test]
fn a_lookup_names_object_names_within_its_bound() {
    let db = database();
    for names in [
        Vec::new(),
        vec!["sha256:nothex".to_owned()],
        vec!["blobs/sha256:00".to_owned()],
        (0..=MAX_NAMES)
            .map(|i| {
                ObjectName::Content(ObjectDigest::from_bytes(
                    [u8::try_from(i % 251).unwrap(); 32],
                ))
                .to_string()
            })
            .collect(),
    ] {
        let request = OriginCopiesRequest { names };
        let refused = run(&db, Access::Read, &|tx| present(tx, "o1", &request)).unwrap_err();
        assert_eq!(
            refused.refusal(),
            Some(Refusal::InvalidRequest),
            "{refused}"
        );
    }
}

#[test]
fn many_names_are_read_in_chunks_and_answered_in_order() {
    let db = database();
    let names: Vec<ObjectName> = (0..1_200u32)
        .map(|i| {
            let mut bytes = [0u8; 32];
            bytes[..4].copy_from_slice(&i.to_be_bytes());
            ObjectName::Content(ObjectDigest::from_bytes(bytes))
        })
        .collect();
    let held = copy(9_000, 7);
    for name in names.iter().step_by(100) {
        row(
            &db,
            "o1",
            &copy_key(&name.to_string(), &held),
            &name.to_string(),
            "present",
        );
    }
    let answers = ask(&db, "o1", &names);
    for (i, answer) in answers.iter().enumerate() {
        assert_eq!(answer.is_some(), i % 100 == 0, "name {i}");
    }
}

#[test]
fn recording_a_present_copy_is_idempotent_and_never_revives_a_condemned_one() {
    let db = database();
    let a = name(6);
    let first = copy(1_000, 4);
    for _ in 0..2 {
        run(&db, Access::Write, &|tx| {
            record_present(tx, "o1", &a.to_string(), &first, "art")
        })
        .unwrap();
    }
    assert_eq!(ask(&db, "o1", &[a]), vec![Some(first.to_string())]);
    let condemned = copy(2_000, 5);
    row(
        &db,
        "o1",
        &copy_key(&a.to_string(), &condemned),
        &a.to_string(),
        "condemned",
    );
    let refused = run(&db, Access::Write, &|tx| {
        record_present(tx, "o1", &a.to_string(), &condemned, "art")
    })
    .unwrap_err();
    assert_eq!(refused.refusal(), Some(Refusal::LifecycleConflict));
}

fn bound(name: &ObjectName, copy: &CopyId, new: bool) -> ObjectCopyRef {
    ObjectCopyRef {
        name: name.to_string(),
        copy: copy.to_string(),
        new: Some(new),
    }
}

#[test]
fn a_transition_binds_its_new_copies_present_and_refuses_a_reused_one_not_present() {
    let db = database();
    let (a, b) = (name(1), name(2));
    let (first, second) = (copy(1_000, 1), copy(2_000, 2));
    // A new copy gets a present row; binding it again keeps it.
    for _ in 0..2 {
        run(&db, Access::Write, &|tx| {
            bind(tx, "origin-a", &[bound(&a, &first, true)], "art-1")
        })
        .unwrap();
    }
    assert_eq!(ask(&db, "origin-a", &[a]), vec![Some(first.to_string())]);
    // A reused copy that is present binds; one with no row, or condemned, refuses.
    run(&db, Access::Write, &|tx| {
        bind(tx, "origin-a", &[bound(&a, &first, false)], "art-2")
    })
    .unwrap();
    assert!(
        run(&db, Access::Write, &|tx| {
            bind(tx, "origin-a", &[bound(&b, &second, false)], "art-2")
        })
        .is_err()
    );
    row(
        &db,
        "origin-a",
        &copy_key(&b.to_string(), &second),
        &b.to_string(),
        "condemned",
    );
    assert!(
        run(&db, Access::Write, &|tx| {
            bind(tx, "origin-a", &[bound(&b, &second, true)], "art-3")
        })
        .is_err(),
        "a condemned copy never comes back"
    );
    // One object bound twice, and a copy that is no UUID, refuse.
    assert!(
        run(&db, Access::Write, &|tx| {
            bind(
                tx,
                "origin-a",
                &[bound(&a, &first, true), bound(&a, &second, true)],
                "art-4",
            )
        })
        .is_err()
    );
    let bad = ObjectCopyRef {
        name: a.to_string(),
        copy: "c1".to_owned(),
        new: Some(true),
    };
    assert!(
        run(&db, Access::Write, &|tx| bind(
            tx,
            "origin-a",
            std::slice::from_ref(&bad),
            "art-5"
        ))
        .is_err()
    );
}
