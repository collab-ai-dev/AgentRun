use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;

use agentrun_sentry_control::frame::split;
use agentrun_sentry_control::{
    HealthReport, MetricKind, MetricSample, ProcessEntry, SeccompFilter, TerminalSize,
    ThreadsReport,
};
use parking_lot::Mutex;

use super::*;
use crate::control::Serving;

#[derive(Debug, Default)]
pub struct Fake {
    pub spawned: Mutex<Vec<(Spawn, Vec<i32>)>>,
    pub calls: Mutex<Vec<String>>,
    pub big: bool,
}

impl Backend for Fake {
    fn spawn(&self, spawn: &Spawn, fds: Vec<OwnedFd>) -> Result<i32, i32> {
        let raw = fds.iter().map(AsRawFd::as_raw_fd).collect();
        let mut s = self.spawned.lock();
        s.push((spawn.clone(), raw));
        Ok(100 + s.len() as i32)
    }
    fn release(&self, pid: i32) -> Result<(), i32> {
        if pid == 1 { Ok(()) } else { Err(3) }
    }
    fn signal(&self, pid: i32, signal: u32, group: bool) -> Result<(), i32> {
        self.calls
            .lock()
            .push(format!("signal {pid} {signal} {group}"));
        Ok(())
    }
    fn resize(&self, _: i32, _: u16, _: u16) -> Result<(), i32> {
        Err(3)
    }
    fn list(&self) -> Vec<ProcessEntry> {
        let n = if self.big { 600_000 } else { 1 };
        (0..n)
            .map(|i| ProcessEntry {
                pid: i,
                parent: 1,
                comm: "a-long-enough-command-name".into(),
                resident_pages: 1,
                oom_score_adj: 0,
            })
            .collect()
    }
    fn holders(&self, _: &str, _: u32) -> Vec<ProcessEntry> {
        Vec::new()
    }
    fn kill_session(&self, s: i32) {
        self.calls.lock().push(format!("kill-session {s}"));
    }
    fn add_bind(&self, path: &str, below: &str) -> Result<(), i32> {
        self.calls.lock().push(format!("add-bind {path} {below}"));
        Ok(())
    }
    fn remove_bind(&self, path: &str) {
        self.calls.lock().push(format!("remove-bind {path}"));
    }
    fn metrics(&self) -> Vec<MetricSample> {
        vec![MetricSample {
            name: "agentrun_sentry_processes".into(),
            kind: MetricKind::Gauge,
            labels: vec![],
            value: 1,
        }]
    }
    fn metrics_set(&self, s: u8) {
        self.calls.lock().push(format!("metrics-set {s}"));
    }
    fn health(&self, serving: &[Serving]) -> HealthReport {
        HealthReport {
            bound_ms: 180_000,
            items: vec![],
            async_stuck_ms: serving.len() as u64,
            table_busy: false,
        }
    }
    fn threads(&self) -> ThreadsReport {
        ThreadsReport::default()
    }
    fn memory_guard(&self, early_kill: bool) {
        self.calls.lock().push(format!("memory-guard {early_kill}"));
    }
    fn drop_tied(&self, pid: i32) {
        self.calls.lock().push(format!("drop-tied {pid}"));
    }
}

fn step(s: &mut Session, b: &Fake, shared: &Shared, req: &Request, id: u32) -> Step {
    let bytes = req.encode(id);
    let (frame, _) = split(&bytes).unwrap().unwrap();
    s.frame(frame, b, shared, &Requests::default())
}

fn reply(step: Step) -> (u32, Reply) {
    let bytes = match step {
        Step::Reply(b) | Step::Hello(b) => b,
        Step::End(n) => panic!("ended: {n:?}"),
    };
    let (frame, _) = split(&bytes).unwrap().unwrap();
    (frame.id, Reply::decode(frame.kind, frame.payload).unwrap())
}

fn hello(s: &mut Session, b: &Fake, shared: &Shared) {
    let st = step(s, b, shared, &Request::Hello { version: 8 }, 1);
    assert!(matches!(st, Step::Hello(_)));
}

fn fds(n: usize) -> Vec<OwnedFd> {
    (0..n)
        .flat_map(|_| {
            let (a, b) = UnixStream::pair().unwrap();
            [OwnedFd::from(a), OwnedFd::from(b)]
        })
        .take(n)
        .collect()
}

#[test]
fn the_first_request_must_be_hello_8() {
    let (b, shared) = (Fake::default(), Shared::default());
    let mut s = Session::new();
    assert_eq!(
        step(&mut s, &b, &shared, &Request::List, 1),
        Step::End(Note::HelloRefused { version: -1 })
    );
    let mut s = Session::new();
    assert_eq!(
        step(&mut s, &b, &shared, &Request::Hello { version: 7 }, 1),
        Step::End(Note::HelloRefused { version: 7 })
    );
    let mut s = Session::new();
    let (id, r) = reply(step(&mut s, &b, &shared, &Request::Hello { version: 8 }, 1));
    assert_eq!((id, r), (1, Reply::Hello { version: 8 }));
    assert!(s.said_hello());
    let (_, r) = reply(step(&mut s, &b, &shared, &Request::Hello { version: 8 }, 2));
    assert_eq!(r, Reply::Failed { errno: EINVAL }, "a second Hello");
}

#[test]
fn a_frame_that_does_not_decode_ends_the_connection() {
    let (b, shared) = (Fake::default(), Shared::default());
    let mut s = Session::new();
    hello(&mut s, &b, &shared);
    let bad = [5u8, 0, 0, 0, 9, 0, 0, 0, 99];
    let (frame, _) = split(&bad).unwrap().unwrap();
    assert_eq!(
        s.frame(frame, &b, &shared, &Requests::default()),
        Step::End(Note::RequestRefused)
    );
}

#[test]
fn a_spawn_takes_as_many_descriptors_as_it_names_in_their_order() {
    let (b, shared) = (Fake::default(), Shared::default());
    let mut s = Session::new();
    hello(&mut s, &b, &shared);
    let given = fds(5);
    let raw: Vec<i32> = given.iter().map(AsRawFd::as_raw_fd).collect();
    s.received(given);
    let spawn = Spawn {
        argv: vec![b"/bin/true".to_vec()],
        targets: vec![0, 1],
        ..Spawn::default()
    };
    let (id, r) = reply(step(
        &mut s,
        &b,
        &shared,
        &Request::Spawn(Box::new(spawn)),
        4,
    ));
    assert_eq!((id, r), (4, Reply::Spawned { pid: 101 }));
    assert_eq!(b.spawned.lock()[0].1, raw[..2]);
    assert_eq!(s.held(), 3, "the next request's descriptors stay");
    let term = Spawn {
        terminal: Some(TerminalSize {
            rows: 24,
            columns: 80,
        }),
        targets: vec![5, 6, 7],
        ..Spawn::default()
    };
    reply(step(
        &mut s,
        &b,
        &shared,
        &Request::Spawn(Box::new(term)),
        5,
    ));
    assert_eq!(
        b.spawned.lock()[1].1,
        raw[2..4],
        "a terminal takes exactly two"
    );
    let short = Spawn {
        targets: vec![0, 1],
        ..Spawn::default()
    };
    let (_, r) = reply(step(
        &mut s,
        &b,
        &shared,
        &Request::Spawn(Box::new(short)),
        6,
    ));
    assert_eq!(r, Reply::Failed { errno: EINVAL });
    assert_eq!(s.held(), 0, "a short list is closed");
}

#[test]
fn init_needs_held_and_comes_once_and_a_filter_must_be_whole() {
    let (b, shared) = (Fake::default(), Shared::default());
    let mut s = Session::new();
    hello(&mut s, &b, &shared);
    let init = |held| Spawn {
        init: true,
        held,
        ..Spawn::default()
    };
    let (_, r) = reply(step(
        &mut s,
        &b,
        &shared,
        &Request::Spawn(Box::new(init(false))),
        2,
    ));
    assert_eq!(r, Reply::Failed { errno: EINVAL });
    assert!(!shared.init_taken());
    let (_, r) = reply(step(
        &mut s,
        &b,
        &shared,
        &Request::Spawn(Box::new(init(true))),
        3,
    ));
    assert!(matches!(r, Reply::Spawned { .. }));
    let (_, r) = reply(step(
        &mut s,
        &b,
        &shared,
        &Request::Spawn(Box::new(init(true))),
        4,
    ));
    assert_eq!(r, Reply::Failed { errno: EINVAL }, "a second init");
    for program in [vec![], vec![0u8; 12]] {
        let f = Spawn {
            seccomp: Some(SeccompFilter {
                program,
                log: false,
            }),
            ..Spawn::default()
        };
        let (_, r) = reply(step(&mut s, &b, &shared, &Request::Spawn(Box::new(f)), 5));
        assert_eq!(r, Reply::Failed { errno: EINVAL });
    }
}

#[test]
fn tied_processes_are_kept_for_the_end() {
    let (b, shared) = (Fake::default(), Shared::default());
    let mut s = Session::new();
    hello(&mut s, &b, &shared);
    let t = Spawn {
        tied: true,
        held: true,
        ..Spawn::default()
    };
    reply(step(&mut s, &b, &shared, &Request::Spawn(Box::new(t)), 2));
    assert_eq!(s.take_tied(), vec![101]);
}

#[test]
fn requests_reach_the_backend_with_their_checks() {
    let (b, shared) = (Fake::default(), Shared::default());
    let mut s = Session::new();
    hello(&mut s, &b, &shared);
    let sig = |signal| Request::Signal {
        pid: 5,
        signal,
        group: true,
    };
    assert_eq!(
        reply(step(&mut s, &b, &shared, &sig(65), 2)).1,
        Reply::Failed { errno: EINVAL }
    );
    assert_eq!(reply(step(&mut s, &b, &shared, &sig(9), 3)).1, Reply::Done);
    assert_eq!(
        reply(step(&mut s, &b, &shared, &Request::Release { pid: 2 }, 4)).1,
        Reply::Failed { errno: 3 }
    );
    let bind = |below: &str| Request::AddBind {
        path: "/data".into(),
        below: below.into(),
    };
    for bad in [".", "..", "a/b", "a b", "", &"x".repeat(65)] {
        assert_eq!(
            reply(step(&mut s, &b, &shared, &bind(bad), 5)).1,
            Reply::Failed { errno: EINVAL },
            "{bad:?}"
        );
    }
    assert_eq!(
        reply(step(&mut s, &b, &shared, &bind(&"x".repeat(64)), 6)).1,
        Reply::Done
    );
    assert_eq!(
        reply(step(
            &mut s,
            &b,
            &shared,
            &Request::MemoryGuard { early_kill: false },
            7
        ))
        .1,
        Reply::Done
    );
    assert_eq!(
        reply(step(
            &mut s,
            &b,
            &shared,
            &Request::KillSession { session: 3 },
            8
        ))
        .1,
        Reply::Done
    );
    let calls = b.calls.lock().clone();
    assert_eq!(
        calls,
        vec![
            "signal 5 9 true".to_owned(),
            format!("add-bind /data {}", "x".repeat(64)),
            "memory-guard false".to_owned(),
            "kill-session 3".to_owned(),
        ]
    );
    let (_, r) = reply(step(&mut s, &b, &shared, &Request::Health, 9));
    assert!(
        matches!(r, Reply::Health(h) if h.async_stuck_ms == 1),
        "the check sees the request it serves"
    );
}

#[test]
fn an_oversized_reply_becomes_emsgsize_with_its_id() {
    let b = Fake {
        big: true,
        ..Fake::default()
    };
    let shared = Shared::default();
    let mut s = Session::new();
    hello(&mut s, &b, &shared);
    let (id, r) = reply(step(&mut s, &b, &shared, &Request::List, 77));
    assert_eq!((id, r), (77, Reply::Failed { errno: EMSGSIZE }));
}
