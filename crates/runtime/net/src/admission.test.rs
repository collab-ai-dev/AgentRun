use std::net::{IpAddr, Ipv4Addr};

use agentrun_identity::{NodeTag, SandboxId, TenantId};
use agentrun_network_policy::PolicyDigest;

use super::*;
use crate::marks::{MarkRange, NetworkEpoch, Zone};

fn admission() -> Admission {
    Admission {
        key: AdmissionKey {
            epoch: NetworkEpoch::new(3).unwrap(),
            mark: MarkRange::DEFAULT.mark(7).unwrap(),
        },
        sandbox: SandboxId::standalone_create(
            TenantId::parse("t0a1b2c3").unwrap(),
            NodeTag::parse("n9x8y7w6").unwrap(),
        ),
        generation: 4,
        admission: 2,
        policy_digest: PolicyDigest::of(b"policy"),
    }
}

#[test]
fn phases_only_move_forward_and_unknown_reads_closing() {
    use AdmissionPhase as P;
    assert_eq!(P::Preparing.advance(P::Open).unwrap(), P::Open);
    assert_eq!(P::Open.advance(P::Open).unwrap(), P::Open);
    assert_eq!(P::Open.advance(P::Retired).unwrap(), P::Retired);
    assert!(P::Closing.advance(P::Open).is_err());
    assert!(P::Retired.advance(P::Preparing).is_err());
    for phase in [P::Preparing, P::Open, P::Closing, P::Retired] {
        assert_eq!(P::read(phase.as_str()), phase);
    }
    assert_eq!(P::read("armed"), P::Closing);
    assert!(P::Open.may_be_open() && P::Closing.may_be_open());
    assert!(!P::Preparing.may_be_open() && !P::Retired.may_be_open());
}

#[test]
fn an_identity_round_trips_through_the_channel() {
    let ours = admission();
    let identity = ours.identity();
    assert_eq!(identity.network_epoch, "e3");
    assert_eq!(identity.mark, 0x8000_0007);
    assert!(identity.policy_digest.starts_with("sha256:"));
    let back = Admission::from_identity(&identity, MarkRange::DEFAULT).unwrap();
    assert_eq!(back, ours);
    assert!(same_key(&identity, &ours.key));
    let key = AdmissionKey::from_wire(&ours.key.to_wire(), MarkRange::DEFAULT).unwrap();
    assert_eq!(key, ours.key);
    let mut bad = identity.clone();
    bad.mark = 7;
    assert!(Admission::from_identity(&bad, MarkRange::DEFAULT).is_err());
    let mut bad = identity;
    bad.admission = 0;
    assert!(Admission::from_identity(&bad, MarkRange::DEFAULT).is_err());
}

#[test]
fn an_admit_carries_the_generations_listeners_and_forwards() {
    let plan = AdmitPlan {
        admission: admission(),
        hub: NamespaceIdentity {
            device: 4,
            inode: 4_026_532_000,
        },
        interface: "at00a0123456789".to_string(),
        zone: Zone::new(4_097).unwrap(),
        families: (true, true),
        forwards: vec![Forward {
            guest: (IpAddr::V4(Ipv4Addr::new(169, 254, 0, 22)), 2_049),
            host: (IpAddr::V4(Ipv4Addr::LOCALHOST), 40_000),
        }],
        exports: None,
        counters: Some(LinkCounters {
            rx_bytes: 10,
            rx_packets: 1,
            tx_bytes: 20,
            tx_packets: 2,
        }),
    };
    let admit = plan.message();
    assert_eq!(admit.listeners.len(), 2);
    assert_eq!(admit.listeners[0].address, LISTENER_V4.to_vec());
    assert_eq!(admit.listeners[1].address, LISTENER_V6.to_vec());
    assert!(admit.listeners.iter().all(|l| l.port == 4_097));
    assert_eq!(admit.jail.unwrap().inode, 4_026_532_000);
    assert_eq!(admit.counters.unwrap().tx_bytes, 20);
    let forward = &admit.forwards[0];
    assert_eq!(
        listener_address(forward.guest.as_ref().unwrap()).unwrap(),
        (IpAddr::V4(Ipv4Addr::new(169, 254, 0, 22)), 2_049)
    );
    let v4_only = AdmitPlan {
        families: (true, false),
        ..plan
    };
    assert_eq!(v4_only.listeners().len(), 1);
    assert!(
        listener_address(&agentrun_node_channel::net::v1::Listener {
            address: vec![1, 2, 3],
            port: 1
        })
        .is_err()
    );
}
