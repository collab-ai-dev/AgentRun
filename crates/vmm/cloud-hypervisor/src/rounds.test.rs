use super::*;

fn range(gpa: u64, length: u64, host: u64) -> SavedRange {
    SavedRange { gpa, length, host }
}

#[test]
fn a_set_round_trips_and_refuses_disorder() {
    let runs = vec![
        SetRun {
            offset: 0,
            length: 4096,
        },
        SetRun {
            offset: 8192,
            length: 8192,
        },
    ];
    assert_eq!(decode_set(&encode_set(&runs)).unwrap(), runs);
    assert_eq!(pages(&runs), 3);
    assert!(decode_set(&[0u8; 15]).is_err());
    let backwards = [runs[1], runs[0]];
    assert!(decode_set(&encode_set(&backwards)).is_err());
    let empty = [SetRun {
        offset: 0,
        length: 0,
    }];
    assert!(decode_set(&encode_set(&empty)).is_err());
}

#[test]
fn a_copy_splits_where_a_run_crosses_ranges() {
    let ranges = [
        range(0, 8192, 0x1000_0000),
        range(1 << 32, 8192, 0x2000_0000),
    ];
    let runs = [SetRun {
        offset: 4096,
        length: 8192,
    }];
    assert_eq!(
        plan_copy(&ranges, &runs).unwrap(),
        vec![
            CopyPiece {
                offset: 4096,
                host: 0x1000_1000,
                length: 4096
            },
            CopyPiece {
                offset: 8192,
                host: 0x2000_0000,
                length: 4096
            },
        ]
    );
    let outside = [SetRun {
        offset: 16384,
        length: 4096,
    }];
    assert!(plan_copy(&ranges, &outside).is_err());
}

#[test]
fn the_rounds_hold_their_sets_until_given_back() {
    let mut rounds = MemoryRounds::default();
    assert!(rounds.first());
    assert_eq!(rounds.took("/r/round-1.set".into()), 1);
    assert_eq!(rounds.took("/r/round-2.set".into()), 2);
    rounds.given_back_first(1);
    assert_eq!(rounds.held().len(), 1);
    rounds.given_back();
    assert!(rounds.held().is_empty());
    assert_eq!(rounds.taken(), 2);
    assert_eq!(set_name(3), "round-3.set");
}
