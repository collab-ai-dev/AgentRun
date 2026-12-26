use std::sync::Arc;

use super::*;
use crate::backend::sqlite::SqliteDatabase;
use crate::backend::{Access, Database, ManualClock};
use crate::call::{CallBounds, Store};

fn named(name: &str) -> TenantRegistration {
    TenantRegistration {
        name: name.to_owned(),
    }
}

/// A tenant's objects are named by its ID, so an ID that is taken is never given out again.
#[test]
fn a_tenant_id_that_is_taken_is_drawn_again_eight_times_at_most() {
    let db = SqliteDatabase::open_in_memory(Arc::new(ManualClock::new(1))).unwrap();
    let store = Store::new(Database::Sqlite(db), CallBounds::default());
    let drawn = |name: &str, ids: &[&str]| {
        let draws = std::cell::Cell::new(0);
        let registered = store.call_blocking(Access::Write, &|tx| {
            draws.set(0);
            register_drawn(tx, &named(name), || {
                let id = ids[draws.get() % ids.len()];
                draws.set(draws.get() + 1);
                TenantId::parse(id).ok()
            })
        });
        (registered.map(|r| r.record.tenant_id), draws.get())
    };
    let (first, draws) = drawn("one", &["aaaaaaaa"]);
    assert_eq!((first.unwrap().as_str(), draws), ("aaaaaaaa", 1));
    let (second, draws) = drawn("two", &["aaaaaaaa", "bbbbbbbb"]);
    assert_eq!((second.unwrap().as_str(), draws), ("bbbbbbbb", 2));
    let (refused, draws) = drawn("three", &["aaaaaaaa", "bbbbbbbb"]);
    let refused = refused.unwrap_err();
    assert_eq!(refused.refusal(), Some(Refusal::LifecycleConflict));
    assert_eq!(draws, 8);
    // Nothing is left of it: the name is free.
    let (third, _) = drawn("three", &["cccccccc"]);
    assert_eq!(third.unwrap(), "cccccccc");
}
