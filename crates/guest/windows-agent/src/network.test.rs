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
        mac: [&GUEST_MAC[..5], &[mac][..]].concat(),
        ethernet: true,
        filter: false,
        present: true,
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
        // A burned-in address, and a group's.
        Box::new(|n| n.gateway_mac = "00:aa:bb:cc:dd:01".to_string()),
        Box::new(|n| n.gateway_mac = "03:aa:bb:cc:dd:01".to_string()),
        Box::new(|n| n.ipv4.as_mut().unwrap().address = "0.0.0.0".to_string()),
        Box::new(|n| n.ipv4.as_mut().unwrap().gateway = "224.0.0.1".to_string()),
        Box::new(|n| n.ipv6.as_mut().unwrap().gateway = "ff02::1".to_string()),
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

const NIC: u8 = GUEST_MAC[5];

#[test]
fn the_nodes_present_nic_is_chosen_beside_a_tenants_adapters() {
    let mut loopback = adapter(1, NIC);
    loopback.ethernet = false;
    let mut filter = adapter(2, NIC);
    filter.filter = true;
    let mut stale = adapter(3, NIC);
    stale.present = false;
    let vpn = adapter(5, NIC + 1);
    let nic = adapter(4, NIC);
    let adapters = [loopback, filter, stale, vpn.clone(), nic.clone()];
    assert_eq!(choose_adapter(&adapters), Ok(&nic));
    // The node's own is still to come: the tenant's never takes its place.
    assert!(choose_adapter(&[vpn]).unwrap_err().retryable);
}

#[test]
fn no_adapter_yet_is_retryable_and_two_are_ambiguous() {
    let error = choose_adapter(&[]).unwrap_err();
    assert!(error.retryable);
    let error = choose_adapter(&[adapter(4, NIC), adapter(5, NIC)]).unwrap_err();
    assert_eq!(error.code, AgentErrorCode::Conflict);
    assert!(!error.retryable);
}

#[test]
fn the_dhcp_client_must_be_disabled_and_stopped() {
    let check = |disabled, stopped| check_dhcp_client(DhcpClient { disabled, stopped });
    assert!(check(true, true).is_ok());
    for (disabled, stopped) in [(true, false), (false, true), (false, false)] {
        assert_eq!(
            check(disabled, stopped).unwrap_err().code,
            AgentErrorCode::Conflict
        );
    }
}

/// A clone in another network must not ask the resolver of the one it was captured in.
#[test]
fn each_family_without_a_resolver_has_its_own_taken_away() {
    let of = |dns: Option<&str>| {
        let mut network = wire();
        network.dns = dns.map(str::to_string);
        resolvers(&NetworkPlan::of(&network).unwrap()).map(|(_, server)| server)
    };
    assert_eq!(of(Some("10.1.0.1")), ["10.1.0.1", ""]);
    assert_eq!(of(Some("fd00::1")), ["", "fd00::1"]);
    assert_eq!(of(None), ["", ""]);
}
