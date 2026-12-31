use std::time::{Duration, Instant};

use agentrun_error::Disposition;

use super::*;
use crate::testing::{FakeFault, FakeNode, PerfCapture, mutation, sandbox};

/// The warning of `work` that holds `wanted`. The work runs up to three times: another test's
/// thread may register the line's callsite first, with no subscriber of its own interested.
fn told(wanted: &str, mut work: impl FnMut()) -> Option<String> {
    for _ in 0..3 {
        let capture = PerfCapture::default();
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter("warn")
            .with_writer(capture.clone())
            .with_ansi(false)
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            tracing::callsite::rebuild_interest_cache();
            work();
        });
        let text = capture.text();
        if let Some(line) = text.lines().find(|line| line.contains(wanted)) {
            return Some(line.to_owned());
        }
        std::thread::sleep(SLOW_START_GAP);
    }
    None
}

#[test]
fn a_call_s_first_timeline_begins_when_its_request_came() {
    let at = Instant::now();
    std::thread::sleep(Duration::from_millis(20));
    let submitted = Instant::now();
    let received = Received {
        at,
        fetching: Duration::from_millis(12),
    };
    let waited = Waited {
        received,
        submitted,
    };
    let (first, second) = having_waited(waited, || {
        let first = timeline(OperationLabel::Resume).finish();
        (first, timeline(OperationLabel::Resume).finish())
    });
    let part =
        |phase| (first.parts.iter()).find_map(|(part, took)| (*part == phase).then_some(*took));
    assert_eq!(part(PhaseLabel::FetchWait), Some(received.fetching));
    let queued = part(PhaseLabel::QueueWait).unwrap();
    assert_eq!(queued, submitted - at - received.fetching);
    assert!(part(PhaseLabel::LaneWait).is_some());
    assert!(first.total >= Duration::from_millis(20));
    assert!(second.parts.is_empty(), "{second:?}");
    assert!(second.total < first.total);

    // One that no timeline took is no later call's of this thread.
    having_waited(waited, || ());
    assert!(timeline(OperationLabel::Resume).finish().parts.is_empty());
}

#[tokio::test]
async fn a_lane_tells_its_call_what_it_waited_for() {
    let lanes = crate::Lanes::new(crate::settings::LaneBounds::default());
    let received = Received::at(Instant::now());
    tokio::time::sleep(Duration::from_millis(5)).await;
    let timed = lanes
        .run_since(crate::LaneKind::Starts, received, || {
            timeline(OperationLabel::Resume).finish()
        })
        .await
        .unwrap();
    let parts: Vec<_> = timed.parts.iter().map(|(phase, _)| *phase).collect();
    assert_eq!(parts, [PhaseLabel::QueueWait, PhaseLabel::LaneWait]);
    assert!(timed.total >= Duration::from_millis(5));
    let timed = lanes
        .run(crate::LaneKind::Starts, || {
            timeline(OperationLabel::Resume).finish()
        })
        .await
        .unwrap();
    assert!(timed.total < Duration::from_secs(5));
    assert_eq!(timed.parts.last().unwrap().0, PhaseLabel::LaneWait);
}

#[test]
fn a_slow_start_is_told_with_its_stages_and_a_quick_one_is_not() {
    let slow = FakeNode::local_with(|settings| settings.slow_start = Duration::from_nanos(1));
    let line = told("a start was slow", || {
        slow.engine().create(slow.boot_request(sandbox())).unwrap();
    });
    let line = line.unwrap();
    for text in [
        "operation=\"template_create\"",
        "preflight=",
        "creating_commit=",
        "readiness=",
        "running_commit=",
        "left_out=",
    ] {
        assert!(line.contains(text), "{text} is not in {line}");
    }
    // Those right after it are counted, and the next line says how many there were.
    std::thread::sleep(SLOW_START_GAP);
    let line = told("left_out=2", || {
        for _ in 0..3 {
            slow.engine().create(slow.boot_request(sandbox())).unwrap();
        }
        std::thread::sleep(SLOW_START_GAP);
        slow.engine().create(slow.boot_request(sandbox())).unwrap();
    });
    assert!(line.is_some());

    let quick = FakeNode::local_with(|settings| settings.slow_start = Duration::from_secs(3_600));
    let line = told("a start ", || {
        quick
            .engine()
            .create(quick.boot_request(sandbox()))
            .unwrap();
    });
    assert_eq!(line, None);
}

#[test]
fn a_start_that_fails_on_its_way_is_told_and_one_that_is_refused_is_none() {
    let node = FakeNode::local_with(|settings| settings.slow_start = Duration::from_secs(3_600));
    let id = node.create();
    let pause = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    node.engine().pause(id, pause).unwrap();
    let line = told("a start failed on its way", || {
        node.host
            .inject(FakeFault::RestoreFails(Disposition::NotApplied));
        node.engine().resume(id, mutation()).unwrap_err();
    });
    let line = line.unwrap();
    assert!(line.contains("operation=\"resume\""), "{line}");
    assert!(line.contains(&id.to_string()), "{line}");
    assert!(line.contains("lock_wait="), "{line}");
    assert!(line.contains("error="), "{line}");

    // A resume of a sandbox that runs is answered: nothing started.
    node.engine().resume(id, mutation()).unwrap();
    let line = told("a start ", || {
        node.engine().resume(id, mutation()).unwrap();
        node.engine().resume(sandbox(), mutation()).unwrap_err();
    });
    assert_eq!(line, None);
}
