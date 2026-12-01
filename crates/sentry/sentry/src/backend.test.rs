use agentrun_sentry_control::{CapabilitySets, Rlimit, SeccompFilter, TerminalSize};

use super::*;

#[test]
fn a_spawn_becomes_the_kernel_s_request() {
    let s = Spawn {
        argv: vec![b"/bin/sh".to_vec()],
        cwd: "/w".into(),
        uid: 5,
        umask: Some(0o7777),
        oom_score_adj: Some(-5000),
        rlimits: vec![Rlimit {
            resource: 7,
            soft: 10,
            hard: 20,
        }],
        seccomp: Some(SeccompFilter {
            program: vec![0; 8],
            log: true,
        }),
        ..Spawn::default()
    };
    let r = spawn_request(&s, Vec::new()).unwrap();
    assert_eq!(r.cwd, b"/w");
    assert_eq!(r.umask, Some(0o777));
    assert_eq!(r.oom_score_adj, Some(-1000));
    assert_eq!(r.rlimits, vec![(7, 10, 20)]);
    assert_eq!(r.seccomp, Some((vec![0; 8], true)));
}

#[test]
fn bad_limits_and_capability_sets_are_refused() {
    let limit = |resource, soft, hard| Spawn {
        rlimits: vec![Rlimit {
            resource,
            soft,
            hard,
        }],
        ..Spawn::default()
    };
    assert_eq!(spawn_request(&limit(16, 0, 0), vec![]).err(), Some(22));
    assert_eq!(spawn_request(&limit(1, 2, 1), vec![]).err(), Some(22));
    let caps = |effective, permitted, inheritable, ambient| Spawn {
        capabilities: Some(CapabilitySets {
            bounding: u64::MAX,
            effective,
            permitted,
            inheritable,
            ambient,
        }),
        ..Spawn::default()
    };
    assert_eq!(spawn_request(&caps(2, 1, 0, 0), vec![]).err(), Some(22));
    assert_eq!(spawn_request(&caps(1, 1, 0, 1), vec![]).err(), Some(22));
    assert!(spawn_request(&caps(1, 3, 2, 2), vec![]).is_ok());
    let term = Spawn {
        terminal: Some(TerminalSize {
            rows: 1,
            columns: 1,
        }),
        ..Spawn::default()
    };
    // A terminal spawn takes exactly its two pipes.
    assert_eq!(spawn_request(&term, vec![]).err(), Some(22));
    assert_eq!(
        check_period(Duration::from_secs(180)),
        Duration::from_secs(45)
    );
}
