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
