use parking_lot::Mutex;

use super::*;

const ORDER: &str = "\
An asterisk (*) denotes that a network service is disabled.
(1) Ethernet
(Hardware Port: Ethernet, Device: en0)

(*) Thunderbolt Bridge
(Hardware Port: Thunderbolt Bridge, Device: bridge0)

(2) iPhone USB
(Hardware Port: iPhone USB, Device: )
";

fn address(address: &str, prefix: u32, gateway: &str) -> GuestAddress {
    GuestAddress {
        address: address.to_string(),
        prefix_len: prefix,
        gateway: gateway.to_string(),
    }
}

fn network(
    ipv4: Option<GuestAddress>,
    ipv6: Option<GuestAddress>,
    dns: Option<&str>,
) -> GuestNativeNetwork {
    GuestNativeNetwork {
        mtu: 1500,
        gateway_mac: "02:AB:00:00:00:01".to_string(),
        ipv4,
        ipv6,
        dns: dns.map(str::to_string),
    }
}

fn ethernet() -> NetworkService {
    NetworkService {
        name: "Ethernet".to_string(),
        device: "en0".to_string(),
    }
}

fn lines(steps: &[Step]) -> Vec<String> {
    steps.iter().map(Step::describe).collect()
}

#[test]
fn the_service_order_names_each_service_with_its_device() {
    let services = parse_service_order(ORDER);
    assert_eq!(
        services,
        vec![
            ethernet(),
            NetworkService {
                name: "Thunderbolt Bridge".to_string(),
                device: "bridge0".to_string(),
            },
            NetworkService {
                name: "iPhone USB".to_string(),
                device: String::new(),
            },
        ]
    );
    assert_eq!(select_service(services).unwrap(), ethernet());
}

#[test]
fn no_ethernet_service_is_not_yet_and_two_are_invalid() {
    let none = select_service(Vec::new()).unwrap_err();
    assert_eq!(none.code, agentrun_guest_wire::AgentErrorCode::Internal);
    assert!(none.retryable);
    let two = select_service(vec![
        ethernet(),
        NetworkService {
            name: "Ethernet 2".to_string(),
            device: "en1".to_string(),
        },
    ])
    .unwrap_err();
    assert_eq!(
        two.code,
        agentrun_guest_wire::AgentErrorCode::InvalidRequest
    );
    assert!(!two.retryable);
}

#[test]
fn a_network_is_validated_before_any_command() {
    let good = network(Some(address("10.0.0.2", 30, "10.0.0.1")), None, None);
    let plan = validate(&good).unwrap();
    assert_eq!(plan.gateway_mac, "02:ab:00:00:00:01");
    assert_eq!(plan.ipv4.unwrap().mask, Ipv4Addr::new(255, 255, 255, 252));
    let refused = [
        GuestNativeNetwork {
            mtu: 1279,
            ..good.clone()
        },
        network(None, None, None),
        GuestNativeNetwork {
            gateway_mac: "02:ab:00:00:01".to_string(),
            ..good.clone()
        },
        network(Some(address("10.0.0.2", 33, "10.0.0.1")), None, None),
        network(Some(address("10.0.0.2", 0, "10.0.0.1")), None, None),
        network(None, Some(address("fd00::2", 129, "fd00::1")), None),
        network(Some(address("fd00::2", 30, "10.0.0.1")), None, None),
        network(
            Some(address("10.0.0.2", 30, "10.0.0.1")),
            None,
            Some("resolver"),
        ),
    ];
    for network in refused {
        assert!(validate(&network).is_err(), "{network:?} was admitted");
    }
}

#[test]
fn the_dotted_mask_follows_the_prefix() {
    assert_eq!(dotted_mask(30), Ipv4Addr::new(255, 255, 255, 252));
    assert_eq!(dotted_mask(1), Ipv4Addr::new(128, 0, 0, 0));
    assert_eq!(dotted_mask(32), Ipv4Addr::new(255, 255, 255, 255));
}

#[test]
fn a_routed_dual_stack_network_is_set_manual_with_its_resolver() {
    let plan = validate(&network(
        Some(address("10.0.0.2", 24, "10.0.0.1")),
        Some(address("fd00::2", 64, "fd00::1")),
        Some("10.0.0.1"),
    ))
    .unwrap();
    assert_eq!(
        lines(&apply_steps(&plan, &ethernet())),
        vec![
            "networksetup -setnetworkserviceenabled Ethernet on",
            "networksetup -setMTU en0 1500",
            "networksetup -setmanual Ethernet 10.0.0.2 255.255.255.0 10.0.0.1",
            "arp -S 10.0.0.1 02:ab:00:00:00:01",
            "networksetup -setv6manual Ethernet fd00::2 64 fd00::1",
            "ndp -s fd00::1%en0 02:ab:00:00:00:01",
            "networksetup -setdnsservers Ethernet 10.0.0.1",
        ]
    );
}

#[test]
fn a_link_local_network_adds_the_agents_own_service_which_carries_the_resolver() {
    let plan = validate(&network(
        Some(address("169.254.0.22", 30, "169.254.0.21")),
        None,
        Some("169.254.0.21"),
    ))
    .unwrap();
    let steps = apply_steps(&plan, &ethernet());
    assert_eq!(
        lines(&steps[..steps.len() - 1]),
        vec![
            "networksetup -setnetworkserviceenabled Ethernet on",
            "networksetup -setMTU en0 1500",
            "networksetup -setmanual Ethernet 169.254.0.22 255.255.255.252 169.254.0.21",
            "arp -S 169.254.0.21 02:ab:00:00:00:01",
            "networksetup -setv6off Ethernet",
            "networksetup -setdnsservers Ethernet Empty",
        ]
    );
    let scutil = steps.last().unwrap();
    assert_eq!(scutil.program, SCUTIL);
    assert_eq!(scutil.judge, Judge::Silent);
    assert_eq!(
        scutil.stdin.as_deref(),
        Some(
            "d.init\nd.add Addresses * 169.254.0.22\nd.add SubnetMasks * 255.255.255.252\n\
             d.add Router 169.254.0.21\nd.add InterfaceName en0\nd.add OverridePrimary # 1\n\
             set State:/Network/Service/agentrun-native/IPv4\n\
             d.init\nd.add ServerAddresses * 169.254.0.21\n\
             set State:/Network/Service/agentrun-native/DNS\n"
        )
    );

    let quiet = validate(&network(
        Some(address("169.254.0.22", 30, "169.254.0.21")),
        None,
        None,
    ))
    .unwrap();
    let script = apply_steps(&quiet, &ethernet())
        .pop()
        .unwrap()
        .stdin
        .unwrap();
    assert!(!script.contains("DNS"), "no resolver, no DNS block");
}

#[test]
fn an_ipv6_only_network_turns_ipv4_off() {
    let plan = validate(&network(
        None,
        Some(address("fd00::2", 64, "fd00::1")),
        None,
    ))
    .unwrap();
    let steps = lines(&apply_steps(&plan, &ethernet()));
    assert!(steps.contains(&"networksetup -setv4off Ethernet".to_string()));
    assert_eq!(
        steps.last().unwrap(),
        "networksetup -setdnsservers Ethernet Empty"
    );
}

#[test]
fn a_resume_onto_another_network_forgets_the_old_neighbours_first() {
    let old = validate(&network(
        Some(address("169.254.0.22", 30, "169.254.0.21")),
        Some(address("fd00::2", 64, "fd00::1")),
        None,
    ))
    .unwrap();
    let new = validate(&network(
        Some(address("10.0.0.2", 24, "10.0.0.1")),
        Some(address("fd00::2", 64, "fd00::1")),
        None,
    ))
    .unwrap();
    let steps = cleanup_steps(&old, &new, "en0");
    assert!(steps.iter().all(|step| step.judge == Judge::Ignored));
    assert_eq!(
        lines(&steps),
        vec!["arp -d 169.254.0.21", "scutil ", "ndp -d fd00::1%en0"]
    );
    assert_eq!(
        steps[1].stdin.as_deref(),
        Some(
            "remove State:/Network/Service/agentrun-native/IPv4\n\
             remove State:/Network/Service/agentrun-native/DNS\n"
        )
    );
    let same_gateway = cleanup_steps(&new, &new, "en0");
    assert_eq!(lines(&same_gateway), vec!["ndp -d fd00::1%en0"]);
}

#[test]
fn a_command_fails_on_its_status_or_its_error_text() {
    let ok = Outcome {
        success: true,
        ..Outcome::default()
    };
    assert!(!failed(Judge::Status, &ok));
    let printed = Outcome {
        success: true,
        stdout: "** Error: The parameters were not valid.".to_string(),
        ..Outcome::default()
    };
    assert!(failed(Judge::Status, &printed));
    let talkative = Outcome {
        success: true,
        stdout: "No such key\n".to_string(),
        ..Outcome::default()
    };
    assert!(failed(Judge::Silent, &talkative));
    let blank = Outcome {
        success: true,
        stdout: "\n".to_string(),
        ..Outcome::default()
    };
    assert!(!failed(Judge::Silent, &blank));
    assert!(!failed(Judge::Status, &talkative));
    assert!(failed(Judge::Status, &Outcome::default()));
}

/// Answers each command from a script, and records it.
#[derive(Default)]
struct Script {
    order: String,
    fail: Option<&'static str>,
    ran: Mutex<Vec<String>>,
}

impl CommandRunner for Script {
    fn run(&self, step: &Step) -> std::io::Result<Outcome> {
        let line = step.describe();
        self.ran.lock().push(line.clone());
        if line == "networksetup -listnetworkserviceorder" {
            return Ok(Outcome {
                success: true,
                stdout: self.order.clone(),
                ..Outcome::default()
            });
        }
        Ok(Outcome {
            success: self.fail.is_none_or(|fail| !line.starts_with(fail)),
            ..Outcome::default()
        })
    }
}

#[test]
fn a_failed_command_is_not_yet_and_stops_the_apply() {
    let script = Script {
        order: ORDER.to_string(),
        fail: Some("arp -S"),
        ..Script::default()
    };
    let routed = network(Some(address("10.0.0.2", 24, "10.0.0.1")), None, None);
    let settle = Duration::from_millis(50);
    let error = apply_within(&script, &routed, None, false, settle, &|_| {}).unwrap_err();
    assert!(error.retryable);
    assert!(error.message.contains("arp -S 10.0.0.1"));
    assert_eq!(
        script.ran.lock().last().unwrap(),
        "arp -S 10.0.0.1 02:ab:00:00:00:01"
    );
}

/// Refuses each of two commands twice, as macOS does before the link is up.
#[derive(Default)]
struct Booting {
    ran: Mutex<Vec<String>>,
}

impl CommandRunner for Booting {
    fn run(&self, step: &Step) -> std::io::Result<Outcome> {
        let line = step.describe();
        let mut ran = self.ran.lock();
        ran.push(line.clone());
        let early = line.starts_with("networksetup -setMTU") || line.starts_with("arp -S");
        Ok(Outcome {
            success: !early || ran.iter().filter(|other| **other == line).count() > 2,
            stdout: ORDER.to_string(),
            ..Outcome::default()
        })
    }
}

#[test]
fn what_is_refused_early_in_a_boot_is_tried_again_and_nothing_before_it_is() {
    let runner = Booting::default();
    let routed = network(Some(address("10.0.0.2", 24, "10.0.0.1")), None, None);
    apply(&runner, &routed, None, false, &|_| {}).unwrap();
    let ran = runner.ran.lock();
    let times = |start: &str| ran.iter().filter(|line| line.starts_with(start)).count();
    assert_eq!(times("networksetup -setMTU"), 3);
    assert_eq!(times("arp -S"), 3);
    assert_eq!(times("networksetup -setmanual"), 1);
    assert_eq!(times("networksetup -setnetworkserviceenabled"), 1);
}

#[test]
fn another_command_that_fails_is_not_tried_again() {
    let script = Script {
        order: ORDER.to_string(),
        fail: Some("networksetup -setmanual"),
        ..Script::default()
    };
    let routed = network(Some(address("10.0.0.2", 24, "10.0.0.1")), None, None);
    let error = apply(&script, &routed, None, false, &|_| {}).unwrap_err();
    assert!(error.retryable);
    let ran = script.ran.lock();
    let tries = ran.iter().filter(|line| line.contains("-setmanual"));
    assert_eq!(tries.count(), 1);
}

#[test]
fn a_resume_ignores_cleanup_failures_and_flushes_after() {
    let script = Script {
        order: ORDER.to_string(),
        fail: Some("arp -d"),
        ..Script::default()
    };
    let old = network(Some(address("10.0.0.2", 24, "10.0.0.1")), None, None);
    let new = network(Some(address("10.1.0.2", 24, "10.1.0.1")), None, None);
    let notes = Mutex::new(Vec::new());
    let service = apply(&script, &new, Some(&old), true, &|line| {
        notes.lock().push(line.to_string());
    })
    .unwrap();
    assert_eq!(service, ethernet());
    let ran = script.ran.lock();
    assert_eq!(ran[0], "networksetup -listnetworkserviceorder");
    assert_eq!(ran[1], "arp -d 10.0.0.1");
    assert_eq!(
        &ran[ran.len() - 2..],
        ["dscacheutil -flushcache", "killall -HUP mDNSResponder"]
    );
    assert_eq!(notes.lock().len(), 1);
}

#[test]
fn no_service_yet_is_not_yet() {
    let script = Script {
        order: "An asterisk (*) denotes that a network service is disabled.\n".to_string(),
        ..Script::default()
    };
    let routed = network(Some(address("10.0.0.2", 24, "10.0.0.1")), None, None);
    let error = apply(&script, &routed, None, false, &|_| {}).unwrap_err();
    assert!(error.retryable);
    assert_eq!(script.ran.lock().len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn this_macs_service_order_parses() {
    // Listing reads configd's preferences and changes nothing.
    let outcome = SystemRunner::default()
        .run(&Step::new(
            NETWORKSETUP,
            &["-listnetworkserviceorder"],
            Judge::Status,
        ))
        .unwrap();
    assert!(outcome.success);
    assert!(!parse_service_order(&outcome.stdout).is_empty());
}
