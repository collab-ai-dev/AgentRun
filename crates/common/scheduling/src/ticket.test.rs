use agentrun_identity::{InstanceId, SchedulerInstanceId, WaitTicketId};

use super::*;
use crate::resource::ResourceName;

fn parts() -> WaitTicketParts {
    WaitTicketParts {
        ticket_id: WaitTicketId::parse("0190f5a87c3e7d4a9b2c000000000001").unwrap(),
        operation: OperationId::parse("0190f5a87c3e7d4a9b2c000000000002").unwrap(),
        node: NodeKey::new(
            NodeId::parse("node-1").unwrap(),
            InstanceId::parse("0190f5a87c3e7d4a9b2c000000000003").unwrap(),
        ),
        scheduler: SchedulerInstanceId::parse("0190f5a87c3e7d4a9b2c000000000004").unwrap(),
        tenant: TenantId::parse("abcd1234").unwrap(),
        domain: DomainId::default_domain(),
        generation: AdmissionGeneration::FIRST,
        not_after: UnixMs(60_000),
        arrival: UnixMs(1_000),
        request: ResourceVector::of(&[("sandbox", 1), ("vcpu", 2_000), ("memory", 1 << 30)])
            .unwrap(),
        meanings: vec![
            ResourceMeaning {
                name: ResourceName::parse("vcpu").unwrap(),
                descriptor_digest: [1; 32],
            },
            ResourceMeaning {
                name: ResourceName::parse("memory").unwrap(),
                descriptor_digest: [2; 32],
            },
        ],
        constraints: PlacementConstraints {
            required_capabilities: vec!["virt.pvm".into(), "net.ipv6".into()],
            mounts: vec![
                MountDemand {
                    provider: "s3".into(),
                    count: 1,
                },
                MountDemand {
                    provider: "nfs".into(),
                    count: 2,
                },
            ],
            ..PlacementConstraints::default()
        },
        warm_key: None,
    }
}

#[test]
fn a_ticket_is_normalized() {
    let ticket = WaitTicket::new(parts()).unwrap();
    let parts = ticket.parts();
    assert_eq!(parts.meanings[0].name.as_str(), "memory");
    assert_eq!(parts.meanings[1].name.as_str(), "vcpu");
    assert_eq!(
        parts.constraints.required_capabilities,
        ["net.ipv6", "virt.pvm"]
    );
    assert_eq!(parts.constraints.mounts[0].provider, "nfs");
    assert!(!ticket.is_late(UnixMs(60_000)));
    assert!(ticket.is_late(UnixMs(60_001)));
}

#[test]
fn a_ticket_asks_for_something_before_its_deadline() {
    let mut empty = parts();
    empty.request = ResourceVector::of(&[("vcpu", 0)]).unwrap();
    assert!(WaitTicket::new(empty).is_err());

    let mut late = parts();
    late.arrival = UnixMs(60_001);
    assert!(WaitTicket::new(late).is_err());

    let mut twice = parts();
    twice.meanings.push(twice.meanings[0].clone());
    assert!(WaitTicket::new(twice).is_err());
}

#[test]
fn constraints_are_checked() {
    let artifact =
        agentrun_identity::ArtifactId::parse("art1-abcd1234-0190f5a87c3e7d4a9b2c000000000005")
            .unwrap();
    let template = TemplateVersion::parse("abcd1234/base@3").unwrap();
    let both = PlacementConstraints {
        template: Some(template.clone()),
        registered_template: Some(artifact),
        ..PlacementConstraints::default()
    };
    assert!(both.normalize().is_err());
    let one = PlacementConstraints {
        template: Some(template),
        ..PlacementConstraints::default()
    };
    assert!(one.normalize().is_ok());

    for constraints in [
        PlacementConstraints {
            required_capabilities: vec!["a".into(), "a".into()],
            ..PlacementConstraints::default()
        },
        PlacementConstraints {
            memory_backends: vec![String::new()],
            ..PlacementConstraints::default()
        },
        PlacementConstraints {
            mounts: vec![MountDemand {
                provider: "s3".into(),
                count: 0,
            }],
            ..PlacementConstraints::default()
        },
        PlacementConstraints {
            mounts: vec![
                MountDemand {
                    provider: "s3".into(),
                    count: 1,
                },
                MountDemand {
                    provider: "s3".into(),
                    count: 2,
                },
            ],
            ..PlacementConstraints::default()
        },
    ] {
        assert!(constraints.clone().normalize().is_err(), "{constraints:?}");
    }
}

#[test]
fn a_node_judges_a_ticket_by_generation() {
    let first = AdmissionGeneration::FIRST;
    let second = first.next().unwrap();
    assert_eq!(TicketArrival::of(None, first), TicketArrival::New);
    assert_eq!(TicketArrival::of(Some(second), first), TicketArrival::Stale);
    assert_eq!(
        TicketArrival::of(Some(first), first),
        TicketArrival::Requeued
    );
    assert_eq!(
        TicketArrival::of(Some(first), second),
        TicketArrival::Supersedes
    );
}

#[test]
fn terminal_reasons_have_their_wire_text() {
    for (reason, text) in [
        (TicketTerminalReason::Cancelled, "cancelled"),
        (TicketTerminalReason::TicketExpired, "ticket_expired"),
        (
            TicketTerminalReason::GenerationSuperseded,
            "generation_superseded",
        ),
        (TicketTerminalReason::NodeDraining, "node_draining"),
    ] {
        assert_eq!(reason.to_string(), text);
        assert_eq!(
            serde_json::to_string(&reason).unwrap(),
            format!("\"{text}\"")
        );
    }
}
