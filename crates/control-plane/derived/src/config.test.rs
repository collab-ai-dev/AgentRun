use super::*;

#[test]
fn the_roles_defaults_are_valid_and_differ_in_their_deadline() {
    let api = DerivedConfig::api_server("cp");
    let admin = DerivedConfig::admin_worker("cp");
    api.validate().unwrap();
    admin.validate().unwrap();
    assert_eq!(api.deadline_ms, 50);
    assert_eq!(admin.deadline_ms, 500);
    assert_eq!(api.key_prefix, admin.key_prefix);
    assert_eq!(api.directory_ttl_secs, 3600);
    assert_eq!(api.directory_batch_max, 512);
    assert_eq!(api.directory_pending_max, 16_384);
}

#[test]
fn a_deadline_outside_one_millisecond_to_one_second_is_refused() {
    for ms in [0, 1001, 5000] {
        let config = DerivedConfig {
            deadline_ms: ms,
            ..DerivedConfig::api_server("cp")
        };
        assert!(config.validate().is_err(), "{ms}");
    }
    for ms in [1, 1000] {
        let config = DerivedConfig {
            deadline_ms: ms,
            ..DerivedConfig::api_server("cp")
        };
        config.validate().unwrap();
    }
}

#[test]
fn a_prefix_must_be_one_to_128_safe_ascii_bytes() {
    for bad in ["", "has space", "a{b}", "é", &"x".repeat(129)] {
        assert!(
            DerivedConfig::api_server(bad).validate().is_err(),
            "{bad:?}"
        );
    }
    for good in ["cp", "cell-1.prod:a_b", &"x".repeat(128)] {
        DerivedConfig::api_server(good).validate().unwrap();
    }
    let zero = DerivedConfig {
        directory_pending_max: 0,
        ..DerivedConfig::api_server("cp")
    };
    assert!(zero.validate().is_err());
}

#[test]
fn keys_carry_the_prefix() {
    let config = DerivedConfig::api_server("cp");
    assert_eq!(config.sandbox_key("ar1-x"), "cp:sandbox:ar1-x");
    assert_eq!(config.deadline_key("node-a", "u1"), "cp:ttl:node-a:u1");
}

#[test]
fn a_redis_clock_more_than_two_seconds_away_is_refused() {
    check_clock(10_000, 12_000).unwrap();
    check_clock(12_000, 10_000).unwrap();
    assert!(check_clock(10_000, 12_001).is_err());
    assert!(check_clock(12_001, 10_000).is_err());
}
