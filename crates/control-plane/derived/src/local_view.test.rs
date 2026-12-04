use super::*;
use crate::directory::{Change, HintState, Owner, Version};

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

fn sandbox(n: u32) -> String {
    format!("ar1-tenant01-{n:025}-tagaaaaa")
}

fn publish(id: &str, v: Version) -> Change {
    Change::Publish(Entry {
        sandbox_id: id.to_owned(),
        data_plane_address: "https://n:1".to_owned(),
        state: HintState::Running,
        warm: None,
        version: v,
    })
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
    let remove = Change::Remove {
        sandbox_id: id.clone(),
        version: version(1, "a", 5),
    };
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
    assert_eq!(before.get(&sandbox(1)).unwrap().version.seq, 1);
    assert_eq!(after.len(), 2);
    assert_eq!(after.get(&sandbox(1)).unwrap().version.seq, 2);
}

#[test]
fn a_change_copies_only_the_table_on_its_path() {
    let view = LocalView::new();
    let ids: Vec<String> = (0..2000).map(sandbox).collect();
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
        .map(|id| (path(id).0 == path(&ids[0]).0, id.clone()));
    if let Some((same_table, id)) = untouched {
        assert!(same_table, "{id} is off the changed path and was copied");
    }
    let shared = ids
        .iter()
        .filter(|id| after.shares_table_with(&before, id))
        .count();
    assert!(shared > 1900, "only one table of 256 was copied: {shared}");
    assert_eq!(after.entries().count(), 2000);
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
            snapshot.entries().map(|e| e.version.seq).collect();
        assert!(
            seqs.len() <= 1,
            "a snapshot holds one batch at most: {seqs:?}"
        );
    }
    writer.join().unwrap();
    assert_eq!(view.snapshot().len(), 10);
}
