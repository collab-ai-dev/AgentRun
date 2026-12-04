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
    assert!(TokenRate::new(None, None, 3_600).is_ok());
    assert!(is_invalid(TokenRate::new(Some(0), None, 30)));
    assert!(is_invalid(TokenRate::new(None, Some(0), 30)));
    assert!(is_invalid(TokenRate::new(None, None, 0)));
    assert!(is_invalid(TokenRate::new(None, None, 3_601)));
    let rate = TokenRate::new(Some(u64::MAX), None, 30).unwrap();
    assert_eq!(rate.bytes_per_sec(), Some(u64::MAX));
    assert_eq!(rate.operations_per_sec(), None);
    assert_eq!(rate.burst_secs(), 30);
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
