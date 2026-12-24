use agentrun_identity::Uuid;
use proptest::prelude::*;

use super::*;
use crate::testkit::key;

fn operation(n: u8) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes([n; 16]))
}

fn node(n: u8) -> NodeKey {
    key(&format!("node-{n}"), 1)
}

#[test]
fn a_report_ends_the_charges_up_to_its_revision_and_no_later_one() {
    let mut track = Track::default();
    for (n, revision) in [(1, 5), (2, 7), (3, 6)] {
        track.commit(operation(n), &node(1), revision);
    }
    track.commit(operation(4), &node(2), 1);
    assert!(track.take_reached(&node(1), 4).is_empty());
    assert_eq!(
        track.take_reached(&node(1), 6),
        [operation(1), operation(3)]
    );
    assert!(track.take_reached(&node(1), 6).is_empty());
    // A second commit of an operation replaces the first.
    track.commit(operation(2), &node(1), 9);
    assert!(track.take_reached(&node(1), 8).is_empty());
    assert_eq!(track.take_commits(&node(1)), [operation(2)]);
    assert_eq!(track.take_commits(&node(2)), [operation(4)]);
    assert_eq!(track, Track::default());
}

#[test]
fn what_is_due_is_read_from_the_front() {
    let mut track = Track::default();
    let was = Filed::default();
    for (n, at) in [(1, 30), (2, 10), (3, 20)] {
        let is = Filed {
            open: true,
            question: Some(UnixMs(at)),
            ..was
        };
        track.refile(operation(n), &node(n), &was, &is);
    }
    assert_eq!(track.question_due(UnixMs(9)), None);
    assert_eq!(
        track.question_due(UnixMs(10)),
        Some((operation(2), node(2)))
    );
    assert_eq!(track.cancel_due(UnixMs(100)), None);
    track.expire_at(operation(8), UnixMs(40));
    track.expire_at(operation(9), UnixMs(30));
    track.answered(operation(9), UnixMs(30));
    assert_eq!(track.take_expired(UnixMs(39)), None);
    assert_eq!(track.take_expired(UnixMs(40)), Some(operation(8)));
    track.forget_at(operation(7), UnixMs(50));
    assert_eq!(track.take_forgettable(UnixMs(49)), None);
    assert_eq!(track.take_forgettable(UnixMs(50)), Some(operation(7)));
    assert_eq!(track.take_forgettable(UnixMs(50)), None);
}

fn filed() -> impl Strategy<Value = Filed> {
    let due = || proptest::option::of((0u64..5).prop_map(UnixMs));
    (any::<bool>(), any::<bool>(), due(), due(), due()).prop_map(
        |(open, lapsed, question, cancel, end)| Filed {
            open,
            lapsed,
            question,
            cancel,
            end,
        },
    )
}

proptest! {
    #[test]
    fn the_files_are_a_function_of_the_attempts(
        moves in proptest::collection::vec((0u8..6, 0u8..3, filed()), 0..60),
    ) {
        let mut track = Track::default();
        let mut stands: BTreeMap<(u8, u8), Filed> = BTreeMap::new();
        for (op, at, is) in moves {
            let was = stands.insert((op, at), is).unwrap_or_default();
            track.refile(operation(op), &node(at), &was, &is);
            let mut rebuilt = Track::default();
            for ((op, at), is) in &stands {
                rebuilt.refile(operation(*op), &node(*at), &Filed::default(), is);
            }
            prop_assert_eq!(&track, &rebuilt);
        }
        for ((op, at), was) in stands {
            track.refile(operation(op), &node(at), &was, &Filed::default());
        }
        prop_assert_eq!(track, Track::default());
    }
}
