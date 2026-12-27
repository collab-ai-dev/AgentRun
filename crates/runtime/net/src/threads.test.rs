use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

thread_local! {
    static ENTERED: Cell<bool> = const { Cell::new(false) };
}

#[test]
fn each_job_enters_the_hub_first() {
    let entries = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&entries);
    let threads = HubThreads::with_entry(Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        ENTERED.with(|entered| entered.set(true));
        Ok(())
    }));
    for n in 1..=3 {
        // A job that leaves its thread elsewhere troubles no other.
        assert!(
            threads
                .run(|| ENTERED.with(|at| at.replace(false)))
                .unwrap()
        );
        assert_eq!(entries.load(Ordering::SeqCst), n);
    }
    assert!(!ENTERED.with(Cell::get));
}

#[test]
fn a_job_that_cannot_enter_or_does_not_end_is_an_error_of_its_own() {
    let refused = Arc::new(AtomicUsize::new(1));
    let left = Arc::clone(&refused);
    let threads = HubThreads::with_entry(Arc::new(move || {
        let less = |left: usize| left.checked_sub(1);
        match left.fetch_update(Ordering::SeqCst, Ordering::SeqCst, less) {
            Ok(_) => ChannelSnafu {
                reason: "no namespace",
            }
            .fail(),
            Err(_) => Ok(()),
        }
    }));
    let error = threads.run(|| 1).unwrap_err();
    assert!(error.to_string().contains("no namespace"), "{error}");
    let error = threads.run(|| panic!("a job of a test")).unwrap_err();
    assert!(
        error.to_string().contains("ended before its answer"),
        "{error}"
    );
    assert_eq!(threads.run(|| 7).unwrap(), 7);
}
