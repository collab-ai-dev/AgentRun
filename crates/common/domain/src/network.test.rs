use super::*;
use crate::test_support::is_invalid;

#[test]
fn a_shape_names_a_mode_and_a_version_from_one() {
    let shape = GuestNetworkShape::new(EgressMode::Native, 1).unwrap();
    assert_eq!(shape.to_string(), "native.1");
    assert_eq!(shape.egress_mode(), EgressMode::Native);
    assert_eq!(shape.adapter_profile_version(), 1);
    assert!(is_invalid(GuestNetworkShape::new(EgressMode::Native, 0)));
    assert!(GuestNetworkShape::new(EgressMode::Native, u32::MAX).is_ok());
}

#[test]
fn the_text_has_one_spelling() {
    assert_eq!(
        GuestNetworkShape::parse("native.4294967295")
            .unwrap()
            .adapter_profile_version(),
        u32::MAX
    );
    assert!(is_invalid(GuestNetworkShape::parse("native.4294967296")));
    assert!(is_invalid(GuestNetworkShape::parse("native.0")));
    assert!(is_invalid(GuestNetworkShape::parse("native.01")));
    assert!(is_invalid(GuestNetworkShape::parse("native")));
    assert!(is_invalid(GuestNetworkShape::parse("Native.1")));
    assert!(is_invalid(GuestNetworkShape::parse("transparent.1")));
    assert!(is_invalid(GuestNetworkShape::parse("native.+1")));
    assert!(is_invalid(parse_egress_mode("")));
}

#[test]
fn serde_goes_through_the_checks() {
    let shape: GuestNetworkShape =
        serde_json::from_str(r#"{"egress_mode":"native","adapter_profile_version":2}"#).unwrap();
    assert_eq!(shape.to_string(), "native.2");
    assert_eq!(
        serde_json::to_string(&shape).unwrap(),
        r#"{"egress_mode":"native","adapter_profile_version":2}"#
    );
    assert!(
        serde_json::from_str::<GuestNetworkShape>(
            r#"{"egress_mode":"native","adapter_profile_version":0}"#
        )
        .is_err()
    );
}
