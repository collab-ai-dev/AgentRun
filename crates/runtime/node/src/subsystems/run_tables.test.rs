#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_error::BoxError;

use super::{DerivedTable, ENTRY_BYTES, LayerPlace, MOST_BYTES, RunTables};

fn file(inode: u64) -> Vec<LayerPlace> {
    vec![LayerPlace::File {
        device: 1,
        inode,
        length: 4096,
        modified: (1, 0),
    }]
}

fn table(bytes: usize) -> DerivedTable {
    DerivedTable {
        encoded: vec![7; bytes],
        size: 1 << 20,
    }
}

#[test]
fn the_restores_of_one_moment_derive_a_table_once() {
    let tables = RunTables::default();
    let derived = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let found = tables.table(file(1), || {
                    derived.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    Ok(table(64))
                });
                assert_eq!(*found.unwrap(), table(64));
            });
        }
    });
    assert_eq!(derived.load(Ordering::SeqCst), 1);
    tables.table(file(2), || Ok(table(32))).unwrap();
    assert_eq!(
        tables.derived(),
        2,
        "other layers have a table of their own"
    );
}

#[test]
fn a_derivation_that_failed_is_made_again() {
    let tables = RunTables::default();
    let failed = || Err(BoxError::new(crate::EngineError::invalid("a torn layer")));
    tables.table(file(1), failed).unwrap_err();
    assert!(tables.known.lock().tables.is_empty());
    assert_eq!(*tables.table(file(1), || Ok(table(8))).unwrap(), table(8));
}

#[test]
fn what_is_kept_has_a_bound() {
    let tables = RunTables::default();
    let large = MOST_BYTES / 2 - ENTRY_BYTES;
    for inode in 0..5 {
        tables.table(file(inode), || Ok(table(large))).unwrap();
        let known = tables.known.lock();
        assert!(known.bytes <= MOST_BYTES && known.tables.len() <= 2);
        assert!(known.tables.contains_key(&file(inode)), "the newest stays");
    }
    // One larger than the bound is answered and not kept.
    let whole = tables.table(file(9), || Ok(table(MOST_BYTES))).unwrap();
    assert_eq!(whole.encoded.len(), MOST_BYTES);
    assert!(tables.known.lock().tables.is_empty());
}
