use agentrun_cp_placement::client::CallOutcome;
use agentrun_identity::{InstanceId, NodeId, NodeTag, Uuid};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{MEMORY, PlacementConstraints, SANDBOX, VCPU};

use super::*;
use crate::facts::{ChannelReporter, NodeReport, NodeTraits, WireCatalog, inventory};
use crate::node::Start;

const NOW: UnixMs = UnixMs(1_767_225_600_000);

fn key() -> NodeKey {
    NodeKey::new(
        NodeId::parse("node-0").unwrap(),
        InstanceId::from_boot(1_767_225_600, Uuid::from_bytes([4; 16])),
    )
}

fn allocatable() -> ResourceVector {
    ResourceVector::of(&[(MEMORY, 8 << 30), (SANDBOX, 8), (VCPU, 8_000)]).unwrap()
}

fn tenant() -> TenantId {
    TenantId::from_value(5).unwrap()
}

fn replica() -> Replica {
    let terms: BTreeMap<TenantId, TenantTerms> = [(tenant(), TenantTerms::default())].into();
    Replica::new(
        0,
        1,
        SchedulerInstanceId::from_uuid(Uuid::from_bytes([8; 16])),
        PlacementSettings::default(),
        &terms,
        NOW,
    )
    .unwrap()
}

fn open(r: &mut Replica, catalog: &WireCatalog, reporter: &mut ChannelReporter) {
    r.set_membership([key()].into());
    r.attach(key(), 1, NOW);
    let traits = NodeTraits {
        key: key(),
        tag: NodeTag::from_value(1).unwrap(),
        allocatable: allocatable(),
        beat_secs: 1,
    };
    assert_eq!(
        r.read_fact(
            &key(),
            &FactPayload::inventory(inventory(&traits, catalog)),
            NOW
        ),
        FactOutcome::Read
    );
    let full = reporter.full(&NodeReport::default(), catalog);
    assert_eq!(
        r.read_fact(&key(), &FactPayload::state(full), NOW),
        FactOutcome::Read
    );
    // Both wait as one.
    assert_eq!(r.facts_waiting(), 1);
    assert!(r.take_facts(NOW) && !r.take_facts(NOW));
    assert!(r.view().is_live(&key()));
}

fn place(operation: OperationId) -> PlaceRequest {
    PlaceRequest {
        operation,
        tenant: tenant(),
        arrival: NOW,
        not_after: NOW.plus(30_000),
        queue_until: UnixMs(u64::MAX),
        request: ResourceVector::of(&[(MEMORY, 512 << 20), (SANDBOX, 1), (VCPU, 1_000)]).unwrap(),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        workload: Start {
            tenant: tenant().to_string(),
            ttl_secs: 60,
            warm_key: None,
        }
        .encode(),
        kind: agentrun_cp_placement::engine::CreateKind::Create { stock: None },
    }
}

#[test]
fn a_turn_applies_answers_then_runs_a_round_with_the_production_engine() {
    let catalog = WireCatalog::standard().unwrap();
    let mut reporter = ChannelReporter::new();
    let mut r = replica();
    open(&mut r, &catalog, &mut reporter);
    let op = OperationId::from_uuid(Uuid::from_bytes([1; 16]));
    r.submit(place(op), NOW).unwrap();
    assert_eq!(r.submit(place(op), NOW), Err(Reason::Duplicate));
    assert!(r.has_work());
    let report = r.turn(NOW.plus(1), false).unwrap();
    assert!(report.rounded);
    assert!(report.room.is_some());
    let (dispatch, node) = report
        .effects
        .iter()
        .find_map(|e| match e {
            Effect::TryCreate { dispatch, node, .. } => Some((*dispatch, node.clone())),
            _ => None,
        })
        .expect("a direct create to the only node");
    assert_eq!(node, key());
    // The node's answer arrives: the next turn settles the caller.
    let sandbox = agentrun_identity::SandboxId::create_attempt(
        tenant(),
        op,
        key().incarnation,
        NodeTag::from_value(1).unwrap(),
    );
    let ready = wire::CreateReply {
        operation_id: op.to_string(),
        outcome: Some(wire::create_reply::Outcome::Ready(wire::CreateAccepted {
            node_operation_id: "n".to_owned(),
            capacity_revision: 2,
            served_from: wire::ServedFrom::Template as i32,
            sandbox_id: sandbox.to_string(),
            record: b"{}".to_vec(),
        })),
    };
    r.deliver(Turned::Result(DispatchResult::Direct {
        operation: op,
        dispatch,
        node: key(),
        outcome: CallOutcome::Answered(ready),
    }));
    let report = r.turn(NOW.plus(5), false).unwrap();
    let placed = report
        .effects
        .iter()
        .find_map(|e| match e {
            Effect::Settle {
                outcome: Ok(placed),
                ..
            } => Some(placed.sandbox),
            _ => None,
        })
        .expect("the caller is answered");
    assert_eq!(placed, sandbox);
}

#[test]
fn a_cancelled_caller_is_settled_at_the_next_turn() {
    let catalog = WireCatalog::standard().unwrap();
    let mut reporter = ChannelReporter::new();
    let mut r = replica();
    open(&mut r, &catalog, &mut reporter);
    let op = OperationId::from_uuid(Uuid::from_bytes([2; 16]));
    r.submit(place(op), NOW).unwrap();
    r.cancel(op);
    let report = r.turn(NOW.plus(1), false).unwrap();
    assert!(report.effects.iter().any(|e| matches!(
        e,
        Effect::Settle { operation, outcome: Err(why), .. } if *operation == op && why.reason == Reason::Cancelled
    )));
}

#[test]
fn a_report_the_scheduler_refuses_ends_the_channel_and_a_detach_tells_the_engine() {
    let catalog = WireCatalog::standard().unwrap();
    let mut reporter = ChannelReporter::new();
    let mut r = replica();
    open(&mut r, &catalog, &mut reporter);
    // Committed past allocatable: the scheduler's checks refuse the report.
    let mut bad = NodeReport {
        committed: allocatable().checked_add(&allocatable()).unwrap(),
        ..NodeReport::default()
    };
    bad.tenants.insert(tenant(), bad.committed.clone());
    let change = reporter.change(&bad, &catalog);
    assert_eq!(
        r.read_fact(&key(), &FactPayload::state(change), NOW),
        FactOutcome::End
    );
    r.detached(&key());
    assert!(!r.channel_is(&key(), 1));
    assert!(!r.view().is_live(&key()));
    assert!(r.has_work(), "the engine hears of the detach");
    // A membership without the node leaves nothing attached.
    assert!(r.set_membership(BTreeSet::new()).is_empty());
}
