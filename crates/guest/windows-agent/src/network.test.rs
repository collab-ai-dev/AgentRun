use super::*;

fn wire() -> GuestNativeNetwork {
    GuestNativeNetwork {
        mtu: 1500,
        gateway_mac: "02:aa:bb:cc:dd:01".to_string(),
        ipv4: Some(GuestAddress {
            address: "10.1.0.2".to_string(),
            prefix_len: 30,
            gateway: "10.1.0.1".to_string(),
        }),
        ipv6: Some(GuestAddress {
            address: "fd00::2".to_string(),
            prefix_len: 64,
            gateway: "fd00::1".to_string(),
        }),
        dns: Some("10.1.0.1".to_string()),
    }
}

fn adapter(index: u32, mac: u8) -> Adapter {
    Adapter {
        index,
        luid: u64::from(index) << 24,
        mac: vec![2, 0, 0, 0, 0, mac],
        ethernet: true,
        filter: false,
        present: true,
        dhcp: false,
    }
}

#[test]
fn a_native_network_parses() {
    let plan = NetworkPlan::of(&wire()).unwrap();
    assert_eq!(plan.gateway_mac, [2, 0xaa, 0xbb, 0xcc, 0xdd, 1]);
    assert_eq!(plan.ipv4.unwrap().prefix_len, 30);
    assert_eq!(
        plan.ipv6.unwrap().gateway,
        "fd00::1".parse::<Ipv6Addr>().unwrap()
    );
    assert_eq!(plan.dns, Some("10.1.0.1".parse().unwrap()));
}

#[test]
fn invalid_settings_are_refused() {
    type Change = Box<dyn Fn(&mut GuestNativeNetwork)>;
    let cases: Vec<Change> = vec![
        Box::new(|n| n.gateway_mac = "02:aa:bb:cc:dd".to_string()),
        Box::new(|n| n.gateway_mac = "zz:aa:bb:cc:dd:01".to_string()),
        Box::new(|n| n.ipv4.as_mut().unwrap().prefix_len = 33),
        Box::new(|n| n.ipv4.as_mut().unwrap().address = "10.1.0".to_string()),
        Box::new(|n| n.ipv4.as_mut().unwrap().gateway = "10.1.0.2".to_string()),
        Box::new(|n| n.ipv6.as_mut().unwrap().address = "10.1.0.2".to_string()),
        Box::new(|n| n.mtu = 1000),
        Box::new(|n| n.dns = Some("resolver".to_string())),
        Box::new(|n| {
            n.ipv4 = None;
            n.ipv6 = None;
        }),
        Box::new(|n| {
            n.ipv6 = None;
            n.dns = Some("fd00::53".to_string());
        }),
    ];
    for (index, change) in cases.iter().enumerate() {
        let mut network = wire();
        change(&mut network);
        let error = NetworkPlan::of(&network).unwrap_err();
        assert_eq!(error.code, AgentErrorCode::InvalidRequest, "case {index}");
    }
    let mut v4_only = wire();
    v4_only.ipv6 = None;
    v4_only.mtu = 576;
    assert!(NetworkPlan::of(&v4_only).is_ok());
}

#[test]
fn macs_take_colons_or_dashes() {
    assert_eq!(parse_mac("02-00-00-00-00-0A"), Some([2, 0, 0, 0, 0, 10]));
    assert_eq!(parse_mac("02:00:00:00:00:0a:00"), None);
    assert_eq!(parse_mac("2:0:0:0:0:a"), None);
}

#[test]
fn the_one_present_ethernet_adapter_is_chosen() {
    let mut loopback = adapter(1, 9);
    loopback.ethernet = false;
    let mut filter = adapter(2, 5);
    filter.filter = true;
    let mut stale = adapter(3, 5);
    stale.present = false;
    let nic = adapter(4, 5);
    let adapters = [loopback, filter, stale, nic.clone()];
    assert_eq!(choose_adapter(&adapters), Ok(&nic));
}

#[test]
fn no_adapter_yet_is_retryable_and_two_are_ambiguous() {
    let error = choose_adapter(&[]).unwrap_err();
    assert!(error.retryable);
    let error = choose_adapter(&[adapter(4, 5), adapter(5, 6)]).unwrap_err();
    assert_eq!(error.code, AgentErrorCode::Conflict);
    assert!(!error.retryable);
}

#[test]
fn dhcp_must_be_disabled() {
    let mut nic = adapter(4, 5);
    assert!(check_dhcp_disabled(&nic).is_ok());
    nic.dhcp = true;
    assert_eq!(
        check_dhcp_disabled(&nic).unwrap_err().code,
        AgentErrorCode::Conflict
    );
}
