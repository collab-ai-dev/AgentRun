use std::collections::BTreeMap;

use agentrun_identity::{NodeTag, TenantId};
use proptest::prelude::*;

use super::*;
use crate::directory::{decide_publish, decide_remove};

fn version(tenancy: u64, node: &str, seq: u64) -> Version {
    Version {
        tenancy,
        owner: Owner {
            node_id: node.to_owned(),
            instance: "i".to_owned(),
        },
        seq,
    }
}

/// The ID whose number is `n`.
fn sandbox(n: u32) -> SandboxId {
    let tenant = TenantId::parse("tenant01").unwrap();
    SandboxId::new(tenant, u128::from(n), NodeTag::parse("tagaaaaa").unwrap())
}

fn publish(id: &SandboxId, v: Version) -> Change {
    Change::Publish(Entry {
        sandbox_id: id.to_string(),
        data_plane_address: "https://n:1".to_owned(),
        state: HintState::Running,
        warm: None,
        version: v,
    })
}

fn table_of(id: &SandboxId) -> usize {
    Key::of(id).path().0
}

fn remove(id: &SandboxId, version: Version) -> Change {
    Change::Remove {
        sandbox_id: id.to_string(),
        version,
    }
}

#[test]
fn changes_follow_the_ordering_rule() {
    let view = LocalView::new();
    let id = sandbox(1);
    assert_eq!(
        view.apply(&[publish(&id, version(1, "a", 5))]),
        [Answer::Written]
    );
    assert_eq!(
        view.apply(&[publish(&id, version(1, "a", 4))]),
        [Answer::Unchanged]
    );
    assert_eq!(
        view.apply(&[publish(&id, version(1, "b", 9))]),
        [Answer::Conflict]
    );
    assert_eq!(view.get(&id).unwrap().version, version(1, "a", 5));
    let remove = remove(&id, version(1, "a", 5));
    assert_eq!(view.apply(std::slice::from_ref(&remove)), [Answer::Written]);
    assert!(view.get(&id).is_none());
    assert_eq!(view.apply(&[remove]), [Answer::Unchanged]);
    assert!(view.snapshot().is_empty());
}

#[test]
fn a_snapshot_is_unchanged_by_later_publishes() {
    let view = LocalView::new();
    view.apply(&[publish(&sandbox(1), version(0, "a", 1))]);
    let before = view.snapshot();
    view.apply(&[
        publish(&sandbox(1), version(0, "a", 2)),
        publish(&sandbox(2), version(0, "a", 1)),
    ]);
    let after = view.snapshot();
    assert_eq!(before.len(), 1);
    assert_eq!(before.find(&sandbox(1)).unwrap().seq(), 1);
    assert_eq!(after.len(), 2);
    assert_eq!(after.find(&sandbox(1)).unwrap().seq(), 2);
}

#[test]
fn a_change_copies_only_the_table_on_its_path() {
    let view = LocalView::new();
    let ids: Vec<SandboxId> = (0..2000).map(sandbox).collect();
    let changes: Vec<Change> = ids
        .iter()
        .map(|id| publish(id, version(0, "a", 1)))
        .collect();
    view.apply(&changes);
    let before = view.snapshot();
    assert_eq!(before.len(), 2000);
    view.apply(&[publish(&ids[0], version(0, "a", 2))]);
    let after = view.snapshot();
    assert!(
        !after.shares_table_with(&before, &ids[0]),
        "the changed path is copied"
    );
    let untouched = ids
        .iter()
        .find(|id| !before.shares_table_with(&after, id))
        .map(|id| (table_of(id) == table_of(&ids[0]), *id));
    if let Some((same_table, id)) = untouched {
        assert!(same_table, "{id} is off the changed path and was copied");
    }
    let shared = ids
        .iter()
        .filter(|id| after.shares_table_with(&before, id))
        .count();
    assert!(shared > 1700, "only one table was copied: {shared}");
    assert_eq!(after.rows().count(), 2000);
}

#[test]
fn readers_see_whole_publishes_while_a_writer_runs() {
    let view = std::sync::Arc::new(LocalView::new());
    let writer = {
        let view = view.clone();
        std::thread::spawn(move || {
            for round in 1..=200u64 {
                let batch: Vec<Change> = (0..10)
                    .map(|i| publish(&sandbox(i), version(0, "a", round)))
                    .collect();
                view.apply(&batch);
            }
        })
    };
    for _ in 0..200 {
        let snapshot = view.snapshot();
        let seqs: std::collections::BTreeSet<u64> =
            snapshot.rows().map(|held| held.seq()).collect();
        assert!(
            seqs.len() <= 1,
            "a snapshot holds one batch at most: {seqs:?}"
        );
    }
    writer.join().unwrap();
    assert_eq!(view.snapshot().len(), 10);
}

#[test]
fn a_row_takes_56_bytes() {
    assert_eq!(size_of::<Row>(), 56);
}

#[test]
fn two_tenants_and_two_tags_of_one_number_are_three_sandboxes() {
    let view = LocalView::new();
    let (a, b) = ("tenant01", "tenant02");
    let id = |tenant: &str, tag: &str| {
        let tag = NodeTag::parse(tag).unwrap();
        SandboxId::new(TenantId::parse(tenant).unwrap(), 7, tag)
    };
    view.apply(&[publish(&id(a, "tagaaaaa"), version(0, "a", 1))]);
    assert!(view.get(&id(b, "tagaaaaa")).is_none());
    assert!(view.get(&id(a, "tagbbbbb")).is_none());
    view.apply(&[
        publish(&id(b, "tagaaaaa"), version(0, "b", 2)),
        publish(&id(a, "tagbbbbb"), version(0, "c", 3)),
    ]);
    assert_eq!(view.snapshot().len(), 3);
    for (tenant, tag, node) in [
        (a, "tagaaaaa", "a"),
        (b, "tagaaaaa", "b"),
        (a, "tagbbbbb", "c"),
    ] {
        let entry = view.get(&id(tenant, tag)).unwrap();
        assert_eq!(entry.version.owner.node_id, node);
        assert_eq!(entry.sandbox_id, id(tenant, tag).to_string());
    }
}

#[test]
fn a_change_that_loses_copies_nothing() {
    let view = LocalView::new();
    view.apply(&[publish(&sandbox(1), version(3, "a", 5))]);
    let before = view.snapshot();
    let answers = view.apply(&[
        remove(&sandbox(2), version(9, "a", 9)),
        remove(&sandbox(1), version(2, "a", 9)),
        publish(&sandbox(1), version(3, "a", 5)),
        publish(&sandbox(1), version(3, "never-seen", 6)),
    ]);
    assert_eq!(answers[..3], [Answer::Unchanged; 3]);
    assert_eq!(answers[3], Answer::Conflict);
    assert!(Arc::ptr_eq(&before, &view.snapshot()));
    assert_eq!(view.owners(), 1, "a refused owner takes no place");
}

#[test]
fn a_known_owner_copies_no_table_of_owners() {
    let view = LocalView::new();
    view.apply(&[publish(&sandbox(1), version(0, "a", 1))]);
    let before = view.snapshot();
    view.apply(&[publish(&sandbox(2), version(0, "a", 1))]);
    assert!(Arc::ptr_eq(&before.owners, &view.snapshot().owners));
    view.apply(&[publish(&sandbox(3), version(0, "b", 1))]);
    assert!(!Arc::ptr_eq(&before.owners, &view.snapshot().owners));
}

#[test]
fn an_owner_that_leaves_takes_its_rows_and_its_place_is_used_again() {
    let view = LocalView::new();
    let nodes = ["a", "b", "c"];
    let changes: Vec<Change> = (0..3000)
        .map(|n| publish(&sandbox(n), version(0, nodes[n as usize % 3], 1)))
        .collect();
    view.apply(&changes);
    assert_eq!(view.owners(), 3);
    let before = view.snapshot();
    assert_eq!(view.remove_owner(&version(0, "b", 0).owner), 1000);
    assert_eq!(view.remove_owner(&version(0, "b", 0).owner), 0);
    let after = view.snapshot();
    assert_eq!((after.len(), view.owners()), (2000, 2));
    assert!(after.rows().all(|held| held.owner().node_id != "b"));

    view.apply(&[publish(&sandbox(1), version(0, "d", 1))]);
    let last = view.snapshot();
    assert_eq!(last.owners.len(), 3, "the place is used again");
    assert_eq!(last.find(&sandbox(1)).unwrap().owner().node_id, "d");
    assert_eq!(
        before.find(&sandbox(1)).unwrap().owner().node_id,
        "b",
        "a reader that kept the old snapshot reads the old owner"
    );
}

#[test]
fn an_owner_s_last_row_gives_its_place_back() {
    let view = LocalView::new();
    view.apply(&[
        publish(&sandbox(1), version(0, "a", 1)),
        publish(&sandbox(2), version(0, "a", 1)),
    ]);
    view.apply(&[remove(&sandbox(1), version(0, "a", 1))]);
    assert_eq!(view.owners(), 1);
    // A higher tenancy moves the last row to another node.
    view.apply(&[publish(&sandbox(2), version(1, "b", 1))]);
    assert_eq!(view.owners(), 1);
    assert_eq!(view.get(&sandbox(2)).unwrap().version.owner.node_id, "b");
    // One batch that empties an owner and names it again.
    view.apply(&[
        remove(&sandbox(2), version(1, "b", 1)),
        publish(&sandbox(3), version(0, "b", 1)),
    ]);
    assert_eq!((view.owners(), view.snapshot().len()), (1, 1));
    assert_eq!(view.get(&sandbox(3)).unwrap().version.owner.node_id, "b");
}

#[test]
fn an_owner_s_newest_address_is_the_address_of_its_rows() {
    let view = LocalView::new();
    view.apply(&[publish(&sandbox(1), version(0, "a", 1))]);
    let mut moved = publish(&sandbox(2), version(0, "a", 1));
    let Change::Publish(entry) = &mut moved else {
        unreachable!()
    };
    entry.data_plane_address = "https://n:2".to_owned();
    view.apply(&[moved]);
    let address = |n| view.get(&sandbox(n)).unwrap().data_plane_address;
    assert_eq!((address(1), address(2)), (address(2), address(1)));
    assert_eq!(address(1), "https://n:2");
}

#[test]
fn a_walk_in_256_steps_sees_every_row_once() {
    let view = LocalView::new();
    let changes: Vec<Change> = (0..3000)
        .map(|n| publish(&sandbox(n * 97), version(0, "a", 1)))
        .collect();
    view.apply(&changes);
    let snapshot = view.snapshot();
    let mut seen: Vec<SandboxId> = (0..=u8::MAX)
        .flat_map(|table| snapshot.rows_of(table).map(|held| held.sandbox()))
        .collect();
    seen.sort();
    let mut all: Vec<SandboxId> = (0..3000).map(|n| sandbox(n * 97)).collect();
    all.sort();
    assert_eq!(seen, all);
}

/// A change copies one leaf: where the numbers of sandboxes fell on few of them, each would copy a
/// large part of the directory.
#[test]
fn the_sandboxes_of_creates_spread_over_the_leaves() {
    let (tenant, tag) = (
        TenantId::parse("tenant01").unwrap(),
        NodeTag::parse("tagaaaaa").unwrap(),
    );
    let owner = version(0, "a", 0).owner;
    let ids: Vec<SandboxId> = (0..2 * FANOUT * FANOUT)
        .map(|_| SandboxId::standalone_create(tenant, tag))
        .collect();
    let writes: Vec<Write<'_>> = ids
        .iter()
        .map(|id| Write {
            sandbox: *id,
            owner: &owner,
            tenancy: 0,
            seq: 1,
            put: Some(Put {
                data_plane_address: "https://n:1",
                state: HintState::Running,
                warm: None,
            }),
        })
        .collect();
    let view = LocalView::new();
    view.write(&writes);
    let snapshot = view.snapshot();
    let leaves = || {
        let tables = snapshot.tables.iter().flatten();
        tables.flat_map(|table| table.leaves.iter().flatten())
    };
    assert_eq!(leaves().map(|leaf| leaf.len()).sum::<usize>(), ids.len());
    // Two a leaf on average: by chance alone, one run in 200,000 has a leaf of more than 16.
    let longest = leaves().map(|leaf| leaf.len()).max().unwrap();
    assert!(longest <= 16, "{longest}");
}

/// A change of one of 40 sandboxes, two of which share a leaf with others.
fn any_change() -> impl Strategy<Value = Change> {
    (0u32..40, 0u64..4, 0usize..3, 0u64..6, any::<bool>()).prop_map(
        |(n, tenancy, node, seq, publishes)| {
            // Numbers a whole tree apart fall on one leaf.
            let id = sandbox(n % 10 + (n / 10) * 65_536);
            let version = version(tenancy, ["a", "b", "c"][node], seq);
            if publishes {
                publish(&id, version)
            } else {
                remove(&id, version)
            }
        },
    )
}

proptest! {
    #[test]
    fn the_view_equals_a_map_under_any_changes_in_any_batches(
        batches in proptest::collection::vec(
            prop_oneof![
                9 => proptest::collection::vec(any_change(), 1..12).prop_map(Ok),
                1 => (0usize..3).prop_map(Err),
            ],
            1..30,
        )
    ) {
        let view = LocalView::new();
        let mut map: BTreeMap<String, Entry> = BTreeMap::new();
        for batch in batches {
            match batch {
                Ok(changes) => {
                    let mut expected = Vec::new();
                    for change in &changes {
                        let stored = map.get(change.sandbox_id()).map(|e| e.version.clone());
                        let answer = match change {
                            Change::Publish(entry) => {
                                decide_publish(&entry.version, stored.as_ref()).answer
                            }
                            Change::Remove { version, .. } => {
                                decide_remove(version, stored.as_ref())
                            }
                        };
                        expected.push(answer);
                        if answer == Answer::Written {
                            match change {
                                Change::Publish(entry) => {
                                    map.insert(entry.sandbox_id.clone(), entry.clone());
                                }
                                Change::Remove { sandbox_id, .. } => {
                                    map.remove(sandbox_id);
                                }
                            }
                        }
                    }
                    prop_assert_eq!(view.apply(&changes), expected);
                }
                Err(node) => {
                    let owner = version(0, ["a", "b", "c"][node], 0).owner;
                    let before = map.len();
                    map.retain(|_, entry| entry.version.owner != owner);
                    prop_assert_eq!(view.remove_owner(&owner), before - map.len());
                }
            }
            let snapshot = view.snapshot();
            let held: BTreeMap<String, Entry> = snapshot
                .rows()
                .map(|held| (held.sandbox().to_string(), held.entry()))
                .collect();
            prop_assert_eq!(&held, &map);
            prop_assert_eq!(snapshot.len(), map.len());
            let owners: std::collections::BTreeSet<&Owner> =
                map.values().map(|entry| &entry.version.owner).collect();
            prop_assert_eq!(view.owners(), owners.len());
        }
    }
}

#[test]
#[ignore = "a measurement: run it alone, with --release --ignored --nocapture"]
fn a_million_sandboxes_of_500_nodes() {
    let ids: Vec<SandboxId> = (0..1_000_000_u32)
        .map(|_| {
            let tag = NodeTag::parse("tagaaaaa").unwrap();
            SandboxId::standalone_create(TenantId::parse("tenant01").unwrap(), tag)
        })
        .collect();
    let owners: Vec<Owner> = (0..500)
        .map(|n| version(0, &format!("node{n}"), 0).owner)
        .collect();
    let write = |n: usize, seq: u64| Write {
        sandbox: ids[n],
        owner: &owners[n / 2000],
        tenancy: 0,
        seq,
        put: Some(Put {
            data_plane_address: "https://n:1",
            state: HintState::Running,
            warm: None,
        }),
    };
    let view = LocalView::new();
    let at = std::time::Instant::now();
    for node in 0..500 {
        let roster: Vec<Write<'_>> = (node * 2000..(node + 1) * 2000)
            .map(|n| write(n, 1))
            .collect();
        view.write(&roster);
    }
    println!("500 rosters of 2,000: {:?}", at.elapsed());
    let snapshot = view.snapshot();
    let leaves: usize = snapshot
        .tables
        .iter()
        .flatten()
        .flat_map(|table| table.leaves.iter().flatten())
        .map(|leaf| 16 + size_of_val(&leaf[..]))
        .sum();
    let tables = FANOUT * (FANOUT + 1) * size_of::<Option<Arc<[Row]>>>();
    println!(
        "{} bytes a row by layout",
        (leaves + tables) / snapshot.len()
    );
    let at = std::time::Instant::now();
    for n in 0..1_000 {
        view.write(&[write(n * 997, 2)]);
    }
    println!("one change: {:?}", at.elapsed() / 1_000);
    let batch: Vec<Write<'_>> = (0..256).map(|n| write(n, 3)).collect();
    let at = std::time::Instant::now();
    view.write(&batch);
    println!("a batch of 256: {:?}", at.elapsed());
    let snapshot = view.snapshot();
    let at = std::time::Instant::now();
    let found = ids.iter().filter(|id| snapshot.find(id).is_some()).count();
    println!("one lookup: {:?}", at.elapsed() / 1_000_000);
    assert_eq!(found, 1_000_000);
    let at = std::time::Instant::now();
    assert_eq!(view.remove_owner(&owners[7]), 2000);
    println!("an owner that ends: {:?}", at.elapsed());
}
