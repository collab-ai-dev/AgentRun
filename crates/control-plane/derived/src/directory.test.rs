use super::*;

pub(crate) fn version(tenancy: u64, node: &str, seq: u64) -> Version {
    Version {
        tenancy,
        owner: Owner {
            node_id: node.to_owned(),
            instance: format!("{node}-i"),
        },
        seq,
    }
}

#[test]
fn a_higher_tenancy_is_newer_whatever_the_owner_and_sequence() {
    assert_eq!(
        order(&version(2, "a", 1), &version(1, "b", 99)),
        Order::Newer
    );
    assert_eq!(
        order(&version(1, "a", 99), &version(2, "b", 1)),
        Order::Older
    );
}

#[test]
fn at_equal_tenancy_another_owner_conflicts_and_the_sequence_decides_otherwise() {
    assert_eq!(
        order(&version(1, "a", 5), &version(1, "b", 5)),
        Order::Conflict
    );
    assert_eq!(
        order(&version(1, "a", 6), &version(1, "a", 5)),
        Order::Newer
    );
    assert_eq!(order(&version(1, "a", 5), &version(1, "a", 5)), Order::Same);
    assert_eq!(
        order(&version(1, "a", 4), &version(1, "a", 5)),
        Order::Older
    );
}

#[test]
fn a_publish_replaces_only_an_older_copy_and_renews_a_matching_one() {
    let stored = version(1, "a", 5);
    assert_eq!(
        decide_publish(&stored, None),
        Decision {
            answer: Answer::Written,
            refresh: true
        }
    );
    assert_eq!(
        decide_publish(&version(1, "a", 6), Some(&stored)),
        Decision {
            answer: Answer::Written,
            refresh: true
        }
    );
    assert_eq!(
        decide_publish(&stored, Some(&stored)),
        Decision {
            answer: Answer::Unchanged,
            refresh: true
        }
    );
    assert_eq!(
        decide_publish(&version(1, "a", 4), Some(&stored)),
        Decision {
            answer: Answer::Unchanged,
            refresh: false
        }
    );
    assert_eq!(
        decide_publish(&version(1, "b", 9), Some(&stored)),
        Decision {
            answer: Answer::Conflict,
            refresh: false
        }
    );
}

#[test]
fn a_removal_wins_a_tie() {
    let stored = version(3, "a", 5);
    assert_eq!(decide_remove(&stored, Some(&stored)), Answer::Written);
    assert_eq!(
        decide_remove(&version(3, "a", 6), Some(&stored)),
        Answer::Written
    );
    assert_eq!(
        decide_remove(&version(4, "z", 0), Some(&stored)),
        Answer::Written
    );
    assert_eq!(
        decide_remove(&version(3, "a", 4), Some(&stored)),
        Answer::Unchanged
    );
    assert_eq!(
        decide_remove(&version(3, "b", 9), Some(&stored)),
        Answer::Conflict
    );
    assert_eq!(decide_remove(&stored, None), Answer::Unchanged);
}

#[test]
fn answers_are_the_scripts_integers() {
    for a in [Answer::Written, Answer::Unchanged, Answer::Conflict] {
        assert_eq!(Answer::of_code(a.code()).unwrap(), a);
    }
    assert!(Answer::of_code(2).is_err());
}

pub(crate) fn entry(sandbox_id: &str, v: Version) -> Entry {
    Entry {
        sandbox_id: sandbox_id.to_owned(),
        data_plane_address: "https://n:1".to_owned(),
        state: HintState::Running,
        warm: None,
        version: v,
    }
}

pub(crate) const SANDBOX: &str = "ar1-tenant01-0000000000000000000000001-tagaaaaa";

#[test]
fn an_entry_round_trips_through_its_fields_with_padded_numbers() {
    let mut e = entry(SANDBOX, version(7, "node-a", 12_345));
    e.warm = Some(Warm::Taken);
    e.state = HintState::Restoring;
    let fields: Vec<(String, String)> = e
        .fields()
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    assert_eq!(fields[0].1, "00000000000000000007");
    assert_eq!(fields[2].1, "00000000000000012345");
    assert_eq!(Entry::of_fields(SANDBOX, &fields).unwrap(), e);
    assert!(Entry::of_fields(SANDBOX, &fields[1..]).is_err());
    let mut bad = fields.clone();
    bad[4].1 = "ended".to_owned();
    assert!(
        Entry::of_fields(SANDBOX, &bad).is_err(),
        "a terminal entry does not exist"
    );
}

/// Replicas of two builds share the directory while a cell is updated: a field that changes its
/// name or its form hides the entries of each from the other.
#[test]
fn the_stored_form_of_an_entry_is_the_one_of_every_build() {
    let stored = [
        ("tenancy", "00000000000000000004"),
        ("owner", "node-a/0190f0e87c1a70008000000000000001"),
        ("seq", "00000000000000000812"),
        ("data_plane", "https://10.0.0.7:8443"),
        ("state", "running"),
        ("warm", "taken"),
    ];
    let texts = stored.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let read = Entry::of_fields(SANDBOX, &texts).unwrap();
    let expected = Entry {
        sandbox_id: SANDBOX.to_owned(),
        data_plane_address: "https://10.0.0.7:8443".to_owned(),
        state: HintState::Running,
        warm: Some(Warm::Taken),
        version: Version {
            tenancy: 4,
            owner: Owner {
                node_id: "node-a".to_owned(),
                instance: "0190f0e87c1a70008000000000000001".to_owned(),
            },
            seq: 812,
        },
    };
    assert_eq!(read, expected);
    let written = read.fields();
    let written: Vec<_> = written.iter().map(|(k, v)| (*k, v.as_str())).collect();
    assert_eq!(written, stored);
}

/// The scripts compare text: a number of Lua holds no more than 53 bits.
#[test]
fn the_order_of_padded_numbers_is_the_order_of_the_numbers() {
    let numbers = [
        0,
        1,
        9,
        10,
        (1 << 53) - 1,
        1 << 53,
        (1 << 53) + 1,
        u64::MAX - 1,
        u64::MAX,
    ];
    for one in numbers {
        assert_eq!(padded(one).len(), 20);
        for other in numbers {
            assert_eq!(padded(one).cmp(&padded(other)), one.cmp(&other));
        }
    }
}

#[test]
fn an_idle_warm_entry_is_not_routable_and_an_entry_is_validated() {
    let mut e = entry(SANDBOX, version(0, "node-a", 1));
    assert!(e.routable());
    e.warm = Some(Warm::Idle);
    assert!(!e.routable());
    e.validate().unwrap();
    assert!(
        entry("not-a-sandbox", version(0, "a", 1))
            .validate()
            .is_err()
    );
    assert!(entry(SANDBOX, version(0, "a/b", 1)).validate().is_err());
    assert!(Owner::parse("no-separator").is_err());
}

#[test]
fn the_newest_change_supersedes_and_a_removal_wins_a_tie() {
    let publish = |seq| Change::Publish(entry(SANDBOX, version(1, "a", seq)));
    let remove = |seq| Change::Remove {
        sandbox_id: SANDBOX.to_owned(),
        version: version(1, "a", seq),
    };
    assert!(publish(2).supersedes(&publish(1)));
    assert!(!publish(1).supersedes(&publish(2)));
    assert!(remove(2).supersedes(&publish(2)));
    assert!(!publish(2).supersedes(&remove(2)));
    assert!(publish(3).supersedes(&remove(2)));
    assert_eq!(remove(1).sandbox_id(), SANDBOX);
}

#[test]
fn a_node_that_started_again_is_another_owner() {
    let (mut before, mut since) = (version(3, "a", 10), version(3, "a", 11));
    before.owner.instance = "first".to_owned();
    since.owner.instance = "second".to_owned();
    assert_eq!(order(&since, &before), Order::Conflict);
    assert_eq!(order(&before, &since), Order::Conflict);
    let kept = decide_publish(&since, Some(&before));
    assert_eq!((kept.answer, kept.refresh), (Answer::Conflict, false));
    assert_eq!(decide_remove(&since, Some(&before)), Answer::Conflict);
}

/// Neighbours that a number of 53 bits does not tell apart.
#[test]
fn versions_are_compared_over_all_64_bits() {
    for low in [1 << 53, u64::MAX - 1] {
        let high = low + 1;
        let tenancies = (version(high, "a", 0), version(low, "b", 9));
        let sequences = (version(1, "a", high), version(1, "a", low));
        for (newer, older) in [tenancies, sequences] {
            assert_eq!(order(&newer, &older), Order::Newer, "{low}");
            assert_eq!(order(&older, &newer), Order::Older, "{low}");
        }
    }
}
