use agentrun_identity::OperationId;
use agentrun_internal_api::models::NodeWatchEvent;

use super::*;
use crate::clock::ManualClock;
use crate::testkit::{Scripted, node_record, read_at};

const STORE: &str = "http://store";
const SNAPSHOT: &str = "/internal/v1/nodes/snapshot";
/// The time the tests start at, in Unix milliseconds.
const T0: u64 = 1_800_000_000_000;

fn instance(n: u128) -> Uuid {
    Uuid::from_bytes(n.to_be_bytes())
}

/// The record of node `n`, at its incarnation `incarnation`.
fn row(n: u32, incarnation: u128) -> NodeRecord {
    node_record(
        &format!("node{n}"),
        instance(incarnation),
        &format!("node{n:04}"),
        &format!("http://node{n}"),
    )
}

/// Admissions of each `(node, incarnation)`.
fn admits(nodes: &[(u32, u128)]) -> Arc<NodeAdmissions> {
    let mut admissions = NodeAdmissions::new();
    for (n, incarnation) in nodes {
        admissions.admit(
            NodeId::parse(&format!("node{n}")).unwrap(),
            instance(*incarnation),
            Arc::from("control-token-0123456789"),
        );
    }
    Arc::new(admissions)
}

fn whole(revision: u64, nodes: Vec<NodeRecord>) -> NodeRegistrySnapshot {
    NodeRegistrySnapshot {
        epoch: "e".to_owned(),
        revision,
        nodes,
    }
}

fn page(after: u64, current: u64, events: Vec<(u64, NodeRecord)>) -> NodeWatchBatch {
    NodeWatchBatch {
        epoch: "e".to_owned(),
        reset: false,
        more: false,
        requested_after: after,
        current_revision: current,
        events: events
            .into_iter()
            .map(|(revision, node)| NodeWatchEvent { revision, node })
            .collect(),
    }
}

fn tag(n: u32) -> NodeTag {
    NodeTag::parse(&format!("node{n:04}")).unwrap()
}

/// A table that admits nodes 1 to 3 at incarnation 1 and holds nodes 1 and 2 at revision 5.
fn table() -> NodeTable {
    let table = NodeTable::new();
    table.set_admissions(admits(&[(1, 1), (2, 1), (3, 1)]));
    table.install(whole(5, vec![row(1, 1), row(2, 1)]), read_at(100));
    table
}

#[test]
fn the_view_holds_what_is_registered_and_admitted_and_names_what_is_only_registered() {
    let table = NodeTable::new();
    table.set_admissions(admits(&[(1, 1), (2, 1)]));
    assert!(
        !table.view().is_loaded(),
        "admissions alone are no registry"
    );
    let mut withdrawn = row(3, 1);
    withdrawn.admitted = false;
    table.install(
        whole(7, vec![row(1, 1), row(2, 9), withdrawn]),
        read_at(100),
    );
    let view = table.view();
    assert!(view.is_loaded());
    assert_eq!((view.revision(), view.len()), (7, 1));
    assert_eq!(view.by_tag(&tag(1)).unwrap().control_origin, "http://node1");
    assert!(view.incarnation("node1", &instance(1)).is_some());
    assert!(view.incarnation("node1", &instance(5)).is_none());
    // Another incarnation than the admitted one is known, and never called.
    assert!(view.by_tag(&tag(2)).is_none());
    let unadmitted: Vec<&str> = view.unadmitted().map(NodeId::as_str).collect();
    assert_eq!(unadmitted, ["node2"]);
}

#[test]
fn a_tag_names_one_node() {
    let table = NodeTable::new();
    table.set_admissions(admits(&[(1, 1), (2, 1), (3, 1)]));
    let mut second = row(2, 1);
    second.node_tag = "node0001".to_owned();
    // A tag in another spelling is no tag, though a reader might take it for node 1's.
    let mut spelled = row(3, 1);
    spelled.node_tag = "NODE0001".to_owned();
    table.install(whole(1, vec![row(1, 1), second, spelled]), read_at(1));
    assert_eq!(table.view().len(), 1);
    assert_eq!(
        table.view().by_tag(&tag(1)).unwrap().node_id.as_str(),
        "node1"
    );
}

#[test]
fn a_page_changes_only_the_nodes_it_names() {
    let table = table();
    let before = table.view();
    let mut moved = row(2, 1);
    moved.data_plane_address = "https://elsewhere.test:443".to_owned();
    let mut gone = row(1, 1);
    gone.admitted = false;
    let applied = table.apply(
        page(5, 9, vec![(6, moved), (7, row(3, 1)), (9, gone)]),
        read_at(200),
    );
    assert_eq!(applied, Applied::Done);
    let view = table.view();
    assert_eq!(view.revision(), 9);
    assert!(view.by_tag(&tag(1)).is_none(), "a retired node left");
    assert_eq!(
        view.by_tag(&tag(2)).unwrap().data_plane_address,
        "https://elsewhere.test:443"
    );
    assert!(view.by_tag(&tag(3)).is_some());

    // A row written again with the same addresses keeps its entry, and the view stands.
    let mut again = row(3, 1);
    again.updated_at = 77;
    let applied = table.apply(page(9, 10, vec![(10, again)]), read_at(300));
    assert_eq!(applied, Applied::Done);
    assert!(Arc::ptr_eq(&table.view(), &view));
    assert_eq!(table.cursor().revision, 10);
    assert!(before.by_tag(&tag(1)).is_some(), "a view never changes");
    // The whole registry gives an unchanged node the entry it had.
    table.install(whole(11, vec![row(3, 1), row(2, 1)]), read_at(400));
    let kept = |view: &NodeView| Arc::clone(view.by_tag(&tag(3)).unwrap());
    assert!(Arc::ptr_eq(&kept(&view), &kept(&table.view())));
}

#[test]
fn a_new_incarnation_replaces_the_old_in_either_order_of_their_rows() {
    let mut replaced = row(1, 1);
    replaced.admitted = false;
    for order in [[0, 1], [1, 0]] {
        let table = table();
        let rows = [replaced.clone(), row(1, 2)];
        let events = order.iter().map(|i| (6, rows[*i].clone())).collect();
        assert_eq!(table.apply(page(5, 6, events), read_at(200)), Applied::Done);
        // The configuration admits the first incarnation still.
        assert!(table.view().by_tag(&tag(1)).is_none());
        assert_eq!(
            table.tagged(&tag(1)),
            Some(TagNode::NotCallable(NodeId::parse("node1").unwrap()))
        );
        // What the first one ran is gone. What the node kept is behind another incarnation now.
        let first = replaced.instance.clone();
        assert!(matches!(
            table.of_owner(&first),
            Some(Incarnation::Withdrawn)
        ));
        assert!(matches!(
            table.newest("node1"),
            Some(Incarnation::NotCallable)
        ));
        assert!(table.newest("node9").is_none());
        table.set_admissions(admits(&[(1, 2)]));
        let newest = table.newest("node1");
        assert!(
            matches!(newest, Some(Incarnation::Callable(node)) if node.instance == instance(2))
        );
        assert_eq!(
            table.view().by_tag(&tag(1)).unwrap().instance,
            instance(2),
            "the reload admits it with no read of the store"
        );
    }
}

#[test]
fn a_page_that_does_not_follow_is_refused_whole() {
    let table = table();
    let refused = |batch| matches!(table.apply(batch, read_at(200)), Applied::Refused(_));
    assert!(refused(page(4, 6, vec![(6, row(3, 1))])), "another start");
    assert!(refused(page(5, 4, Vec::new())), "the store went back");
    assert!(refused(page(5, 8, vec![(8, row(3, 1)), (7, row(3, 1))])));
    assert!(refused(page(5, 7, vec![(8, row(3, 1))])));
    assert!(table.view().by_tag(&tag(3)).is_none());
    assert_eq!(table.cursor().revision, 5);
    assert!(
        matches!(
            NodeTable::new().apply(page(0, 0, Vec::new()), read_at(1)),
            Applied::Refused(_)
        ),
        "a table with no registry has nothing to follow from"
    );
}

#[test]
fn a_full_page_is_not_the_whole_registry_yet() {
    let table = table();
    let events: Vec<_> = (0..WATCH_PAGE).map(|n| (6 + n as u64, row(2, 1))).collect();
    let last = 5 + WATCH_PAGE as u64;
    let mut full = page(5, last, events);
    full.more = true;
    assert_eq!(table.apply(full, read_at(200)), Applied::More);
    assert_eq!(
        table.read(),
        Some(read_at(100)),
        "the older read still stands"
    );
    assert_eq!(
        table.apply(page(last, last, Vec::new()), read_at(300)),
        Applied::Done
    );
    assert_eq!(table.read(), Some(read_at(300)));
}

#[test]
fn a_read_sent_before_the_newest_one_is_dropped_and_a_restored_database_is_not() {
    let table = table();
    table.install(whole(9, vec![row(3, 1)]), read_at(50));
    assert_eq!(table.view().revision(), 5, "its answer came late");
    table.install(whole(2, vec![row(3, 1)]), read_at(200));
    let view = table.view();
    assert_eq!((view.revision(), view.len()), (2, 1), "a lower revision");
}

/// A registry over a scripted store, booted from a file at `T0`.
fn follower() -> (Arc<Scripted>, NodeRegistry, ManualClock) {
    let scripted = Arc::new(Scripted::default());
    let clock = ManualClock::new(T0);
    let table = Arc::new(NodeTable::new());
    table.set_admissions(admits(&[(1, 1), (2, 1), (8, 1)]));
    table.install(
        whole(5, vec![row(1, 1)]),
        ReadStart {
            monotonic_ns: None,
            unix_ms: T0,
        },
    );
    let store = Arc::new(StoreClient::new(
        scripted.clone(),
        STORE,
        Arc::from("store-token-0123456789"),
    ));
    let registry = NodeRegistry::new(
        table,
        store,
        Arc::new(clock.clone()),
        Duration::from_millis(500),
    );
    (scripted, registry, clock)
}

fn watch(after: u64) -> String {
    format!("/internal/v1/nodes/watch?epoch=e&after={after}&limit=256")
}

fn answer(scripted: &Scripted, path: &str, body: impl serde::Serialize) {
    let body = serde_json::to_value(body).unwrap();
    scripted.answer(STORE, "GET", path, 200, body);
}

#[tokio::test]
async fn a_quiet_cell_costs_one_empty_answer_a_read() {
    let (scripted, registry, clock) = follower();
    answer(&scripted, SNAPSHOT, whole(5, vec![row(1, 1)]));
    answer(&scripted, &watch(5), page(5, 5, Vec::new()));
    // What an earlier process kept is read again once, whole.
    for _ in 0..60 {
        clock.advance_ms(1_000);
        registry.refresh().await.unwrap();
    }
    assert_eq!(scripted.count(STORE, "GET", SNAPSHOT), 1);
    assert_eq!(scripted.count(STORE, "GET", &watch(5)), 59);
    assert_eq!(registry.age(), Some(Duration::ZERO));
    // From time to time the feed is checked against the whole.
    clock.advance_ms(720_001);
    registry.refresh().await.unwrap();
    assert_eq!(scripted.count(STORE, "GET", SNAPSHOT), 2);
}

#[tokio::test]
async fn a_change_arrives_by_the_feed_and_a_refused_page_reads_the_whole() {
    let (scripted, registry, clock) = follower();
    answer(&scripted, SNAPSHOT, whole(5, vec![row(1, 1)]));
    registry.refresh().await.unwrap();
    clock.advance_ms(1_000);
    answer(&scripted, &watch(5), page(5, 6, vec![(6, row(2, 1))]));
    registry.refresh().await.unwrap();
    assert!(registry.table().view().by_tag(&tag(2)).is_some());
    // The database is restored to a revision before the one held.
    clock.advance_ms(1_000);
    answer(&scripted, &watch(6), page(6, 3, Vec::new()));
    answer(&scripted, SNAPSHOT, whole(3, vec![row(1, 1)]));
    registry.refresh().await.unwrap();
    assert!(registry.table().view().by_tag(&tag(2)).is_none());
    assert_eq!(registry.table().cursor().revision, 3);
}

/// An ID of a create attempt minted at `ms`, by a node of tag `n`.
fn minted_at(ms: u64, n: u32) -> SandboxId {
    let mut bytes = *OperationId::new_create().uuid().as_bytes();
    bytes[..6].copy_from_slice(&ms.to_be_bytes()[2..]);
    SandboxId::from_uuid(
        agentrun_identity::TenantId::parse("tenant01").unwrap(),
        Uuid::from_bytes(bytes),
        tag(n),
    )
}

#[tokio::test]
async fn an_old_id_of_an_unknown_tag_reads_no_registry() {
    let (scripted, registry, _) = follower();
    for back in 0..1_000 {
        let id = minted_at(T0 - 501 - back, 9);
        assert_eq!(registry.tag_node(&id).await, TagNode::Unknown);
    }
    assert_eq!(scripted.count(STORE, "GET", SNAPSHOT), 0);
}

#[tokio::test]
async fn an_id_younger_than_the_table_reads_the_registry_at_most_once_a_second() {
    let (scripted, registry, clock) = follower();
    answer(&scripted, SNAPSHOT, whole(5, vec![row(1, 1)]));
    clock.advance_ms(2_000);
    let made_up = minted_at(T0 + 86_400_000, 9);
    for _ in 0..200 {
        assert_eq!(registry.tag_node(&made_up).await, TagNode::Behind);
    }
    assert_eq!(scripted.count(STORE, "GET", SNAPSHOT), 1);
    // The table is new enough for an ID of a moment ago once it was read again.
    let moment = minted_at(T0 + 1_400, 9);
    assert_eq!(registry.tag_node(&moment).await, TagNode::Unknown);
    // A node that joined since is found by the first question about it.
    clock.advance_ms(1_000);
    answer(&scripted, &watch(5), page(5, 6, vec![(6, row(8, 1))]));
    let joined = registry.tag_node(&minted_at(T0 + 2_900, 8)).await;
    assert!(matches!(joined, TagNode::Node(node) if node.node_id.as_str() == "node8"));
}

#[tokio::test]
async fn an_id_without_a_time_trusts_only_a_table_read_lately() {
    let (scripted, registry, clock) = follower();
    let id = SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0009").unwrap();
    assert_eq!(id.time_hint_ms(), None);
    assert_eq!(registry.tag_node(&id).await, TagNode::Unknown);
    // The store is away: the table ages, and proves nothing.
    clock.advance_ms(10_001);
    assert_eq!(registry.tag_node(&id).await, TagNode::Behind);
    answer(&scripted, SNAPSHOT, whole(5, vec![row(1, 1)]));
    clock.advance_ms(1_000);
    assert_eq!(registry.tag_node(&id).await, TagNode::Unknown);
}

#[tokio::test]
async fn a_registration_is_in_the_table_before_the_feed_answers_it() {
    let (_, registry, _) = follower();
    registry.table().learn(row(2, 1));
    assert!(registry.table().view().by_tag(&tag(2)).is_some());
    assert_eq!(
        registry.table().cursor().revision,
        5,
        "the feed goes on where it was"
    );
    let changes = registry.table().changes();
    registry.table().learn(row(2, 9));
    registry.table().learn(row(2, 8));
    assert_eq!(registry.table().changes(), changes + 1);
    let (held, _) = registry.table().registry().unwrap();
    let node = held.nodes.iter().find(|n| n.instance.node_id == "node2");
    assert_eq!(
        node.unwrap().instance.instance_uid,
        instance(9),
        "the answer to an earlier registration came late"
    );
}

#[tokio::test]
async fn a_node_whose_registration_is_lost_is_told_and_no_other_is() {
    let (scripted, registry, clock) = follower();
    let node = |n: u32| NodeId::parse(&format!("node{n}")).unwrap();
    let mut withdrawn = row(2, 5);
    withdrawn.admitted = false;
    answer(
        &scripted,
        SNAPSHOT,
        whole(5, vec![row(1, 3), row(2, 6), withdrawn]),
    );
    clock.advance_ms(2_000);
    registry.refresh().await.unwrap();
    let reads = || scripted.count(STORE, "GET", SNAPSHOT);
    let before = reads();
    for (n, incarnation, is) in [
        (1, 3, Registered::Yes),
        (1, 2, Registered::Withdrawn),
        (2, 6, Registered::Yes),
        (2, 5, Registered::Withdrawn),
    ] {
        assert_eq!(
            registry.registered(&node(n), instance(incarnation)).await,
            is
        );
    }
    assert_eq!(reads(), before, "what the table holds asks nobody");
    // Another replica answered the registration a moment ago: one read finds it.
    answer(&scripted, &watch(5), page(5, 6, vec![(6, row(3, 1))]));
    assert_eq!(
        registry.registered(&node(3), instance(1)).await,
        Registered::Yes
    );
    // The store holds nothing of the next one, nor of a boot after the one it holds.
    clock.advance_ms(1_000);
    answer(&scripted, &watch(6), page(6, 6, Vec::new()));
    assert_eq!(
        registry.registered(&node(4), instance(1)).await,
        Registered::No
    );
    assert_eq!(
        registry.registered(&node(1), instance(4)).await,
        Registered::Behind,
        "the store is asked once a second, for all nodes"
    );
    clock.advance_ms(1_000);
    assert_eq!(
        registry.registered(&node(1), instance(4)).await,
        Registered::No
    );
}
