use std::sync::Arc;

use super::*;
use crate::support::run;

#[test]
fn both_bounds_refuse_and_a_dropped_permit_gives_its_places_back() {
    let limits = Arc::new(SessionLimits::new(3, 2));
    let first = Arc::new(SandboxSessions::new(None, &CancellationToken::new()));
    let second = Arc::new(SandboxSessions::new(None, &CancellationToken::new()));
    let a = limits.reserve(&first, 1, Counts::Activity).unwrap();
    let _b = limits.reserve(&first, 1, Counts::Activity).unwrap();
    assert_eq!(
        limits.reserve(&first, 1, Counts::Activity).unwrap_err(),
        LimitHit::Sandbox
    );
    let _c = limits.reserve(&second, 1, Counts::Activity).unwrap();
    assert_eq!(
        limits.reserve(&second, 1, Counts::Activity).unwrap_err(),
        LimitHit::Node
    );
    assert_eq!(limits.open(), 3);
    drop(a);
    assert_eq!(limits.open(), 2);
    assert_eq!(first.open(), 1);
    assert!(limits.reserve(&second, 1, Counts::Activity).is_ok());
}

#[test]
fn another_run_ends_the_old_runs_sessions_and_the_same_run_keeps_them() {
    let limits = Arc::new(SessionLimits::new(10, 10));
    let sessions = Arc::new(SandboxSessions::new(
        Some(run(1, 1)),
        &CancellationToken::new(),
    ));
    let mut permit = limits.reserve(&sessions, 1, Counts::Activity).unwrap();
    assert!(permit.bind(Some(run(1, 1))));
    let ended = permit.ended();
    assert!(!sessions.follow(Some(run(1, 1))));
    assert!(!ended.is_cancelled());
    assert!(sessions.follow(Some(run(2, 2))));
    assert!(ended.is_cancelled());
}

#[test]
fn only_the_route_moves_a_sandbox_to_a_run_and_nothing_binds_once_it_went() {
    let sessions = SandboxSessions::new(Some(run(1, 1)), &CancellationToken::new());
    let old = sessions.bind(Some(run(1, 1))).unwrap();
    assert!(sessions.follow(Some(run(2, 2))));
    assert!(old.is_cancelled());
    let new = sessions.bind(Some(run(2, 2))).unwrap();
    // A request that read the route before it moved.
    assert!(sessions.bind(Some(run(1, 1))).is_none());
    assert!(!new.is_cancelled());
    sessions.end();
    assert!(new.is_cancelled());
    assert!(sessions.bind(Some(run(2, 2))).is_none());
}

#[test]
fn activity_is_busy_while_open_and_idle_since_the_last_close() {
    let limits = Arc::new(SessionLimits::new(10, 10));
    let sessions = Arc::new(SandboxSessions::new(None, &CancellationToken::new()));
    assert_eq!(sessions.activity(), None);
    let permit = limits.reserve(&sessions, 5, Counts::Activity).unwrap();
    assert_eq!(sessions.activity(), Some(Ok(())));
    drop(permit);
    match sessions.activity() {
        Some(Err(since)) => assert!(since >= 5),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_unbound_permit_is_never_ended() {
    let limits = Arc::new(SessionLimits::new(1, 1));
    let sessions = Arc::new(SandboxSessions::new(None, &CancellationToken::new()));
    let permit = limits.reserve(&sessions, 1, Counts::Activity).unwrap();
    sessions.end();
    assert!(!permit.ended().is_cancelled());
}

#[test]
fn a_question_about_the_sandbox_takes_a_place_and_is_no_activity() {
    let limits = Arc::new(SessionLimits::new(3, 1));
    let sessions = Arc::new(SandboxSessions::new(None, &CancellationToken::new()));
    let question = limits.reserve(&sessions, 1, Counts::Nothing).unwrap();
    assert_eq!(sessions.activity(), None);
    assert_eq!(
        limits.reserve(&sessions, 1, Counts::Activity).unwrap_err(),
        LimitHit::Sandbox
    );
    drop(question);
    assert_eq!(sessions.activity(), None);

    drop(limits.reserve(&sessions, 5, Counts::Activity).unwrap());
    let idle = sessions.activity().unwrap().unwrap_err();
    sessions.last_closed.store(7, Ordering::Release);
    drop(limits.reserve(&sessions, idle, Counts::Nothing).unwrap());
    assert_eq!(sessions.activity(), Some(Err(7)));
}
