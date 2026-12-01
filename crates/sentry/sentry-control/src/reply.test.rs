use super::*;
use crate::frame::split;

fn thread(call: Option<u64>) -> ThreadInfo {
    ThreadInfo {
        pid: 2,
        tid: 3,
        host_tid: 77,
        comm: "sh".into(),
        in_application: call.is_none(),
        waiting: true,
        call,
        enters: 9,
    }
}

fn every_reply() -> Vec<Reply> {
    vec![
        Reply::Hello { version: 8 },
        Reply::Spawned { pid: 2 },
        Reply::Done,
        Reply::Failed { errno: 22 },
        Reply::List(vec![ProcessEntry {
            pid: 2,
            parent: 1,
            comm: "bash".into(),
            resident_pages: 123,
            oom_score_adj: -500,
        }]),
        Reply::List(Vec::new()),
        Reply::Metrics(vec![
            MetricSample {
                name: "agentrun_sentry_exits_total".into(),
                kind: MetricKind::Counter,
                labels: vec![("reason".into(), "syscall".into())],
                value: 5,
            },
            MetricSample {
                name: "agentrun_sentry_processes".into(),
                kind: MetricKind::Gauge,
                labels: Vec::new(),
                value: 1,
            },
        ]),
        Reply::Health(HealthReport {
            bound_ms: 180_000,
            table_busy: false,
            async_stuck_ms: 0,
            items: vec![
                HealthItem {
                    thread: Some(thread(Some(202))),
                    request: String::new(),
                    stuck_ms: 181_000,
                },
                HealthItem {
                    thread: None,
                    request: "spawn".into(),
                    stuck_ms: 200_000,
                },
            ],
        }),
        Reply::Threads(ThreadsReport {
            table_busy: true,
            threads: Vec::new(),
        }),
        Reply::Threads(ThreadsReport {
            table_busy: false,
            threads: vec![thread(None), thread(Some(0))],
        }),
    ]
}

#[test]
fn every_reply_round_trips() {
    for (i, reply) in every_reply().into_iter().enumerate() {
        let frame = reply.encode(i as u32 + 1);
        let Some((f, _)) = split(&frame).ok().flatten() else {
            panic!("{reply:?} did not split");
        };
        assert_eq!(f.kind, reply.kind());
        assert_eq!(Reply::decode(f.kind, f.payload).ok(), Some(reply));
    }
}

#[test]
fn worked_replies() {
    let hello = Reply::Hello { version: 8 }.encode(1);
    assert_eq!(hello, [0x09, 0, 0, 0, 0x01, 0, 0, 0, 0x65, 0x08, 0, 0, 0]);
    assert_eq!(Reply::Done.encode(4), [0x05, 0, 0, 0, 0x04, 0, 0, 0, 0x67]);
}

#[test]
fn a_call_of_zero_is_not_absent() {
    let info = thread(Some(0));
    let frame = Reply::Threads(ThreadsReport {
        table_busy: false,
        threads: vec![info.clone()],
    })
    .encode(1);
    let decoded = split(&frame)
        .ok()
        .flatten()
        .and_then(|(f, _)| Reply::decode(f.kind, f.payload).ok());
    assert_eq!(
        decoded,
        Some(Reply::Threads(ThreadsReport {
            table_busy: false,
            threads: vec![info]
        }))
    );
}

#[test]
fn an_oversized_reply_becomes_failed() {
    let huge = Reply::List(
        (0..300_000)
            .map(|pid| ProcessEntry {
                pid,
                parent: 1,
                comm: "x".repeat(16),
                resident_pages: 0,
                oom_score_adj: 0,
            })
            .collect(),
    );
    let frame = huge.encode(42);
    let decoded = split(&frame)
        .ok()
        .flatten()
        .map(|(f, _)| (f.id, Reply::decode(f.kind, f.payload).ok()));
    assert_eq!(
        decoded,
        Some((
            42,
            Some(Reply::Failed {
                errno: crate::EMSGSIZE
            })
        ))
    );
}

#[test]
fn unknown_kinds_are_refused() {
    assert!(matches!(
        Reply::decode(100, &[]),
        Err(Error::UnknownKind { kind: 100, .. })
    ));
    assert!(matches!(
        Reply::decode(109, &[]),
        Err(Error::UnknownKind { .. })
    ));
    assert!(matches!(
        Reply::decode(201, &[]),
        Err(Error::UnknownKind { .. })
    ));
    // A metric of an unknown kind.
    let mut e = Encoder::default();
    e.u32(1);
    e.str("m");
    e.u8(2);
    e.u32(0);
    e.u64(0);
    let payload = e.into_inner();
    assert!(matches!(
        Reply::decode(Reply::METRICS, &payload),
        Err(Error::UnknownMetricKind { kind: 2, .. })
    ));
}
