use super::*;
use crate::frame::split;

fn full_spawn() -> Spawn {
    Spawn {
        argv: vec![b"/bin/sh".to_vec(), b"-c".to_vec(), b"echo a".to_vec()],
        envp: vec![b"PATH=/usr/bin:/bin".to_vec()],
        cwd: "/work".into(),
        uid: 1000,
        gid: 1000,
        groups: vec![4, 27],
        targets: vec![0, 1, 2],
        terminal: Some(TerminalSize {
            rows: 24,
            columns: 80,
        }),
        new_session: true,
        held: true,
        init: true,
        tied: true,
        capabilities: Some(CapabilitySets {
            bounding: 1,
            effective: 2,
            permitted: 3,
            inheritable: 4,
            ambient: 5,
        }),
        no_new_privs: true,
        umask: Some(0o7077),
        rlimits: vec![Rlimit {
            resource: 7,
            soft: 1024,
            hard: 4096,
        }],
        oom_score_adj: Some(-2000),
        seccomp: Some(SeccompFilter {
            program: vec![0; 16],
            log: true,
        }),
        read_only_paths: vec![b"/proc/sys".to_vec()],
        masked_paths: vec![b"/proc/kcore".to_vec()],
        new_pid_ns: true,
        pid_ns_of: Some(12),
    }
}

fn every_request() -> Vec<Request> {
    vec![
        Request::Hello { version: 8 },
        Request::Spawn(Box::default()),
        Request::Spawn(Box::new(full_spawn())),
        Request::Signal {
            pid: -5,
            signal: 9,
            group: true,
        },
        Request::Resize {
            pid: 3,
            rows: 50,
            columns: 132,
        },
        Request::List,
        Request::Metrics,
        Request::KillSession { session: 4 },
        Request::AddBind {
            path: "/mnt/data".into(),
            below: "data".into(),
        },
        Request::RemoveBind {
            path: "/mnt/data".into(),
        },
        Request::Release { pid: 7 },
        Request::Holders {
            path: "/mnt".into(),
            limit: 10,
        },
        Request::MetricsSet { switches: 3 },
        Request::Health,
        Request::Threads,
        Request::MemoryGuard { early_kill: false },
        Request::MemoryGuard { early_kill: true },
    ]
}

#[test]
fn every_request_round_trips() {
    for (i, request) in every_request().into_iter().enumerate() {
        let id = i as u32 + 1;
        let frame = request.encode(id);
        let Some((f, used)) = split(&frame).ok().flatten() else {
            panic!("{request:?} did not split");
        };
        assert_eq!(used, frame.len());
        assert_eq!((f.id, f.kind), (id, request.kind()));
        assert_eq!(Request::decode(f.kind, f.payload).ok(), Some(request));
    }
}

#[test]
fn the_worked_memory_guard() {
    let frame = Request::MemoryGuard { early_kill: false }.encode(2);
    assert_eq!(frame, [0x06, 0, 0, 0, 0x02, 0, 0, 0, 0x0f, 0x00]);
}

#[test]
fn a_decoder_ignores_bytes_after_its_fields() {
    let mut payload = 7i32.to_le_bytes().to_vec();
    payload.extend_from_slice(b"trailing");
    assert_eq!(
        Request::decode(Request::RELEASE, &payload).ok(),
        Some(Request::Release { pid: 7 })
    );
}

#[test]
fn unknown_and_cut_requests_are_refused() {
    assert!(matches!(
        Request::decode(0, &[]),
        Err(Error::UnknownKind { kind: 0, .. })
    ));
    assert!(matches!(
        Request::decode(16, &[]),
        Err(Error::UnknownKind { kind: 16, .. })
    ));
    assert!(matches!(
        Request::decode(101, &[]),
        Err(Error::UnknownKind { .. })
    ));
    assert!(matches!(
        Request::decode(Request::SIGNAL, &[1, 0, 0]),
        Err(Error::Truncated { .. })
    ));
    let full = Request::Spawn(Box::new(full_spawn())).encode(1);
    let payload = &full[9..];
    for cut in 0..payload.len() {
        assert!(
            Request::decode(Request::SPAWN, &payload[..cut]).is_err(),
            "cut at {cut}"
        );
    }
}

#[test]
fn spawn_helpers() {
    let spawn = full_spawn();
    assert_eq!(spawn.descriptors(), 2);
    assert_eq!(spawn.effective_umask(), 0o077);
    assert_eq!(spawn.effective_oom_score_adj(), Some(-1000));
    let plain = Spawn {
        targets: vec![0, 1, 2, 7],
        ..Spawn::default()
    };
    assert_eq!(plain.descriptors(), 4);
    assert_eq!(plain.effective_umask(), 0o022);
    assert_eq!(Request::Spawn(Box::new(plain)).descriptors(), 4);
    assert!(
        SeccompFilter {
            program: vec![0; 8],
            log: false
        }
        .is_whole()
    );
    assert!(
        !SeccompFilter {
            program: vec![],
            log: false
        }
        .is_whole()
    );
    assert!(
        !SeccompFilter {
            program: vec![0; 12],
            log: false
        }
        .is_whole()
    );
}

#[test]
fn request_names() {
    let names: Vec<&str> = every_request().iter().map(Request::name).collect();
    for name in [
        "hello",
        "spawn",
        "signal",
        "resize",
        "kill-session",
        "remove-bind",
        "add-bind",
        "list",
        "holders",
        "metrics",
        "metrics-set",
        "health",
        "threads",
        "release",
        "memory-guard",
    ] {
        assert!(names.contains(&name), "{name}");
    }
    assert_eq!(Request::name_of(99), None);
}

#[test]
fn plain_names() {
    assert!(is_plain_name("a"));
    assert!(is_plain_name("data-1_v2.d"));
    assert!(is_plain_name(&"x".repeat(64)));
    assert!(!is_plain_name(&"x".repeat(65)));
    for bad in ["", ".", "..", "a/b", "/", "a b", "a\0b", "a\nb", "é"] {
        assert!(!is_plain_name(bad), "{bad:?}");
    }
    assert!(is_plain_name("..."));
}
