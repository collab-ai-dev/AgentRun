use super::*;

#[test]
fn the_defaults_are_the_wire_s() {
    let config = LinkConfig::default();
    assert_eq!(config.attempt_timeout, Duration::from_secs(5));
    let longest_gap = Duration::from_millis(2);
    assert_eq!(config.pace, Pace::Start { longest_gap });
    assert_eq!(config.session.keepalive_after, Duration::from_secs(15));
    assert!(config.session.silence >= 2 * config.session.keepalive_after);
}

#[test]
fn a_forward_s_bound_leaves_room_for_its_wait() {
    let forward = PortForward::new(ForwardPrelude {
        port: 80,
        wait_ms: Some(60_000),
    });
    assert_eq!(
        forward.default_timeout(Duration::from_secs(5)),
        Duration::from_millis(69_400)
    );
    assert_eq!(forward.prelude().port, 80);
}

#[test]
fn a_restored_guest_is_told_the_time_of_the_attempt_and_not_of_the_first() {
    let fresh = Hello::fresh();
    let waited = Duration::from_millis(300);
    assert!(matches!(told_after(&fresh, waited), Cow::Borrowed(_)));
    let seed = RestoreSeed {
        machine_id: "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978".to_owned(),
        wall_clock_unix_nanos: 1_000,
    };
    let restore = Hello::restore(seed.clone(), Some(5));
    let told = told_after(&restore, waited).into_owned();
    let later = RestoreSeed {
        wall_clock_unix_nanos: 300_001_000,
        ..seed
    };
    assert_eq!(told, Hello::restore(later, Some(5)));
}

#[test]
fn a_dial_that_the_end_of_the_wait_cuts_short_does_not_speak_for_the_guest() {
    let refused = || {
        crate::error::VmmRefusedSnafu {
            port: 1026u32,
            reason: "the VMM closed the socket",
        }
        .build()
    };
    let cut = || {
        crate::error::TimedOutSnafu {
            what: "the vsock dial",
        }
        .build()
    };
    let short = Duration::from_micros(300);
    let cause = |last, before, left| telling(last, before, left).unready();
    assert_eq!(cause(cut(), Some(refused()), short), Unready::VmmRefused);
    // A dial that had its time and no answer is the newest word, and so is any other failure.
    assert_eq!(cause(cut(), Some(refused()), TELLING_DIAL), Unready::Silent);
    assert_eq!(cause(cut(), None, short), Unready::Silent);
    assert_eq!(cause(refused(), Some(cut()), short), Unready::VmmRefused);
}
