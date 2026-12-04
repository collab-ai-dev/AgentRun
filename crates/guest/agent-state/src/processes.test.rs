use std::sync::Arc;

use super::*;

fn table(live: usize, kept: usize) -> ProcessTable<&'static str> {
    ProcessTable::new(&AgentBounds {
        live_processes: live,
        exited_kept: kept,
        ..AgentBounds::DEFAULT
    })
}

#[test]
fn each_kind_numbers_its_processes_from_one() {
    let mut table = table(10, 10);
    let e1 = table.reserve(ProcessKind::Execution, None).unwrap();
    let s1 = table.reserve(ProcessKind::Session, None).unwrap();
    let e2 = table.reserve(ProcessKind::Execution, None).unwrap();
    assert_eq!((e1.id, s1.id, e2.id), (1, 1, 2));
    assert_eq!(table.running(), 3);
    table.insert(e1, Arc::new("one"));
    assert_eq!(table.get(e1).as_deref(), Some(&"one"));
    assert!(table.get(s1).is_none());
}

#[test]
fn a_name_runs_once() {
    let mut table = table(10, 10);
    let first = table.reserve(ProcessKind::Execution, Some("app")).unwrap();
    assert_eq!(
        table.reserve(ProcessKind::Execution, Some("app")),
        Err(Refusal::NameRunning(first))
    );
    assert_eq!(table.named("app"), Some(first));
    table.insert(first, Arc::new("app"));
    table.exited(first, Some("app"));
    assert_eq!(table.named("app"), None);
    let second = table.reserve(ProcessKind::Execution, Some("app")).unwrap();
    assert_eq!(second.id, 2);
}

#[test]
fn an_abandoned_start_gives_its_reservation_back() {
    let mut table = table(1, 10);
    let first = table.reserve(ProcessKind::Execution, Some("x")).unwrap();
    assert_eq!(
        table.reserve(ProcessKind::Session, None),
        Err(Refusal::Exhausted)
    );
    table.abandon(first, Some("x"));
    assert_eq!(table.running(), 0);
    assert!(table.reserve(ProcessKind::Execution, Some("x")).is_ok());
}

#[test]
fn live_processes_are_bounded_and_never_evicted() {
    let mut table = table(2, 1);
    let a = table.reserve(ProcessKind::Execution, None).unwrap();
    let b = table.reserve(ProcessKind::Execution, None).unwrap();
    table.insert(a, Arc::new("a"));
    table.insert(b, Arc::new("b"));
    assert_eq!(
        table.reserve(ProcessKind::Execution, None),
        Err(Refusal::Exhausted)
    );
    assert!(table.exited(a, None).is_empty());
    let c = table.reserve(ProcessKind::Execution, None).unwrap();
    table.insert(c, Arc::new("c"));
    // A second exit pushes the first exited record out; b still runs.
    let evicted = table.exited(c, None);
    assert_eq!(evicted.iter().map(|r| **r).collect::<Vec<_>>(), vec!["a"]);
    assert!(table.get(a).is_none());
    assert!(table.get(b).is_some());
    assert_eq!(
        table.exited_records().map(|r| **r).collect::<Vec<_>>(),
        vec!["c"]
    );
    assert_eq!(table.records().count(), 2);
    assert!(format!("{table:?}").contains("running: 1"));
}

#[test]
fn a_name_is_freed_only_by_its_own_process() {
    let mut table = table(10, 10);
    let first = table.reserve(ProcessKind::Execution, Some("n")).unwrap();
    table.exited(first, Some("n"));
    let second = table.reserve(ProcessKind::Execution, Some("n")).unwrap();
    // A late exit report of the first must not free the second's name.
    table.abandon(first, Some("n"));
    assert_eq!(table.named("n"), Some(second));
}
