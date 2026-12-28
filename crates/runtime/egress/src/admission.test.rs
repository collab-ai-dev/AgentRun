use std::sync::Arc;

use agentrun_network_policy::DenySet;
use agentrun_node_channel::net::v1 as wire;

use super::*;
use crate::judge::Policy;

pub(crate) fn listener(address: [u8; 4], port: u32) -> wire::Listener {
    wire::Listener {
        address: address.to_vec(),
        port,
    }
}

/// The budget of a sandbox of at most `max` flows in a worker with room for them.
pub(crate) fn places(max: u32) -> Budget {
    use crate::places::{Counted, WorkerPlaces};
    let of = |counted| WorkerPlaces::new(counted, 2 * max.max(1), 1).sandbox(max);
    Budget::new(of(Counted::Flows), of(Counted::Tuples))
}

pub(crate) fn admit(mark: u32) -> wire::Admit {
    wire::Admit {
        identity: Some(wire::AdmissionIdentity {
            network_epoch: "e1".into(),
            sandbox_id: "sbx".into(),
            generation: 3,
            admission: 4,
            mark,
            policy_digest: String::new(),
        }),
        jail: None,
        interface: "tap0".into(),
        listeners: vec![listener([10, 240, 0, 1], 15_001)],
        forwards: vec![wire::Forward {
            guest: Some(listener([169, 254, 0, 21], 2_049)),
            host: Some(listener([127, 0, 0, 1], 40_000)),
        }],
        exports: None,
        counters: Some(wire::LinkCounters {
            rx_bytes: 100,
            rx_packets: 2,
            tx_bytes: 50,
            tx_packets: 1,
        }),
        open_flows: None,
    }
}

/// The admission `admit` asks for, whose sockets take no marks.
pub(crate) fn admission(
    admit: &wire::Admit,
    judge: Judge,
    max_flows: u32,
) -> Result<Admission, AdmitRefusal> {
    let exports = crate::exports::ExportService::new();
    let marks = crate::support::no_marks();
    Admission::from_admit(admit, judge, places(max_flows), &exports, marks, 1_000)
}

fn judge() -> Judge {
    Judge {
        denials: Arc::new(DenySet::of_lists("", "", &[]).unwrap()),
        policy: Arc::new(Policy::allow_all()),
    }
}

#[test]
fn an_admit_becomes_an_admission() {
    let admission = admission(&admit(7), judge(), 2).unwrap();
    assert_eq!(
        admission.key(),
        AdmissionKey {
            epoch: "e1".into(),
            mark: 7
        }
    );
    assert_eq!(admission.execution().generation, 3);
    assert!(admission.is_listener("10.240.0.1:15001".parse().unwrap()));
    assert!(admission.is_listener("10.240.0.1:15002".parse().unwrap()));
    assert!(!admission.is_listener("10.240.0.2:15001".parse().unwrap()));
    let forward = admission
        .forward_of("169.254.0.21:2049".parse().unwrap())
        .unwrap();
    assert_eq!(forward.host, "127.0.0.1:40000".parse().unwrap());
    assert_eq!(admission.baseline.unwrap().since_ms, 1_000);
}

#[test]
fn malformed_admits_are_refused() {
    let mut no_identity = admit(1);
    no_identity.identity = None;
    assert_eq!(
        admission(&no_identity, judge(), 1).unwrap_err(),
        AdmitRefusal::Identity
    );
    let mut bad = admit(1);
    bad.listeners.push(wire::Listener {
        address: vec![1, 2, 3],
        port: 1,
    });
    assert_eq!(
        admission(&bad, judge(), 1).unwrap_err(),
        AdmitRefusal::Address
    );
    // Whatever the control process says, a forward leads to the node's own loopback.
    let mut away = admit(1);
    away.forwards[0].host = Some(wire::Listener {
        address: vec![10, 0, 0, 1],
        port: 2049,
    });
    assert_eq!(
        admission(&away, judge(), 1).unwrap_err(),
        AdmitRefusal::ForwardServer
    );
    // Port 0 is no server, on either side.
    for side in [0, 1] {
        let mut portless = admit(1);
        let forward = &mut portless.forwards[0];
        let address = [&mut forward.guest, &mut forward.host][side].as_mut();
        address.unwrap().port = 0;
        assert_eq!(
            admission(&portless, judge(), 1).unwrap_err(),
            AdmitRefusal::Address
        );
    }
    // One address of the guest's leads to one server, a forward's or the export server.
    let mut twice = admit(1);
    twice.forwards.push(twice.forwards[0].clone());
    let mut beside = admit(1);
    beside.exports = Some(wire::Exports {
        guests: vec![beside.forwards[0].guest.clone().unwrap()],
        ..wire::Exports::default()
    });
    for two in [twice, beside] {
        assert_eq!(
            admission(&two, judge(), 1).unwrap_err(),
            AdmitRefusal::TwoServers
        );
    }
    let mut many = admit(1);
    many.forwards = (0..17).map(|_| many.forwards[0].clone()).collect();
    assert_eq!(
        admission(&many, judge(), 1).unwrap_err(),
        AdmitRefusal::Forwards
    );
    let mut none = admit(1);
    none.open_flows = Some(0);
    assert_eq!(
        admission(&none, judge(), 1).unwrap_err(),
        AdmitRefusal::NoFlow
    );
}

#[test]
fn usage_counts_from_the_baseline_and_a_lower_counter_counts_zero() {
    let baseline = Baseline {
        counters: Counters {
            rx_bytes: 100,
            rx_packets: 2,
            tx_bytes: 50,
            tx_packets: 1,
        },
        since_ms: 5,
    };
    let traffic = baseline.traffic(&Counters {
        rx_bytes: 160,
        rx_packets: 3,
        tx_bytes: 40,
        tx_packets: 4,
    });
    assert_eq!(
        traffic.from_guest_bytes, 60,
        "what the TAP received is what the guest sent"
    );
    assert_eq!(traffic.from_guest_packets, 1);
    assert_eq!(traffic.to_guest_bytes, 0);
    assert_eq!(traffic.to_guest_packets, 3);
    assert_eq!(traffic.since_ms, 5);
}
