use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_derived::{DerivedConfig, MemoryBackend};
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{NodeId, SandboxId, TenantId};
use agentrun_internal_api::models::NodeRegistrySnapshot;
use serde_json::{Value, json};

use super::*;
use crate::clock::ManualClock;
use crate::derived::AnyBackend;
use crate::nodes::NodeAdmissions;
use crate::store::StoreClient;
use crate::testkit::{Scripted, error_body, node_record, read_at, record};

/// The time of the tests, in Unix milliseconds.
const NOW_MS: u64 = 1_800_000_000_000;
const PATIENCE: Duration = Duration::from_secs(5);
const STORE: &str = "http://store";
const SNAPSHOT: &str = "/internal/v1/nodes/snapshot";
const WATCH: &str = "/internal/v1/nodes/watch?epoch=e&after=1&limit=256";
const A: &str = "http://nodea";
const B: &str = "http://nodeb";
const ID: &str = "ar1-tenant01-0000000000000000000000001-node0001";
const ARTIFACT: &str = "art1-tenant01-0190f0e87c1a70008000000000000001";

struct Fixture {
    scripted: Arc<Scripted>,
    owner: OwnerResolution,
    derived: Arc<Derived>,
    clock: ManualClock,
}

fn sandbox() -> SandboxId {
    SandboxId::parse(ID).unwrap()
}

fn tenant() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

fn registry() -> NodeRegistrySnapshot {
    NodeRegistrySnapshot {
        epoch: "e".to_owned(),
        revision: 1,
        nodes: vec![
            node_record(
                "nodea",
                agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
                "node0001",
                A,
            ),
            node_record(
                "nodeb",
                agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(2)),
                "node0002",
                B,
            ),
        ],
    }
}

fn fixture(loaded: bool) -> Fixture {
    let scripted = Arc::new(Scripted::default());
    let mut admissions = NodeAdmissions::new();
    admissions.admit(
        NodeId::parse("nodea").unwrap(),
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        Arc::from("control-a-0123456789abc"),
    );
    admissions.admit(
        NodeId::parse("nodeb").unwrap(),
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(2)),
        Arc::from("control-b-0123456789abc"),
    );
    let admissions = Arc::new(admissions);
    let clock = ManualClock::new(NOW_MS);
    let nodes = Arc::new(NodeTable::new());
    nodes.set_admissions(Arc::clone(&admissions));
    if loaded {
        nodes.install(registry(), read_at(NOW_MS));
    }
    let client = Arc::new(NodeClient::new(scripted.clone(), admissions));
    let store = Arc::new(StoreClient::new(
        scripted.clone(),
        STORE,
        Arc::from("store-token-0123456789"),
    ));
    let derived = Arc::new(
        Derived::new(
            Arc::new(AnyBackend::Memory(MemoryBackend::new(0))),
            DerivedConfig::api_server("test"),
        )
        .unwrap(),
    );
    let registry = NodeRegistry::new(
        nodes,
        Arc::clone(&store),
        Arc::new(clock.clone()),
        Duration::from_millis(500),
    );
    let owner = OwnerResolution::new(
        Arc::new(registry),
        client,
        store,
        derived.clone(),
        Arc::new(clock.clone()),
        Duration::from_millis(200),
    );
    Fixture {
        scripted,
        owner,
        derived,
        clock,
    }
}

fn read_path() -> String {
    format!("/internal/v1/sandboxes/{ID}?tenant_id=tenant01")
}

fn anchor_path() -> String {
    format!("/internal/v1/anchors/{ID}")
}

fn holds(f: &Fixture, origin: &str, node: &str, instance: u128) {
    let body = serde_json::to_value(record(
        ID,
        node,
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(instance)),
    ))
    .unwrap();
    f.scripted.answer(origin, "GET", &read_path(), 200, body);
}

fn restore_spec() -> Value {
    let r = record(
        ID,
        "nodea",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
    );
    json!({
        "template_ref": r.template_ref,
        "backend": r.backend,
        "cpu_template": r.cpu_template,
        "resources": r.resources,
        "class": r.class,
        "limits": r.limits,
        "labels": r.labels,
        "effective_lifecycle": r.effective_lifecycle,
        "effective_network": r.effective_network,
        "created_at": 1,
    })
}

/// The anchor of a restore on node B, still pending or confirmed.
fn active(pending: bool) -> Value {
    let node = |name: &str, n: u128| json!({"node_id": name, "instance_uid": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(n))});
    let pending = pending.then(|| {
        json!({
            "artifact_id": ARTIFACT, "manifest_digest": format!("sha256:{}", "a".repeat(64)),
            "source": node("nodea", 1), "resume_mode": "memory_restore",
            "operation_id": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(5)),
            "lease_until": 0, "assigned_at": 0,
        })
    });
    json!({
        "state": "active", "sandbox_id": ID, "tenant_id": "tenant01", "tenancy": "2",
        "owner": node("nodeb", 2), "restore_spec": restore_spec(), "pending": pending,
        "expires_at": 0, "updated_at": 5,
    })
}

fn code(error: ApiError) -> PublicCode {
    error.public_code(OperationKind::Other)
}

/// A read of a node's record and its roster write the same key: whichever speaks last, the
/// directory says one thing of a state.
#[test]
fn a_record_and_a_roster_say_the_same_of_each_state() {
    use NodeSandboxLifecycle as S;
    let f = fixture(true);
    let view = f.owner.nodes().view();
    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let node = view.incarnation("nodea", &instance).unwrap();
    let mut record = record(ID, "nodea", instance);
    for (state, number) in [
        (S::Creating, 1),
        (S::CreatingFromArtifact, 2),
        (S::Running, 3),
        (S::Snapshotting, 4),
        (S::Pausing, 5),
        (S::PausedLocalReady, 6),
        (S::Resuming, 7),
        (S::Forking, 8),
        (S::RollingBack, 9),
        (S::Killing, 10),
        (S::Archiving, 11),
        (S::Quarantined, 13),
    ] {
        record.state = state;
        let read = entry_of(node, &record).unwrap().state;
        assert_eq!(read, crate::facts::hint_of(number), "{state:?}");
    }
    // Neither a run that ended nor stock that nobody took is anybody's sandbox to route to.
    for state in [S::TerminalLocal, S::Warm] {
        record.state = state;
        assert!(entry_of(node, &record).is_none(), "{state:?}");
    }
}

#[tokio::test]
async fn another_tenant_s_sandbox_is_absent() {
    let f = fixture(true);
    let other = TenantId::parse("tenant02").unwrap();
    assert_eq!(
        code(
            f.owner
                .resolve(other, sandbox(), PATIENCE)
                .await
                .unwrap_err()
        ),
        PublicCode::NotFound
    );
}

#[tokio::test]
async fn no_node_table_is_owner_unavailable() {
    let f = fixture(false);
    assert_eq!(
        code(
            f.owner
                .resolve(tenant(), sandbox(), PATIENCE)
                .await
                .unwrap_err()
        ),
        PublicCode::OwnerUnavailable
    );
}

#[tokio::test]
async fn the_tag_node_holds_the_run_and_it_is_published() {
    let f = fixture(true);
    holds(&f, A, "nodea", 1);
    let Resolved::Node { node, record } = f
        .owner
        .resolve(tenant(), sandbox(), PATIENCE)
        .await
        .unwrap()
    else {
        panic!("not a node");
    };
    assert_eq!(node.node_id.as_str(), "nodea");
    assert_eq!(record.sandbox_id, ID);
    assert!(
        f.derived.view().get(&sandbox()).is_some(),
        "the hint enters the local view"
    );
    assert_eq!(
        f.scripted.count(STORE, "GET", &anchor_path()),
        0,
        "no anchor read"
    );
    // The next resolution proves the hint at its node.
    f.owner
        .resolve(tenant(), sandbox(), PATIENCE)
        .await
        .unwrap();
    assert_eq!(f.scripted.count(A, "GET", &read_path()), 2);
}

#[tokio::test]
async fn not_held_and_no_anchor_is_not_found() {
    let f = fixture(true);
    f.scripted
        .answer(A, "GET", &read_path(), 404, error_body("not_found"));
    f.scripted
        .answer(STORE, "GET", &anchor_path(), 404, error_body("not_found"));
    assert_eq!(
        code(
            f.owner
                .resolve(tenant(), sandbox(), PATIENCE)
                .await
                .unwrap_err()
        ),
        PublicCode::NotFound
    );
}

#[tokio::test]
async fn an_unavailable_tag_node_and_no_anchor_is_owner_unavailable() {
    let f = fixture(true);
    f.scripted
        .answer(STORE, "GET", &anchor_path(), 404, error_body("not_found"));
    assert_eq!(
        code(
            f.owner
                .resolve(tenant(), sandbox(), PATIENCE)
                .await
                .unwrap_err()
        ),
        PublicCode::OwnerUnavailable
    );
}

/// The host a sandbox was born on may be gone long after the sandbox left it.
#[tokio::test]
async fn a_birth_node_that_does_not_answer_blocks_no_sandbox_that_left_it() {
    let f = fixture(true);
    let archived = json!({
        "state": "archived", "sandbox_id": ID, "tenant_id": "tenant01", "tenancy": "1",
        "artifact_id": ARTIFACT, "manifest_digest": format!("sha256:{}", "a".repeat(64)),
        "source": {"node_id": "nodea", "instance_uid": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1))},
        "reverted_owner": null, "resume_mode": "memory_restore", "restore_spec": restore_spec(),
        "expires_at": 0, "updated_at": 5,
    });
    f.scripted
        .answer(STORE, "GET", &anchor_path(), 200, archived);
    let found = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    let Resolved::Archived(anchor) = found.unwrap() else {
        panic!("not archived");
    };
    assert_eq!(anchor.artifact_id, ARTIFACT);
}

#[tokio::test]
async fn the_ended_row_is_gone_and_reads_no_anchor() {
    let f = fixture(true);
    let mut ended = record(
        ID,
        "nodea",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
    );
    ended.state = agentrun_internal_api::models::NodeSandboxLifecycle::TerminalLocal;
    ended.ended_here = Some(true);
    f.scripted.answer(
        A,
        "GET",
        &read_path(),
        200,
        serde_json::to_value(ended).unwrap(),
    );
    assert_eq!(
        code(
            f.owner
                .resolve(tenant(), sandbox(), PATIENCE)
                .await
                .unwrap_err()
        ),
        PublicCode::Gone
    );
    assert_eq!(f.scripted.count(STORE, "GET", &anchor_path()), 0);
}

#[tokio::test]
async fn a_record_of_another_owner_is_not_held() {
    let f = fixture(true);
    holds(&f, A, "nodeb", 2);
    f.scripted
        .answer(STORE, "GET", &anchor_path(), 404, error_body("not_found"));
    assert_eq!(
        code(
            f.owner
                .resolve(tenant(), sandbox(), PATIENCE)
                .await
                .unwrap_err()
        ),
        PublicCode::NotFound
    );
}

#[tokio::test]
async fn the_anchor_decides_after_the_tag_node() {
    let f = fixture(true);
    f.scripted
        .answer(A, "GET", &read_path(), 404, error_body("not_found"));
    for (reason, told) in [
        ("killed", "the sandbox ended"),
        ("expired", "the sandbox ended"),
        (
            "host_lost",
            "the sandbox ended: the machine that ran it was lost",
        ),
    ] {
        let deleted = json!({
            "state": "deleted", "sandbox_id": ID, "tenant_id": "tenant01", "tenancy": "1",
            "reason": reason, "operation_id": null, "source": null, "restore_spec": null,
            "expires_at": 0, "updated_at": 0,
        });
        f.scripted
            .answer(STORE, "GET", &anchor_path(), 200, deleted);
        let refused = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
        let refused = refused.unwrap_err();
        assert_eq!(refused.to_string(), told);
        assert_eq!(code(refused), PublicCode::Gone);
    }

    let archived = json!({
        "state": "archived", "sandbox_id": ID, "tenant_id": "tenant01", "tenancy": "1",
        "artifact_id": ARTIFACT, "manifest_digest": format!("sha256:{}", "a".repeat(64)),
        "source": {"node_id": "nodea", "instance_uid": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1))},
        "reverted_owner": null, "resume_mode": "memory_restore", "restore_spec": restore_spec(),
        "expires_at": 0, "updated_at": 5,
    });
    f.scripted
        .answer(STORE, "GET", &anchor_path(), 200, archived);
    let Resolved::Archived(anchor) = f
        .owner
        .resolve(tenant(), sandbox(), PATIENCE)
        .await
        .unwrap()
    else {
        panic!("not archived");
    };
    assert_eq!(anchor.artifact_id, ARTIFACT);

    let pending = active(true);
    f.scripted
        .answer(STORE, "GET", &anchor_path(), 200, pending);
    let Resolved::Restoring(anchor) = f
        .owner
        .resolve(tenant(), sandbox(), PATIENCE)
        .await
        .unwrap()
    else {
        panic!("no restore is pending");
    };
    assert_eq!(anchor.owner.node_id, "nodeb");

    let moved = active(false);
    f.scripted.answer(STORE, "GET", &anchor_path(), 200, moved);
    assert_eq!(
        code(
            f.owner
                .resolve(tenant(), sandbox(), PATIENCE)
                .await
                .unwrap_err()
        ),
        PublicCode::OwnerUnavailable
    );
    holds(&f, B, "nodeb", 2);
    let Resolved::Node { node, .. } = f
        .owner
        .resolve(tenant(), sandbox(), PATIENCE)
        .await
        .unwrap()
    else {
        panic!("not a node");
    };
    assert_eq!(
        node.node_id.as_str(),
        "nodeb",
        "the anchor's owner, proved by its answer"
    );
}

#[tokio::test]
async fn a_hint_the_owner_does_not_hold_is_dropped() {
    let f = fixture(true);
    holds(&f, B, "nodeb", 2);
    let node_b = f
        .owner
        .nodes()
        .view()
        .get(&NodeId::parse("nodeb").unwrap())
        .cloned()
        .unwrap();
    let moved = record(ID, "nodeb", instance(2));
    let moved = NodeSandboxRecord {
        tenancy: "1".to_owned(),
        ..moved
    };
    f.owner.publish_anchored(&node_b, &moved, "1");
    assert!(f.derived.view().get(&sandbox()).is_some());
    f.scripted
        .answer(B, "GET", &read_path(), 404, error_body("not_found"));
    holds(&f, A, "nodea", 1);
    let Resolved::Node { node, .. } = f
        .owner
        .resolve(tenant(), sandbox(), PATIENCE)
        .await
        .unwrap()
    else {
        panic!("not a node");
    };
    assert_eq!(node.node_id.as_str(), "nodea");
    assert_eq!(f.scripted.count(B, "GET", &read_path()), 1);
}

#[tokio::test]
async fn concurrent_questions_of_one_sandbox_make_one_call() {
    let f = Arc::new(fixture(true));
    f.scripted
        .answer(A, "GET", &read_path(), 404, error_body("not_found"));
    f.scripted
        .answer(STORE, "GET", &anchor_path(), 404, error_body("not_found"));
    f.scripted.delay(Duration::from_millis(50));
    let mut tasks = Vec::new();
    for _ in 0..8 {
        let f = Arc::clone(&f);
        tasks.push(tokio::spawn(async move {
            f.owner
                .resolve(tenant(), sandbox(), PATIENCE)
                .await
                .is_err()
        }));
    }
    for task in tasks {
        assert!(task.await.unwrap());
    }
    assert_eq!(f.scripted.count(A, "GET", &read_path()), 1);
    assert_eq!(f.scripted.count(STORE, "GET", &anchor_path()), 1);
}

/// No anchor of `id` in the store.
fn no_anchor(f: &Fixture, id: &SandboxId) -> String {
    let path = format!("/internal/v1/anchors/{id}");
    f.scripted
        .answer(STORE, "GET", &path, 404, error_body("not_found"));
    path
}

#[tokio::test]
async fn a_tag_no_node_bears_is_absent_and_the_store_is_asked_once_a_second() {
    let f = fixture(true);
    let id = SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0009").unwrap();
    let anchor = no_anchor(&f, &id);
    for _ in 0..100 {
        assert_eq!(
            code(f.owner.resolve(tenant(), id, PATIENCE).await.unwrap_err()),
            PublicCode::NotFound
        );
    }
    assert_eq!(f.scripted.count(STORE, "GET", &anchor), 1);
    assert_eq!(f.scripted.count(STORE, "GET", SNAPSHOT), 0);
    f.clock.advance_ms(1_000);
    f.owner.resolve(tenant(), id, PATIENCE).await.unwrap_err();
    assert_eq!(f.scripted.count(STORE, "GET", &anchor), 2);
}

#[tokio::test]
async fn an_id_younger_than_the_table_is_never_answered_absent() {
    let f = fixture(true);
    // An hour from now by its own word.
    let mut bytes = *agentrun_identity::Uuid::now_v7().as_bytes();
    bytes[..6].copy_from_slice(&(NOW_MS + 3_600_000).to_be_bytes()[2..]);
    let uuid = agentrun_identity::Uuid::from_bytes(bytes);
    let id = SandboxId::from_uuid(tenant(), uuid, "node0009".parse().unwrap());
    let anchor = no_anchor(&f, &id);
    assert_eq!(
        code(f.owner.resolve(tenant(), id, PATIENCE).await.unwrap_err()),
        PublicCode::OwnerUnavailable
    );
    assert_eq!(f.scripted.count(STORE, "GET", &anchor), 0);
}

#[tokio::test]
async fn a_registered_node_this_replica_does_not_admit_is_unavailable_and_never_absent() {
    let f = fixture(true);
    // The host of node B started again: this replica was not told its new incarnation yet.
    let mut restarted = registry();
    restarted.nodes[1].instance.instance_uid =
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(9));
    f.owner.nodes().install(restarted, read_at(NOW_MS + 1));
    let id = SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0002").unwrap();
    let anchor = no_anchor(&f, &id);
    assert_eq!(
        code(f.owner.resolve(tenant(), id, PATIENCE).await.unwrap_err()),
        PublicCode::OwnerUnavailable
    );
    let read = format!("/internal/v1/sandboxes/{id}?tenant_id=tenant01");
    assert_eq!(f.scripted.count(B, "GET", &read), 0, "no token for it");
    // What moved away from it is answered as ever.
    let archived = json!({
        "state": "archived", "sandbox_id": id, "tenant_id": "tenant01", "tenancy": "1",
        "artifact_id": ARTIFACT, "manifest_digest": format!("sha256:{}", "a".repeat(64)),
        "source": {"node_id": "nodea", "instance_uid": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1))},
        "reverted_owner": null, "resume_mode": "memory_restore", "restore_spec": restore_spec(),
        "expires_at": 0, "updated_at": 5,
    });
    f.scripted.answer(STORE, "GET", &anchor, 200, archived);
    assert!(matches!(
        f.owner.resolve(tenant(), id, PATIENCE).await.unwrap(),
        Resolved::Archived(_)
    ));
}

/// A registry read in flight that left the store before `nodeb` registered, and the store's
/// registry with `nodeb` since.
async fn a_registration_behind_a_read() -> (Arc<Fixture>, tokio::task::JoinHandle<()>) {
    let f = Arc::new(fixture(false));
    let answer = |registry: &NodeRegistrySnapshot| {
        let body = serde_json::to_value(registry).unwrap();
        f.scripted.answer(STORE, "GET", SNAPSHOT, 200, body);
    };
    let mut before = registry();
    before.nodes.retain(|node| node.instance.node_id == "nodea");
    answer(&before);
    f.scripted.delay(Duration::from_millis(50));
    let reader = Arc::clone(&f);
    let earlier = tokio::spawn(async move {
        reader.owner.registry().refresh().await.unwrap();
    });
    while f.scripted.count(STORE, "GET", SNAPSHOT) == 0 {
        tokio::task::yield_now().await;
    }
    let mut feed = registry();
    let event = json!({"revision": 2, "node": feed.nodes.remove(1)});
    let page = json!({"epoch": "e", "reset": false, "more": false, "requested_after": 1, "current_revision": 2, "events": [event]});
    f.scripted.answer(STORE, "GET", WATCH, 200, page);
    (f, earlier)
}

#[tokio::test]
async fn a_refresh_sees_what_registered_after_the_read_in_flight_began() {
    let (f, earlier) = a_registration_behind_a_read().await;
    let mut callers = Vec::new();
    for _ in 0..8 {
        let f = Arc::clone(&f);
        callers.push(tokio::spawn(async move {
            f.owner.registry().refresh().await.unwrap();
            f.owner.nodes().view().len()
        }));
    }
    for caller in callers {
        assert_eq!(caller.await.unwrap(), 2);
    }
    earlier.await.unwrap();
    // The callers share the one read that follows.
    assert_eq!(f.scripted.count(STORE, "GET", SNAPSHOT), 1);
    assert_eq!(f.scripted.count(STORE, "GET", WATCH), 1);
}

#[tokio::test(start_paused = true)]
async fn a_run_was_handed_out_once_the_directory_names_it_as_one_that_serves() {
    let f = fixture(true);
    let anchor: ActiveAnchor = serde_json::from_value(active(true)).unwrap();
    let entry = |tenancy, state| Entry {
        sandbox_id: ID.to_owned(),
        data_plane_address: "https://nodeb.data.test:443".to_owned(),
        state,
        warm: None,
        version: Version {
            tenancy,
            owner: Owner {
                node_id: anchor.owner.node_id.clone(),
                instance: instance_text(&anchor.owner.instance_uid),
            },
            seq: tenancy * 10 + u64::from(state == HintState::Running),
        },
    };
    let tenancy: u64 = anchor.tenancy.parse().unwrap();
    assert!(!f.owner.was_handed_out(&sandbox(), &anchor).await);
    // An earlier stay at the same node is another run.
    f.derived
        .publish(entry(tenancy - 1, HintState::Running))
        .unwrap();
    assert!(!f.owner.was_handed_out(&sandbox(), &anchor).await);
    f.derived
        .publish(entry(tenancy, HintState::Restoring))
        .unwrap();
    assert!(!f.owner.was_handed_out(&sandbox(), &anchor).await);
    f.derived
        .publish(entry(tenancy, HintState::Running))
        .unwrap();
    assert!(f.owner.was_handed_out(&sandbox(), &anchor).await);
}

#[test]
fn a_sandbox_whose_restore_is_pending_reads_as_restoring_from_its_archive() {
    let anchor: ActiveAnchor = serde_json::from_value(active(true)).unwrap();
    let read = crate::convert::restoring(&anchor).unwrap();
    assert_eq!(read.state, agentrun_api::models::SandboxState::Restoring);
    assert!(read.archived);
    assert_eq!(read.checkpoint_artifact_id.as_deref(), Some(ARTIFACT));
    assert!(read.data_plane.is_none() && read.execution_id.is_none());
    // A confirmed one is read at its node.
    let confirmed: ActiveAnchor = serde_json::from_value(active(false)).unwrap();
    assert!(crate::convert::restoring(&confirmed).is_err());
}

fn instance(n: u128) -> agentrun_identity::Uuid {
    agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(n))
}

/// An answer of node A as its incarnation `n`.
fn answers_as(f: &Fixture, n: u128, ended: bool) {
    let mut row = record(ID, "nodea", instance(n));
    if ended {
        row.state = NodeSandboxLifecycle::TerminalLocal;
        row.ended_here = Some(true);
    }
    let body = serde_json::to_value(row).unwrap();
    f.scripted.answer(A, "GET", &read_path(), 200, body);
}

#[tokio::test]
async fn a_node_that_answers_as_a_later_incarnation_shows_that_the_table_is_behind() {
    let f = fixture(true);
    no_anchor(&f, &sandbox());
    answers_as(&f, 9, false);
    let error = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    assert_eq!(code(error.unwrap_err()), PublicCode::OwnerUnavailable);
    assert!(f.derived.view().get(&sandbox()).is_none());
    // The table heard of it: the same question finds the run.
    let mut admissions = NodeAdmissions::new();
    let node = NodeId::parse("nodea").unwrap();
    admissions.admit(node, instance(9), Arc::from("control-a-0123456789abc"));
    let admissions = Arc::new(admissions);
    f.owner.client.set_admissions(Arc::clone(&admissions));
    let mut later = registry();
    later.revision += 1;
    later.nodes[0].instance.instance_uid = instance(9);
    f.owner.nodes().set_admissions(admissions);
    f.owner.nodes().install(later, read_at(NOW_MS + 1));
    let found = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    let Resolved::Node { node, .. } = found.unwrap() else {
        panic!("not a node");
    };
    assert_eq!(node.instance, instance(9));
}

/// What a proxy before a node says is not the node's word, whatever its status.
#[tokio::test]
async fn a_404_that_is_not_a_node_s_answer_proves_nothing() {
    let f = fixture(true);
    for foreign in [json!("<html>404</html>"), json!({"error": "no such route"})] {
        f.scripted.answer(A, "GET", &read_path(), 404, foreign);
        no_anchor(&f, &sandbox());
        let error = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
        assert_eq!(code(error.unwrap_err()), PublicCode::OwnerUnavailable);
    }
}

/// An anchor settles where the run is, so nobody waits past the guess's bound for it; without one
/// only the node that made the sandbox can say.
#[tokio::test(start_paused = true)]
async fn a_tag_node_that_hangs_is_waited_for_within_its_own_bound() {
    for (anchored, waited_ms) in [(true, 200), (false, 1_000)] {
        let f = fixture(true);
        f.scripted.slow(A, Duration::from_secs(3_600));
        no_anchor(&f, &sandbox());
        if anchored {
            let anchor = active(false);
            f.scripted.answer(STORE, "GET", &anchor_path(), 200, anchor);
            holds_moved(&f);
        }
        let began = tokio::time::Instant::now();
        let found = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
        match found {
            Ok(found) => assert!(anchored && matches!(found, Resolved::Node { .. })),
            Err(error) => {
                assert_eq!(code(error), PublicCode::OwnerUnavailable);
                assert!(!anchored);
            }
        }
        assert_eq!(began.elapsed(), Duration::from_millis(waited_ms));
        assert_eq!(f.scripted.count(A, "GET", &read_path()), 1);
    }
}

/// A node may take longer to answer than a guess is waited for. Of a sandbox with no anchor its word
/// still settles all, and it is asked once.
#[tokio::test(start_paused = true)]
async fn the_late_word_of_the_node_that_made_a_sandbox_counts() {
    let late = || {
        let f = fixture(true);
        f.scripted.slow(A, Duration::from_millis(600));
        no_anchor(&f, &sandbox());
        f
    };
    let f = late();
    holds(&f, A, "nodea", 1);
    let found = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    assert!(matches!(found.unwrap(), Resolved::Node { .. }));

    for (status, says, told, reads) in [
        (410, "gone", PublicCode::Gone, 1),
        // The run may have left the node after the anchor was read: it is read again.
        (404, "not_found", PublicCode::NotFound, 2),
    ] {
        let f = late();
        f.scripted
            .answer(A, "GET", &read_path(), status, error_body(says));
        let error = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
        assert_eq!(code(error.unwrap_err()), told);
        assert_eq!(f.scripted.count(A, "GET", &read_path()), 1);
        assert_eq!(f.scripted.count(STORE, "GET", &anchor_path()), reads);
    }

    let f = late();
    f.scripted
        .answer(A, "GET", &read_path(), 404, error_body("not_found"));
    f.scripted
        .answer(STORE, "GET", &anchor_path(), 200, active(false));
    f.scripted
        .answer_once(STORE, "GET", &anchor_path(), 404, error_body("not_found"));
    holds_moved(&f);
    let found = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    let Resolved::Node { node, .. } = found.unwrap() else {
        panic!("not a node");
    };
    assert_eq!(node.node_id.as_str(), "nodeb");
}

/// The row of node B at the tenancy that the anchor gave it.
fn holds_moved(f: &Fixture) {
    let mut row = record(ID, "nodeb", instance(2));
    row.tenancy = "2".to_owned();
    let row = serde_json::to_value(row).unwrap();
    f.scripted.answer(B, "GET", &read_path(), 200, row);
}

#[tokio::test]
async fn a_silent_birth_node_leaves_the_word_to_the_anchor_s_owner() {
    let f = fixture(true);
    f.scripted
        .answer(STORE, "GET", &anchor_path(), 200, active(false));
    holds_moved(&f);
    let found = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    let Resolved::Node { node, .. } = found.unwrap() else {
        panic!("not a node");
    };
    assert_eq!(node.node_id.as_str(), "nodeb");
    // Nobody asks the silent one again.
    f.owner
        .resolve(tenant(), sandbox(), PATIENCE)
        .await
        .unwrap();
    assert_eq!(f.scripted.count(A, "GET", &read_path()), 1);
    assert_eq!(f.scripted.count(STORE, "GET", &anchor_path()), 1);
}

#[tokio::test]
async fn an_anchor_that_leads_nowhere_or_cannot_be_read_proves_nothing() {
    let f = fixture(true);
    f.scripted
        .answer(A, "GET", &read_path(), 404, error_body("not_found"));
    let mut elsewhere = active(false);
    elsewhere["owner"] = json!({"node_id": "nodez", "instance_uid": instance(7)});
    for (status, body) in [
        (200, elsewhere),
        (200, json!({"state": "unheard_of"})),
        (404, json!("<html>404</html>")),
        (500, error_body("internal")),
        (503, error_body("owner_unavailable")),
    ] {
        f.scripted
            .answer(STORE, "GET", &anchor_path(), status, body.clone());
        let error = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
        let told = code(error.unwrap_err());
        assert_eq!(told, PublicCode::OwnerUnavailable, "{status} {body}");
    }
}

/// Whoever asks for a protected sandbox whose node is silent learns how old its replica is: from
/// the anchor that was read for its owner, and by no other question to the store.
#[tokio::test]
async fn the_refusal_of_a_silent_owner_says_when_the_last_replica_was_committed() {
    let f = fixture(true);
    f.scripted
        .answer(A, "GET", &read_path(), 404, error_body("not_found"));
    let mut protected = active(false);
    protected["replica"] = json!({
        "artifact_id": ARTIFACT, "manifest_digest": format!("sha256:{}", "a".repeat(64)),
        "resume_mode": "memory_restore", "round": 3, "committed_at": 1_700_000_000_123_i64,
    });
    let mut gone = protected.clone();
    gone["owner"] = json!({"node_id": "nodez", "instance_uid": instance(7)});
    let told = Some(1_700_000_000_123);
    for (n, (anchor, at)) in [(protected, told), (gone, told), (active(false), None)]
        .into_iter()
        .enumerate()
    {
        f.scripted.answer(STORE, "GET", &anchor_path(), 200, anchor);
        let error = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
        let error = error.unwrap_err();
        assert_eq!(error.replicated_at(), at);
        assert_eq!(code(error), PublicCode::OwnerUnavailable);
        assert_eq!(f.scripted.count(STORE, "GET", &anchor_path()), n + 1);
    }
}

/// The entry of a run at the node `id`, `n` its incarnation.
fn hint(id: &str, n: u128, tenancy: u64) -> Entry {
    Entry {
        sandbox_id: ID.to_owned(),
        data_plane_address: format!("https://{id}.data.test:443"),
        state: HintState::Running,
        warm: None,
        version: Version {
            tenancy,
            owner: Owner {
                node_id: id.to_owned(),
                instance: instance_text(&instance(n)),
            },
            seq: 9,
        },
    }
}

/// A higher tenancy wins over every other hint, so one of a node that is gone would stand for ever.
#[tokio::test]
async fn a_hint_of_a_node_that_left_the_table_gives_way_to_the_node_of_the_tag() {
    let f = fixture(true);
    f.derived.publish(hint("nodez", 9, 7)).unwrap();
    holds(&f, A, "nodea", 1);
    no_anchor(&f, &sandbox());
    for asked in 1..=2 {
        let found = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
        assert!(matches!(found.unwrap(), Resolved::Node { .. }));
        assert_eq!(f.scripted.count(A, "GET", &read_path()), asked);
        let held = f.derived.view().get(&sandbox()).expect("a hint");
        assert_eq!(held.version.owner.node_id, "nodea");
    }
    assert_eq!(f.scripted.calls_to(B) + f.scripted.calls_to(STORE), 0);
}

#[tokio::test]
async fn three_nodes_that_disown_a_sandbox_are_each_asked_once() {
    const C: &str = "http://nodec";
    let f = fixture(true);
    let mut admissions = NodeAdmissions::new();
    for (n, name) in ["nodea", "nodeb", "nodec"].into_iter().enumerate() {
        let node = NodeId::parse(name).unwrap();
        admissions.admit(node, instance(n as u128 + 1), Arc::from("control"));
    }
    let admissions = Arc::new(admissions);
    f.owner.client.set_admissions(Arc::clone(&admissions));
    let mut three = registry();
    three.revision += 1;
    let third = node_record("nodec", instance(3), "node0003", C);
    three.nodes.push(third);
    f.owner.nodes().set_admissions(admissions);
    f.owner.nodes().install(three, read_at(NOW_MS + 1));
    // The hint says node B, the tag node A, the anchor node C.
    f.derived.publish(hint("nodeb", 2, 1)).unwrap();
    let mut there = active(false);
    there["owner"] = json!({"node_id": "nodec", "instance_uid": instance(3)});
    f.scripted.answer(STORE, "GET", &anchor_path(), 200, there);
    for origin in [A, B, C] {
        f.scripted
            .answer(origin, "GET", &read_path(), 404, error_body("not_found"));
    }
    let error = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    assert_eq!(code(error.unwrap_err()), PublicCode::NotFound);
    assert_eq!([A, B, C].map(|origin| f.scripted.calls_to(origin)), [1; 3]);
    assert_eq!(f.scripted.calls_to(STORE), 1);
}

/// A hint at a higher tenancy wins over every other, in every replica: a node that states one
/// would have the traffic of any sandbox it names.
#[tokio::test]
async fn a_node_s_word_alone_leads_nobody_to_a_run_it_did_not_make() {
    let f = fixture(true);
    let view = f.owner.nodes().view();
    let node = |id: &str| Arc::clone(view.get(&NodeId::parse(id).unwrap()).unwrap());
    let row = |id: &str, n, tenancy: &str| NodeSandboxRecord {
        tenancy: tenancy.to_owned(),
        ..record(ID, id, instance(n))
    };
    let led_to = || f.derived.view().get(&sandbox()).map(|held| held.version);

    // The node of the tag says that the sandbox came back to it. Who asks is answered.
    let returned = serde_json::to_value(row("nodea", 1, "5")).unwrap();
    f.scripted.answer(A, "GET", &read_path(), 200, returned);
    let found = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    assert!(matches!(found.unwrap(), Resolved::Node { .. }));
    assert_eq!(led_to(), None);
    // Another node says that it made the sandbox, or that it was restored there.
    for tenancy in ["0", "5"] {
        f.owner.publish(&node("nodeb"), &row("nodeb", 2, tenancy));
        assert_eq!(led_to(), None, "{tenancy}");
    }
    // The anchor names the node at another tenancy, then at this one.
    let mut anchor = active(false);
    anchor["owner"] = json!({"node_id": "nodea", "instance_uid": instance(1)});
    for (tenancy, vouched) in [("4", false), ("5", true)] {
        anchor["tenancy"] = json!(tenancy);
        f.scripted
            .answer(STORE, "GET", &anchor_path(), 200, anchor.clone());
        let past = Some(Tried::Disowned(instance(1)));
        let found = f.owner.past_hints(sandbox(), past).await;
        assert!(matches!(found.unwrap(), Resolved::Node { .. }));
        assert_eq!(led_to().is_some(), vouched, "{tenancy}");
    }
    // From here on the node's word on that stay is enough, and on no other.
    for (tenancy, seq) in [("5", "90"), ("6", "91")] {
        let mut later = row("nodea", 1, tenancy);
        later.seq = seq.to_owned();
        f.owner.publish(&node("nodea"), &later);
        let held = led_to().unwrap();
        assert_eq!((held.tenancy, held.seq), (5, 90), "{tenancy}");
    }
}

#[tokio::test]
async fn an_earlier_incarnation_s_record_is_not_held_and_its_end_is_an_end() {
    let f = fixture(true);
    no_anchor(&f, &sandbox());
    answers_as(&f, 0, false);
    let error = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    assert_eq!(code(error.unwrap_err()), PublicCode::NotFound);
    // An ended row states the node's present incarnation, which the table may not know.
    for n in [0, 1, 9] {
        answers_as(&f, n, true);
        let error = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
        assert_eq!(code(error.unwrap_err()), PublicCode::Gone, "{n}");
    }
}

#[tokio::test]
async fn the_word_of_the_anchor_s_owner_is_a_proof_and_its_silence_is_none() {
    let f = fixture(true);
    f.scripted
        .answer(A, "GET", &read_path(), 404, error_body("not_found"));
    let settled = json!({
        "state": "active", "sandbox_id": ID, "tenant_id": "tenant01", "tenancy": "2",
        "owner": {"node_id": "nodeb", "instance_uid": instance(2)},
        "restore_spec": restore_spec(), "pending": null, "expires_at": 0, "updated_at": 5,
    });
    f.scripted
        .answer(STORE, "GET", &anchor_path(), 200, settled.clone());
    let error = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    assert_eq!(code(error.unwrap_err()), PublicCode::OwnerUnavailable);
    f.scripted
        .answer(B, "GET", &read_path(), 404, error_body("not_found"));
    let error = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    assert_eq!(code(error.unwrap_err()), PublicCode::NotFound);

    // A verb found node A without the run, and it was restored there before the anchor was read:
    // the earlier word proves nothing.
    let mut here = settled;
    here["owner"] = json!({"node_id": "nodea", "instance_uid": instance(1)});
    f.scripted.answer(STORE, "GET", &anchor_path(), 200, here);
    holds(&f, A, "nodea", 1);
    let disowned = Some(Tried::Disowned(instance(1)));
    let resolved = f.owner.past_hints(sandbox(), disowned).await;
    assert!(matches!(resolved.unwrap(), Resolved::Node { .. }));
    // One that did not answer the verb is not waited for again.
    let asked = f.scripted.count(A, "GET", &read_path());
    let unreached = Some(Tried::Unreached(instance(1)));
    let error = f.owner.past_hints(sandbox(), unreached).await;
    assert_eq!(code(error.unwrap_err()), PublicCode::OwnerUnavailable);
    assert_eq!(f.scripted.count(A, "GET", &read_path()), asked);
}

#[tokio::test]
async fn a_hinted_node_may_be_slower_than_a_guess() {
    let f = fixture(true);
    holds(&f, A, "nodea", 1);
    f.owner
        .resolve(tenant(), sandbox(), PATIENCE)
        .await
        .unwrap();
    tokio::time::pause();
    // Longer than the question to a tag node waits.
    f.scripted.delay(Duration::from_millis(300));
    let resolved = f.owner.resolve(tenant(), sandbox(), PATIENCE).await;
    assert!(matches!(resolved.unwrap(), Resolved::Node { .. }));
}
