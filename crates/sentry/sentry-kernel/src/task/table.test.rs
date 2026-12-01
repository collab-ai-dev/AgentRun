use std::sync::Arc;

use super::*;
use crate::fs;
use crate::lock::Slot;
use crate::mm;
use crate::task::{Credentials, PidNamespace, ProcessInit, ProcessState, Rlimits, ThreadInit};

fn process(id: i32, pgid: i32, sid: i32) -> Arc<Process> {
    Process::new(ProcessInit {
        id,
        pidns: PidNamespace::first(),
        creds: Arc::new(Credentials::root()),
        state: ProcessState::new(pgid, sid, Rlimits::default()),
        mm: mm::ProcessPart::default(),
    })
}

fn thread(id: i32) -> Arc<Thread> {
    Thread::new(ThreadInit {
        id,
        process: std::sync::Weak::new(),
        start_ns: 0,
        creds: Arc::new(Credentials::root()),
        fs: fs::ThreadPart {
            files: Slot::new(Arc::new(fs::FdTable::default())),
            context: Slot::new(Arc::new(fs::FsContext::new(
                b"/".to_vec(),
                None,
                0o022,
                Arc::new(fs::View::empty()),
            ))),
        },
    })
}

#[test]
fn ids_start_at_two_and_rise() {
    let mut t = Table::new();
    assert_eq!(t.new_id(), Some(2));
    assert_eq!(t.new_id(), Some(3));
    assert_eq!(t.last_id(), 3);
    assert!(!t.wrapped());
}

#[test]
fn a_failed_clone_gives_its_id_back() {
    let mut t = Table::new();
    let id = t.new_id();
    assert_eq!(id, Some(2));
    t.give_back(2);
    assert_eq!(t.new_id(), Some(2));
    // An ID that is not the last one given is not given back.
    let _ = t.new_id();
    t.give_back(2);
    assert_eq!(t.new_id(), Some(4));
}

#[test]
fn the_counter_wraps_and_skips_live_ids() {
    let mut t = Table::new();
    t.set_next(ID_WRAP - 1, false);
    assert_eq!(t.new_id(), Some(ID_WRAP - 1));
    assert!(t.wrapped());
    t.insert_process(process(2, 2, 2));
    t.insert_thread(thread(2));
    t.insert_thread(thread(3));
    assert_eq!(t.new_id(), Some(4));
}

#[test]
fn after_the_wrap_a_new_id_skips_a_live_group_and_a_live_session() {
    let mut t = Table::new();
    // Process 9 lives in group 4 and session 5, which no task holds as its own ID.
    t.insert_process(process(9, 4, 5));
    t.set_next(4, true);
    assert_eq!(t.new_id(), Some(6));
    // Before the wrap no such ID can come again, so none is skipped.
    t.set_next(4, false);
    assert_eq!(t.new_id(), Some(4));
}

#[test]
fn the_table_counts_its_ids() {
    let mut t = Table::new();
    let p = process(2, 2, 2);
    // A spawn enters the process, then its first thread under the same ID.
    t.insert_process(Arc::clone(&p));
    assert_eq!((t.in_use(), t.process_only()), (1, 1));
    t.insert_thread(thread(2));
    assert_eq!((t.in_use(), t.process_only()), (1, 0));
    t.insert_thread(thread(3));
    assert_eq!(t.in_use(), 2);
    // The leader ends before the others: its ID stays the process's.
    assert!(t.remove_thread(2).is_some());
    assert_eq!((t.in_use(), t.process_only()), (2, 1));
    assert!(t.remove_thread(3).is_some());
    // A zombie holds its ID until it is reaped.
    assert_eq!((t.in_use(), t.process_only()), (1, 1));
    assert!(t.remove_process(2).is_some());
    assert_eq!((t.in_use(), t.process_only()), (0, 0));
    assert!(t.remove_process(2).is_none());
    assert!(t.remove_thread(2).is_none());
}

#[test]
fn no_id_past_the_task_bound() {
    let mut t = Table::new();
    for _ in 0..TASK_LIMIT - 1 {
        t.keep_traced();
    }
    assert!(t.new_id().is_some());
    t.keep_traced();
    assert_eq!(t.in_use(), TASK_LIMIT);
    assert_eq!(t.new_id(), None);
    t.release_traced();
    assert!(t.new_id().is_some());
}
