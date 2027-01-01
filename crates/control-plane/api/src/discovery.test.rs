use std::collections::{BTreeMap, BTreeSet};

use agentrun_fact_wire::node::v1::RangeProviderInventory;
use agentrun_identity::{NodeId, NodeTag, Uuid};
use proptest::prelude::*;

use super::*;
use crate::nodes::StatedPeer;

const NOW: i64 = 1_000_000;

fn node_id(n: u16) -> NodeId {
    NodeId::parse(&format!("node-{n:04}")).unwrap()
}

fn endpoint(n: u16) -> String {
    format!("{n:064x}")
}

fn entry_of(n: u16, incarnation: u8) -> Arc<NodeEntry> {
    let mut instance = [incarnation; 16];
    instance[..2].copy_from_slice(&n.to_be_bytes());
    Arc::new(NodeEntry {
        node_id: node_id(n),
        instance: Uuid::from_bytes(instance),
        tag: NodeTag::parse(&format!("node{n:04}")).unwrap(),
        control_origin: String::new(),
        data_plane_address: String::new(),
        fact_address: None,
        peer: Some(StatedPeer {
            endpoint_id: endpoint(n),
            direct_addresses: vec![format!("10.0.0.{n}:7000")],
        }),
        restore_format: None,
        guest_link: None,
        cpu_templates: Vec::new(),
        kind: None,
        memory_bytes: 0,
        captures_disks: true,
        guests: &agentrun_artifact_format::profile::LINUX,
        builds_toolkits: true,
    })
}

fn entry(n: u16) -> Arc<NodeEntry> {
    entry_of(n, 1)
}

fn digest(n: u16) -> Digest {
    let mut digest = [0xd1; 32];
    digest[..2].copy_from_slice(&n.to_be_bytes());
    digest
}

fn hex(digest: &Digest) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn stated(manifests: &[Digest]) -> RangeProviderInventory {
    RangeProviderInventory {
        endpoint_id: endpoint(1),
        generation: 1,
        sequence: 2,
        manifest_digests: manifests.iter().map(|d| d.to_vec()).collect(),
        available_read_permits: 4,
        available_buffer_bytes: 1 << 20,
        sampled_at_ms: NOW,
        valid_for_secs: 60,
        ..RangeProviderInventory::default()
    }
}

/// What `node` states is taken as the consumer of its facts reads it.
fn state(index: &ProviderIndex, node: &Arc<NodeEntry>, wire: &RangeProviderInventory) -> usize {
    let read = RangeProvider::decode(wire).unwrap();
    index.update(node, Some(&Arc::new(read)), NOW)
}

fn interest(digest: Digest) -> internal::RangeDiscoveryInterest {
    internal::RangeDiscoveryInterest {
        publication_root: false,
        blob_document: false,
        artifact_id: None,
        manifest_digest: hex(&digest),
        tenant_id: None,
        blob: "blob".to_owned(),
        operation_id: None,
    }
}

fn hinted(coverage: &internal::RangeDiscoveryCoverage) -> Vec<String> {
    coverage
        .providers
        .iter()
        .map(|hint| hint.identity.endpoint_id.clone())
        .collect()
}

/// Who is hinted for `digest` to node 0 at `now`.
fn hints_of(index: &ProviderIndex, digest: Digest, now: i64) -> Vec<String> {
    hinted(&index.hints(&[interest(digest)], &node_id(0), now, 0)[0])
}

#[test]
fn an_interest_is_answered_with_the_peers_that_hold_it_less_the_caller() {
    let (wanted, other) = (digest(1), digest(2));
    let index = ProviderIndex::default();
    state(&index, &entry(1), &stated(&[wanted]));
    state(&index, &entry(2), &stated(&[wanted, other]));
    let mut draining = stated(&[wanted]);
    draining.draining = true;
    state(&index, &entry(3), &draining);
    let mut full = stated(&[wanted]);
    full.available_read_permits = 0;
    state(&index, &entry(4), &full);
    let mut silent = entry(5);
    Arc::make_mut(&mut silent).peer = None;
    state(&index, &silent, &stated(&[wanted]));

    let asked = [interest(wanted), interest(digest(9))];
    let answer = index.hints(&asked, &node_id(1), NOW, 0);
    assert_eq!(answer.len(), 2);
    assert_eq!(hinted(&answer[0]), [endpoint(2)]);
    let hint = &answer[0].providers[0];
    assert_eq!(hint.direct_addresses, ["10.0.0.2:7000"]);
    assert_eq!(
        hint.identity.node_instance_key,
        format!("node-0002/{}", entry(2).instance)
    );
    assert_eq!(
        (hint.generation.as_str(), hint.sequence.as_str()),
        ("1", "2")
    );
    // A hint ends with its statement.
    assert_eq!(hint.expires_at_unix_seconds, 1_060);
    assert!(answer[1].providers.is_empty());
    assert!(hints_of(&index, wanted, NOW + 60_000).is_empty());
}

/// Nothing is sent to a node that is to be emptied; it stays a member, as its readers and what it
/// reads itself are still served.
#[test]
fn a_draining_node_is_hinted_to_nobody_until_its_drain_ends() {
    let index = ProviderIndex::default();
    let nodes = [entry(1), entry(2)];
    state(&index, &nodes[1], &stated(&[digest(1)]));
    let mut own = stated(&[digest(1)]);
    own.draining = true;
    state(&index, &nodes[0], &own);
    assert_eq!(hints_of(&index, digest(1), NOW), [endpoint(2)]);
    let its_question = index.hints(&[interest(digest(1))], &node_id(1), NOW, 0);
    assert_eq!(hinted(&its_question[0]), [endpoint(2)]);
    assert_eq!(Members::of(nodes.iter()).page(None, 10).0.len(), 2);
    own.draining = false;
    state(&index, &nodes[0], &own);
    assert_eq!(hints_of(&index, digest(1), NOW).len(), 2);
}

#[test]
fn a_statement_holds_two_minutes_at_most_and_none_from_the_future_is_used() {
    let (index, node) = (ProviderIndex::default(), entry(1));
    let mut long = stated(&[digest(1)]);
    long.valid_for_secs = 120;
    state(&index, &node, &long);
    assert_eq!(hints_of(&index, digest(1), NOW + 119_999).len(), 1);
    assert!(hints_of(&index, digest(1), NOW + 120_000).is_empty());

    long.sampled_at_ms = NOW + MAX_AHEAD_MS;
    state(&index, &node, &long);
    assert_eq!(hints_of(&index, digest(1), NOW).len(), 1);
    long.sampled_at_ms += 1;
    state(&index, &node, &long);
    assert!(hints_of(&index, digest(1), NOW).is_empty());
}

#[test]
fn at_most_eight_are_hinted_and_equal_providers_take_turns() {
    let index = ProviderIndex::default();
    for n in 1..=10 {
        state(&index, &entry(n), &stated(&[digest(1)]));
    }
    let mut first = BTreeSet::new();
    for turn in 0..10 {
        let answer = index.hints(&[interest(digest(1))], &node_id(0), NOW, turn);
        assert_eq!(answer[0].providers.len(), MAX_HINTS);
        first.insert(hinted(&answer[0])[0].clone());
    }
    assert_eq!(first.len(), 10, "each comes first once");
}

#[test]
fn a_root_and_a_document_come_from_their_own_lists_and_a_holder_bound_elsewhere_is_left_out() {
    let (manifest, root, document, elsewhere) = (digest(1), digest(2), digest(3), digest(4));
    let artifact = "art1-tenant01-01a24c54c214721caed0b9ffaba4d93b".to_owned();
    let index = ProviderIndex::default();
    let bound_to = |to: &Digest| [(artifact.clone(), hex(to))].into();
    state(
        &index,
        &entry(2),
        &RangeProviderInventory {
            root_manifests: vec![root.to_vec()],
            document_digests: vec![document.to_vec()],
            artifact_bindings: bound_to(&manifest),
            ..stated(&[manifest])
        },
    );
    state(
        &index,
        &entry(3),
        &RangeProviderInventory {
            artifact_bindings: bound_to(&elsewhere),
            ..stated(&[manifest])
        },
    );
    state(&index, &entry(4), &stated(&[manifest]));
    let mut of_root = interest(root);
    of_root.publication_root = true;
    let mut of_document = interest(document);
    of_document.blob_document = true;
    let mut of_artifact = interest(manifest);
    of_artifact.artifact_id = Some(artifact);
    let asked = [of_root, of_document, of_artifact, interest(manifest)];
    let answer = index.hints(&asked, &node_id(1), NOW, 0);
    assert_eq!(hinted(&answer[0]), [endpoint(2)]);
    assert!(answer[0].publication_root);
    assert_eq!(hinted(&answer[1]), [endpoint(2)]);
    assert!(answer[1].blob_document);
    // One with no binding of the artifact may hold this publication of it.
    assert_eq!(hinted(&answer[2]), [endpoint(2), endpoint(4)]);
    // An interest that names no artifact is hinted every holder.
    assert_eq!(hinted(&answer[3]).len(), 3);
}

#[test]
fn an_update_writes_only_what_changed() {
    let index = ProviderIndex::default();
    let mut held: Vec<Digest> = (0..1_024).map(digest).collect();
    assert_eq!(state(&index, &entry(1), &stated(&held)), 1_024);
    assert_eq!(state(&index, &entry(1), &stated(&held)), 0);
    held[500] = digest(5_000);
    held.reverse();
    assert_eq!(state(&index, &entry(1), &stated(&held)), 2);
    assert!(hints_of(&index, digest(500), NOW).is_empty());
    assert_eq!(hints_of(&index, digest(5_000), NOW).len(), 1);
}

#[test]
fn a_late_end_of_an_old_stream_withdraws_nothing_of_the_new_one() {
    let index = ProviderIndex::default();
    let (old, new) = (entry_of(1, 1), entry_of(1, 2));
    state(&index, &old, &stated(&[digest(1), digest(2)]));
    state(&index, &new, &stated(&[digest(2)]));
    index.withdraw(&old);
    assert!(hints_of(&index, digest(1), NOW).is_empty());
    assert_eq!(hints_of(&index, digest(2), NOW).len(), 1);
    index.withdraw(&new);
    assert!(hints_of(&index, digest(2), NOW).is_empty());
    assert!(index.read().postings.is_empty());
}

#[test]
fn no_node_of_a_large_cell_is_left_out() {
    let index = ProviderIndex::default();
    for n in 1..=3_000 {
        state(&index, &entry(n), &stated(&[digest(n)]));
    }
    assert_eq!(hints_of(&index, digest(3_000), NOW), [endpoint(3_000)]);
}

#[derive(Clone, Debug)]
enum Step {
    State {
        node: u16,
        manifests: BTreeSet<u16>,
        roots: BTreeSet<u16>,
        draining: bool,
    },
    Withdraw(u16),
}

fn step() -> impl Strategy<Value = Step> {
    let digests = || proptest::collection::btree_set(0u16..12, 0..8);
    prop_oneof![
        4 => (1u16..7, digests(), digests(), proptest::bool::weighted(0.1)).prop_map(
            |(node, manifests, roots, draining)| Step::State { node, manifests, roots, draining }
        ),
        1 => (1u16..7).prop_map(Step::Withdraw),
    ]
}

proptest! {
    /// The index answers what a scan of every node's last statement does.
    #[test]
    fn the_index_equals_a_scan(steps in proptest::collection::vec(step(), 1..60)) {
        let index = ProviderIndex::default();
        let entries: Vec<_> = (0..7).map(entry).collect();
        let mut held: BTreeMap<u16, (BTreeSet<u16>, BTreeSet<u16>, bool)> = BTreeMap::new();
        for step in steps {
            match step {
                Step::State { node, manifests, roots, draining } => {
                    let of = |numbers: &BTreeSet<u16>| -> Vec<Digest> {
                        numbers.iter().copied().map(digest).collect()
                    };
                    let mut inventory = stated(&of(&manifests));
                    inventory.root_manifests = of(&roots).iter().map(|d| d.to_vec()).collect();
                    inventory.draining = draining;
                    state(&index, &entries[usize::from(node)], &inventory);
                    held.insert(node, (manifests, roots, draining));
                }
                Step::Withdraw(node) => {
                    index.withdraw(&entries[usize::from(node)]);
                    held.remove(&node);
                }
            }
            for wanted in 0..12 {
                for publication_root in [false, true] {
                    let mut asked = interest(digest(wanted));
                    asked.publication_root = publication_root;
                    let answer = index.hints(&[asked], &node_id(3), NOW, usize::from(wanted));
                    let answered: BTreeSet<String> = hinted(&answer[0]).into_iter().collect();
                    let scanned: BTreeSet<String> = held
                        .iter()
                        .filter(|(node, (manifests, roots, draining))| {
                            let list = if publication_root { roots } else { manifests };
                            **node != 3 && !draining && list.contains(&wanted)
                        })
                        .map(|(node, _)| endpoint(*node))
                        .collect();
                    prop_assert_eq!(answered, scanned);
                }
            }
        }
    }
}

#[test]
fn members_are_paged_in_order_and_named_by_what_they_are() {
    let nodes: Vec<_> = (1..=5).map(entry).collect();
    let members = Members::of(nodes.iter());
    let (page, next) = members.page(None, 2);
    assert_eq!(page.len(), 2);
    assert_eq!(page[0].endpoint_id, endpoint(1));
    let (page, next) = members.page(next, 2);
    assert_eq!(page[0].endpoint_id, endpoint(3));
    let (page, next) = members.page(next, 2);
    assert_eq!((page.len(), next), (1, None));

    // Another replica holds its nodes in another order.
    let turned = Members::of(nodes.iter().rev());
    assert_eq!(turned, members);
    // A node that boots again is another member; one without an endpoint is none.
    let mut booted = nodes.clone();
    booted[0] = entry_of(1, 2);
    assert_ne!(
        Members::of(booted.iter()).generation(),
        members.generation()
    );
    let mut silent = nodes.clone();
    Arc::make_mut(&mut silent[4]).peer = None;
    let fewer = Members::of(silent.iter());
    assert_eq!(fewer.page(None, 10).0.len(), 4);
    assert_ne!(fewer.generation(), members.generation());
    assert_eq!(Members::default().page(None, 10), (&[][..], None));
}
