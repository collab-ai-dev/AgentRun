#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_guest_wire::operations::SentryEnd;

use super::*;
use crate::testing::sandbox;

fn ended(end: Option<SentryEnd>) -> ExecResult {
    ExecResult {
        execution_id: 1,
        exit_code: 137,
        setup_error: None,
        oom_killed: None,
        sentry_end: end,
        cpu_time_us: None,
    }
}

#[test]
fn a_panic_is_again_where_another_sandbox_panicked_at_the_place_within_the_hour() {
    let panics = Panics::new();
    let start = Instant::now();
    let after = |secs| start + Duration::from_secs(secs);
    let (one, two) = (sandbox(), sandbox());
    assert!(!panics.add("a.rs:1", one, start));
    // The same sandbox again, whose work may be what meets it; another place.
    assert!(!panics.add("a.rs:1", one, after(60)));
    assert!(!panics.add("a.rs:2", two, after(60)));
    assert!(panics.add("a.rs:1", two, after(120)));
    // An hour after the last of them it is news.
    assert!(!panics.add("a.rs:1", sandbox(), after(120 + 3600)));

    // What is kept is bounded, and the newest stay.
    for n in 0..KEPT {
        panics.add(&format!("b.rs:{n}"), one, after(4000));
    }
    assert_eq!(panics.0.lock().len(), KEPT);
    assert!(!panics.add("a.rs:1", one, after(4000)));
    assert!(panics.add(&format!("b.rs:{}", KEPT - 1), two, after(4000)));
}

#[test]
fn each_end_is_counted_by_its_kind() {
    // A daemon that ended by itself says nothing of a sentry.
    let all = || {
        let of = |kind| METRICS.sentry_ends_total.get(label(kind));
        SentryEndKind::ALL.map(of)
    };
    let before = all();
    note(sandbox(), &ended(None));
    for kind in SentryEndKind::ALL {
        let panicked_at = (kind == SentryEndKind::Panic).then(|| "x.rs:1\n".to_owned());
        note(sandbox(), &ended(Some(SentryEnd { kind, panicked_at })));
    }
    let after = all();
    for (before, after) in before.iter().zip(after) {
        assert!(after > *before);
    }
    let again = METRICS.sentry_panics_again_total.get(());
    let kind = SentryEndKind::Panic;
    let panicked_at = Some("x.rs:1\n".to_owned());
    note(sandbox(), &ended(Some(SentryEnd { kind, panicked_at })));
    assert!(METRICS.sentry_panics_again_total.get(()) > again);
}
