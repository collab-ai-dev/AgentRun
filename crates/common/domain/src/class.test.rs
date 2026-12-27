use super::*;
use crate::test_support::is_invalid;

#[test]
fn a_class_has_one_spelling() {
    for class in SandboxClass::ALL {
        assert_eq!(SandboxClass::parse(class.as_str()).unwrap(), class);
        let text = serde_json::to_string(&class).unwrap();
        assert_eq!(text, format!("\"{class}\""));
    }
    assert!(is_invalid(SandboxClass::parse("Best_Effort")));
    assert!(is_invalid(SandboxClass::parse("")));
    assert!(serde_json::from_str::<SandboxClass>("\"gold\"").is_err());
}

#[test]
fn a_rate_is_positive_with_a_burst_of_one_to_3600_seconds() {
    assert!(TokenRate::new(Some(1), Some(1), 1).is_ok());
    assert!(TokenRate::new(None, Some(1), 3_600).is_ok());
    assert!(is_invalid(TokenRate::new(Some(0), None, 30)));
    assert!(is_invalid(TokenRate::new(None, Some(0), 30)));
    assert!(is_invalid(TokenRate::new(Some(1), None, 0)));
    assert!(is_invalid(TokenRate::new(Some(1), None, 3_601)));
    // A rate limits something, and its bucket fits 64 bits.
    assert!(is_invalid(TokenRate::new(None, None, 30)));
    assert!(is_invalid(TokenRate::new(Some(u64::MAX), None, 2)));
    assert!(is_invalid(TokenRate::new(Some(1), Some(u64::MAX), 2)));
    let rate = TokenRate::new(Some(u64::MAX), None, 1).unwrap();
    assert_eq!(rate.bytes_per_sec(), Some(u64::MAX));
    let rate = TokenRate::new(Some(u64::MAX / 30), None, 30).unwrap();
    assert_eq!(rate.operations_per_sec(), None);
    assert_eq!(rate.burst_secs(), 30);
}

#[test]
fn a_record_from_before_a_rate_had_to_limit_something_still_reads() {
    for text in [
        r#"{"disk":{"bytes_per_sec":null,"operations_per_sec":null,"burst_secs":30},"egress":null}"#,
        r#"{"disk":{"bytes_per_sec":18446744073709551615,"operations_per_sec":null,"burst_secs":30},"egress":null}"#,
    ] {
        assert!(
            serde_json::from_str::<SandboxLimits>(text).is_ok(),
            "{text}"
        );
    }
}

#[test]
fn canonical_bytes_are_the_canonical_json() {
    let disk = TokenRate::new(Some(104_857_600), Some(4_000), 30).unwrap();
    let egress = TokenRate::new(None, Some(10_000), 30).unwrap();
    for limits in [
        SandboxLimits::UNLIMITED,
        SandboxLimits::new(Some(disk), None),
        SandboxLimits::new(None, Some(egress)),
        SandboxLimits::new(Some(disk), Some(egress)),
    ] {
        let value = serde_json::to_value(limits).unwrap();
        assert_eq!(
            limits.canonical_bytes(),
            agentrun_identity::canon(&value).unwrap(),
            "{limits:?}"
        );
    }
    let flows = |new, open| Some(FlowLimits::new(new, open).unwrap());
    let limits = SandboxLimits::UNLIMITED.with_flows(flows(Some(20), Some(64)));
    assert_eq!(
        limits.canonical_bytes(),
        br#"{"flows":{"new_per_sec":20,"open":64}}"#
    );
    let limits = SandboxLimits::new(None, Some(egress)).with_flows(flows(None, Some(64)));
    assert_eq!(
        limits.canonical_bytes(),
        br#"{"egress":{"burst_secs":30,"operations_per_sec":10000},"flows":{"open":64}}"#
    );
    assert_eq!(SandboxLimits::UNLIMITED.canonical_bytes(), b"{}");
    assert_eq!(
        SandboxLimits::new(None, Some(egress)).canonical_bytes(),
        br#"{"egress":{"burst_secs":30,"operations_per_sec":10000}}"#
    );
}

#[test]
fn serde_goes_through_the_checks() {
    let limits: SandboxLimits = serde_json::from_str(
        r#"{"disk":{"bytes_per_sec":1,"operations_per_sec":null,"burst_secs":30},"egress":null}"#,
    )
    .unwrap();
    assert_eq!(limits.disk().unwrap().bytes_per_sec(), Some(1));
    assert!(limits.egress().is_none());
    assert!(
        serde_json::from_str::<SandboxLimits>(
            r#"{"disk":{"bytes_per_sec":0,"operations_per_sec":null,"burst_secs":30},"egress":null}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<SandboxLimits>(r#"{"disk":null,"egress":null,"cpu":null}"#).is_err()
    );
}

#[test]
fn limits_of_flows_name_a_value_of_at_least_one() {
    for (new, open, taken) in [
        (Some(1), None, true),
        (None, Some(1), true),
        (Some(512), Some(4_096), true),
        (None, None, false),
        (Some(0), Some(8), false),
        (Some(8), Some(0), false),
    ] {
        assert_eq!(
            FlowLimits::new(new, open).is_ok(),
            taken,
            "{new:?} {open:?}"
        );
    }
    // A row written without them reads as the node's own, and is written back as it was.
    let text = r#"{"disk":null,"egress":null}"#;
    let limits: SandboxLimits = serde_json::from_str(text).unwrap();
    assert_eq!(limits.flows(), None);
    assert_eq!(serde_json::to_string(&limits).unwrap(), text);
    let own = SandboxLimits::UNLIMITED.with_flows(Some(FlowLimits::new(Some(5), None).unwrap()));
    let stored = serde_json::to_string(&own).unwrap();
    assert_eq!(serde_json::from_str::<SandboxLimits>(&stored).unwrap(), own);
}
