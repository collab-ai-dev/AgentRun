use std::io::Write;

use agentrun_fact_wire::common::v1::ContractVersion;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use prost::Message;

use super::*;
use crate::testkit::{self, key};

fn scheduler() -> SchedulerInstanceId {
    SchedulerInstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap()
}

fn session() -> ChannelSession {
    ChannelSession::new(key("node-a", 1), scheduler(), 3).unwrap()
}

fn node_frame(sequence: u64, payload: wire::node_frame::Payload) -> wire::NodeFrame {
    wire::NodeFrame {
        sequence,
        payload: Some(payload),
    }
}

fn ack(session: &ChannelSession) -> wire::Hello {
    session.hello_message()
}

fn acknowledged() -> ChannelSession {
    let mut session = session();
    session.hello();
    let hello = ack(&session);
    assert_eq!(
        session
            .receive(&node_frame(1, wire::node_frame::Payload::HelloAck(hello)))
            .unwrap(),
        Inbound::HelloAck
    );
    session
}

#[test]
fn the_hello_names_the_identity_and_the_sections() {
    assert!(ChannelSession::new(key("node-a", 1), scheduler(), 0).is_err());
    let mut session = session();
    let frame = session.hello();
    assert_eq!(frame.sequence, 1);
    let Some(wire::scheduler_frame::Payload::Hello(hello)) = frame.payload else {
        panic!("not a hello");
    };
    assert_eq!(hello.version, Some(ContractVersion { major: 1, minor: 0 }));
    assert_eq!(hello.node_id, "node-a");
    assert_eq!(hello.stream_epoch, 3);
    assert_eq!(hello.sections.len(), SCHEDULER_SECTIONS.len());
    // The hello vector carries the same fields.
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/placement/messages.valid.json");
    let items: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let item = items.iter().find(|item| item["name"] == "hello").unwrap();
    let bytes = hex::decode(item["bytes_hex"].as_str().unwrap()).unwrap();
    let vector = wire::SchedulerFrame::decode(bytes.as_slice()).unwrap();
    let Some(wire::scheduler_frame::Payload::Hello(vector)) = vector.payload else {
        panic!("not a hello");
    };
    assert_eq!(vector.scheduler_instance_id, hello.scheduler_instance_id);
    assert_eq!(vector.version, hello.version);
    // Later frames rise.
    assert_eq!(session.resync().sequence, 2);
}

#[test]
fn nothing_is_read_before_the_hello_answer() {
    for other in ["node-b", ""] {
        let mut session = session();
        let mut ack = ack(&session);
        ack.node_id = other.to_owned();
        let answer = node_frame(1, wire::node_frame::Payload::HelloAck(ack));
        assert!(session.receive(&answer).is_err(), "{other:?}");
    }
    let mut session = session();
    let state = node_frame(
        1,
        wire::node_frame::Payload::State(facts::StateReport::default()),
    );
    assert!(session.receive(&state).is_err());

    let mut session = ChannelSession::new(key("node-a", 1), scheduler(), 3).unwrap();
    let mut other = ack(&session);
    other.stream_epoch = 4;
    assert!(
        session
            .receive(&node_frame(1, wire::node_frame::Payload::HelloAck(other)))
            .is_err()
    );
    let mut session = ChannelSession::new(key("node-a", 1), scheduler(), 3).unwrap();
    let mut other_major = ack(&session);
    other_major.version = Some(ContractVersion { major: 2, minor: 0 });
    assert!(
        session
            .receive(&node_frame(
                1,
                wire::node_frame::Payload::HelloAck(other_major)
            ))
            .is_err()
    );
}

#[test]
fn a_second_answer_or_a_sequence_that_does_not_rise_is_refused() {
    let mut session = acknowledged();
    let again = ack(&session);
    assert!(
        session
            .receive(&node_frame(2, wire::node_frame::Payload::HelloAck(again)))
            .is_err()
    );
    let mut session = acknowledged();
    let inventory = node_frame(
        1,
        wire::node_frame::Payload::Inventory(testkit::inventory("node-a", 1)),
    );
    assert!(session.receive(&inventory).is_err());
    let inventory = node_frame(
        5,
        wire::node_frame::Payload::Inventory(testkit::inventory("node-a", 1)),
    );
    assert!(matches!(
        session.receive(&inventory).unwrap(),
        Inbound::Fact(FactPayload::Inventory(_))
    ));
}

#[test]
fn ticket_frames_are_read() {
    let mut session = acknowledged();
    let op = "0190f1e2d3c47a5b8c6d7e8f90a1b2c3";
    let ticket_id = "0190f1e2d3c47a5b8c6d7e8f90a1b2c4";
    let inbound = session
        .receive(&node_frame(
            2,
            wire::node_frame::Payload::TicketAck(wire::TicketAck {
                operation_id: op.to_owned(),
                ticket_id: ticket_id.to_owned(),
                queue_revision: 1,
                arrival_unix_ms: 10,
                effective_deadline_unix_ms: 20,
            }),
        ))
        .unwrap();
    assert!(matches!(
        inbound,
        Inbound::TicketAck {
            effective_deadline: UnixMs(20),
            ..
        }
    ));
    let inbound = session
        .receive(&node_frame(
            3,
            wire::node_frame::Payload::TicketRejected(wire::Rejection {
                operation_id: op.to_owned(),
                code: wire::RejectionCode::CapacityUnavailable as i32,
                ..wire::Rejection::default()
            }),
        ))
        .unwrap();
    let Inbound::TicketRejected { rejection, .. } = inbound else {
        panic!("not a rejection");
    };
    // Capacity is illegal in the ticket admission phase.
    assert_eq!(
        rejection.code(),
        agentrun_scheduling::RejectionCode::InvalidRequest
    );
    let inbound = session
        .receive(&node_frame(
            4,
            wire::node_frame::Payload::TicketTerminated(wire::TicketTerminated {
                operation_id: op.to_owned(),
                ticket_id: ticket_id.to_owned(),
                reason: wire::TicketTerminalReason::NodeDraining as i32,
            }),
        ))
        .unwrap();
    assert!(matches!(
        inbound,
        Inbound::TicketTerminated {
            reason: TicketTerminalReason::NodeDraining,
            ..
        }
    ));
}

fn offer(instance: &str) -> wire::ReadyOffer {
    wire::ReadyOffer {
        offer_id: "0190f1e2d3c47a5b8c6d7e8f90a1b2c9".to_owned(),
        offer_fence: 1,
        operation_id: "0190f1e2d3c47a5b8c6d7e8f90a1b2c3".to_owned(),
        node_id: "node-a".to_owned(),
        instance_uid: instance.to_owned(),
        resource_digest: vec![0; 32],
        generation: 1,
        remaining_ttl_ms: 1_000,
        warm_sandbox_id: String::new(),
    }
}

#[test]
fn an_offer_of_another_incarnation_is_refused() {
    let mut session = acknowledged();
    let mine = offer(&testkit::incarnation(1).to_string());
    assert!(matches!(
        session
            .receive(&node_frame(2, wire::node_frame::Payload::ReadyOffer(mine)))
            .unwrap(),
        Inbound::Offer(_)
    ));
    let theirs = offer(&testkit::incarnation(2).to_string());
    assert!(
        session
            .receive(&node_frame(
                3,
                wire::node_frame::Payload::ReadyOffer(theirs)
            ))
            .is_err()
    );
}

#[test]
fn a_compressed_roster_is_refused_on_the_channel() {
    let mut session = acknowledged();
    let delta = facts::RosterDelta::default().encode_to_vec();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(1));
    encoder.write_all(&delta).unwrap();
    let compressed = facts::CompressedFact {
        kind: facts::FactKind::Roster as i32,
        uncompressed_bytes: delta.len() as u32,
        data: encoder.finish().unwrap(),
    };
    assert!(
        session
            .receive(&node_frame(
                2,
                wire::node_frame::Payload::CompressedFact(compressed)
            ))
            .is_err()
    );
}

#[test]
fn a_ticket_for_another_node_is_refused() {
    use agentrun_scheduling::{
        AdmissionGeneration, DomainId, PlacementConstraints, ResourceVector, WaitTicketParts,
    };
    let mut session = acknowledged();
    let parts = |node: NodeKey| WaitTicketParts {
        ticket_id: WaitTicketId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c4").unwrap(),
        operation: OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap(),
        node,
        scheduler: scheduler(),
        tenant: testkit::tenant(0),
        domain: DomainId::default_domain(),
        generation: AdmissionGeneration::FIRST,
        not_after: UnixMs(100),
        arrival: UnixMs(1),
        request: ResourceVector::of(&[("memory", 1)]).unwrap(),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        warm_key: None,
    };
    let mine = WaitTicket::new(parts(key("node-a", 1))).unwrap();
    let frame = session.enqueue_ticket(&mine).unwrap();
    assert!(matches!(
        frame.payload,
        Some(wire::scheduler_frame::Payload::EnqueueTicket(_))
    ));
    let theirs = WaitTicket::new(parts(key("node-b", 1))).unwrap();
    assert!(session.enqueue_ticket(&theirs).is_err());
}
