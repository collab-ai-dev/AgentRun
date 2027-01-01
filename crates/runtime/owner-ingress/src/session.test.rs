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
    permit.bind(Some(run(1, 1))).unwrap();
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
    assert_eq!(sessions.bind(Some(run(1, 1))).unwrap_err(), NotBound::Moved);
    assert!(!new.is_cancelled());
    sessions.end();
    assert!(new.is_cancelled());
    assert_eq!(sessions.bind(Some(run(2, 2))).unwrap_err(), NotBound::Moved);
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

/// A route of the sandbox of these tests, in `state`.
fn route(state: Lifecycle) -> Route {
    crate::support::in_state(
        crate::support::running(crate::support::sandbox(1), run(1, 1)),
        state,
    )
}

#[tokio::test(start_paused = true)]
async fn an_idle_sandbox_holds_its_new_sessions_until_its_route_says_what_became_of_the_pause() {
    let limits = Arc::new(SessionLimits::new(8, 8));
    let sessions = Arc::new(SandboxSessions::new(
        Some(run(1, 1)),
        &CancellationToken::new(),
    ));
    let binds = || sessions.bind(Some(run(1, 1))).map(drop);
    // One that is busy holds nothing.
    let open = limits.reserve(&sessions, 1, Counts::Activity).unwrap();
    assert_eq!(sessions.hold_if_idle(), Some(Ok(())));
    assert_eq!((binds(), sessions.hold()), (Ok(()), None));
    drop(open);

    // No route comes: the hold ends by itself.
    assert!(matches!(sessions.hold_if_idle(), Some(Err(_))));
    assert_eq!(binds(), Err(NotBound::Held));
    assert_eq!(
        sessions.hold().unwrap().until,
        Some(Instant::now() + PAUSE_COMES)
    );
    tokio::time::advance(PAUSE_COMES).await;
    assert_eq!((binds(), sessions.hold()), (Ok(()), None));

    // The pause is given up: the route is stated again.
    sessions.hold_if_idle();
    sessions.hold_as(&route(Lifecycle::Running));
    assert_eq!((binds(), sessions.hold()), (Ok(()), None));

    // It runs for as long as it takes, and a guest that runs on from it is held until it is whole.
    sessions.hold_if_idle();
    sessions.hold_as(&route(Lifecycle::Pausing));
    tokio::time::advance(PAUSE_COMES * 2).await;
    assert_eq!(sessions.hold(), Some(Hold { until: None }));
    let mut held = route(Lifecycle::Running);
    held.data_plane = crate::route::DataPlane::Held;
    sessions.hold_as(&held);
    assert_eq!(binds(), Err(NotBound::Held));
    for ends in [Lifecycle::Running, Lifecycle::PausedLocalReady] {
        sessions.hold_if_idle();
        sessions.hold_as(&route(Lifecycle::Pausing));
        sessions.hold_as(&route(ends));
        assert_eq!((binds(), sessions.hold()), (Ok(()), None), "{ends:?}");
    }
    // A pause that nobody asked about holds nothing.
    sessions.hold_as(&route(Lifecycle::Pausing));
    assert_eq!(sessions.hold(), None);
    // Nor does another run, whose route says nothing of it.
    sessions.hold_if_idle();
    sessions.follow(Some(run(2, 2)));
    assert!(sessions.bind(Some(run(2, 2))).is_ok());
}

/// A session and the ask at the same moment: one of the two sees the other.
#[test]
fn a_session_is_either_counted_by_the_ask_or_held_by_it() {
    let limits = Arc::new(SessionLimits::new(8, 8));
    let (mut counted, mut held) = (0, 0);
    for round in 0..2_000 {
        let sessions = Arc::new(SandboxSessions::new(
            Some(run(1, 1)),
            &CancellationToken::new(),
        ));
        let start = std::sync::Barrier::new(2);
        let (bound, activity) = std::thread::scope(|threads| {
            let opener = threads.spawn(|| {
                start.wait();
                let mut permit = limits.reserve(&sessions, 1, Counts::Activity).unwrap();
                let bound = permit.bind(Some(run(1, 1)));
                (permit, bound)
            });
            start.wait();
            // Each side is first in some of the rounds.
            for _ in 0..round % 64 {
                std::hint::spin_loop();
            }
            let activity = sessions.hold_if_idle();
            let (permit, bound) = opener.join().unwrap();
            drop(permit);
            (bound, activity)
        });
        match (bound, activity) {
            (Ok(()), Some(Ok(()))) => counted += 1,
            (Err(NotBound::Held), None | Some(Err(_))) => held += 1,
            other => panic!("round {round}: {other:?}"),
        }
    }
    println!("{counted} counted, {held} held");
}
