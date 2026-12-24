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
fn a_request_names_the_one_adapter_profile_and_a_record_may_name_another() {
    let requested = |version| GuestNetworkShape::requested(EgressMode::Native, version);
    assert_eq!(
        requested(1).unwrap(),
        GuestNetworkShape::new(EgressMode::Native, 1).unwrap()
    );
    for version in [0, 2, 7, u32::MAX] {
        assert!(is_invalid(requested(version)), "{version}");
    }
    let recorded = GuestNetworkShape::parse("native.7").unwrap();
    assert_eq!(recorded.adapter_profile_version(), 7);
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

#[test]
fn a_network_names_one_to_three_servers_a_node_may_ask() {
    let one = |address: &'static str| check_dns_servers([(address, None)]);
    assert_eq!(one("9.9.9.9").unwrap(), ["9.9.9.9:53".parse().unwrap()]);
    assert_eq!(
        check_dns_servers([("2620:fe::fe", Some(5353))]).unwrap(),
        ["[2620:fe::fe]:5353".parse().unwrap()]
    );
    for address in [
        "127.0.0.53",
        "0.0.0.0",
        "169.254.169.254",
        "224.0.0.1",
        "255.255.255.255",
        "::1",
        "::",
        "fe80::1",
        "ff02::1",
        "::ffff:127.0.0.1",
        "fe80::1%eth0",
        "dns.example",
        "",
    ] {
        assert!(is_invalid(one(address)), "{address}");
    }
    assert!(is_invalid(check_dns_servers([("9.9.9.9", Some(0))])));
    assert!(is_invalid(check_dns_servers([("9.9.9.9", Some(65_536))])));
    // Two ports of one address are two servers; one server twice is a mistake.
    assert!(check_dns_servers([("9.9.9.9", Some(53)), ("9.9.9.9", Some(54))]).is_ok());
    assert!(is_invalid(check_dns_servers([
        ("9.9.9.9", None),
        ("9.9.9.9", Some(53))
    ])));
    // However it is written, an IPv4 server is one server.
    assert_eq!(
        one("::ffff:9.9.9.9").unwrap(),
        ["9.9.9.9:53".parse().unwrap()]
    );
    assert!(is_invalid(check_dns_servers([
        ("9.9.9.9", None),
        ("::ffff:9.9.9.9", Some(53))
    ])));
    let four = ["1.1.1.1", "1.0.0.1", "8.8.8.8", "8.8.4.4"].map(|a| (a, None));
    assert!(check_dns_servers(four.into_iter().take(3)).is_ok());
    assert!(is_invalid(check_dns_servers(four)));
    assert!(is_invalid(check_dns_servers([])));
}
