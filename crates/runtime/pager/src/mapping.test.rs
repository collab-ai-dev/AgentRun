use agentrun_cow::{Run, RunSource, RunTable};

use super::*;

const MIB: u64 = 1 << 20;

#[test]
fn data_runs_join_across_small_gaps() {
    let runs = [(0, MIB), (2 * MIB, MIB), (6 * MIB, MIB), (7 * MIB, 0)];
    assert_eq!(
        join_data_runs(&runs),
        Some(vec![(0, 3 * MIB), (6 * MIB, MIB)])
    );
    let many: Vec<(u64, u64)> = (0..1025).map(|i| (i * 4 * MIB, 4096)).collect();
    assert_eq!(join_data_runs(&many), None);
    assert_eq!(join_data_runs(&many[..1024]).map(|r| r.len()), Some(1024));
    assert_eq!(join_data_runs(&[]), Some(Vec::new()));
}

fn table(size: u64, runs: Vec<Run>) -> RunTable {
    RunTable {
        layers: 2,
        file_size: size,
        runs,
    }
}

#[test]
fn runs_map_over_no_base_and_large_holes_map_anonymous() {
    let size = 16 * MIB;
    let t = table(
        size,
        vec![
            Run {
                first: MIB,
                length: MIB,
                source: RunSource::Layer(1),
                offset: 8192,
            },
            Run {
                first: 9 * MIB,
                length: 4096,
                source: RunSource::Zero,
                offset: 0,
            },
        ],
    );
    // The base holds data in [0, 4 MiB) and [12 MiB, 16 MiB): one hole of 8 MiB.
    let pieces = plan_mapping(&t, Some(&[(0, 4 * MIB), (12 * MIB, 4 * MIB)]));
    assert_eq!(
        pieces,
        vec![
            Piece::Base {
                first: 0,
                length: MIB
            },
            Piece::Layer {
                first: MIB,
                length: MIB,
                layer: 1,
                offset: 8192
            },
            Piece::Base {
                first: 2 * MIB,
                length: 2 * MIB
            },
            Piece::Hole {
                first: 4 * MIB,
                length: 5 * MIB
            },
            Piece::Zero {
                first: 9 * MIB,
                length: 4096
            },
            Piece::Hole {
                first: 9 * MIB + 4096,
                length: 3 * MIB - 4096
            },
            Piece::Base {
                first: 12 * MIB,
                length: 4 * MIB
            },
        ]
    );
    let mut at = 0;
    for p in &pieces {
        assert_eq!(p.range().start, at);
        at = p.range().end;
    }
    assert_eq!(at, size);
    assert!(pieces[3].no_huge_pages() && pieces[4].no_huge_pages());
    assert!(!pieces[0].no_huge_pages());
}

#[test]
fn small_holes_stay_mapped_from_the_base() {
    let t = table(8 * MIB, Vec::new());
    let pieces = plan_mapping(&t, Some(&[(0, 3 * MIB), (4 * MIB, 4 * MIB)]));
    assert_eq!(
        pieces,
        vec![Piece::Base {
            first: 0,
            length: 8 * MIB
        }]
    );
    // No runs told: one piece of the base.
    assert_eq!(plan_mapping(&t, None).len(), 1);
    // A file of holes maps anonymous memory alone.
    assert_eq!(
        plan_mapping(&t, Some(&[])),
        vec![Piece::Hole {
            first: 0,
            length: 8 * MIB
        }]
    );
}

#[test]
fn only_the_256_largest_holes_map_anonymous() {
    let size = 300 * 4 * MIB;
    let runs: Vec<(u64, u64)> = (0..300)
        .map(|i| (i * 4 * MIB, MIB + (i % 2) * 4096))
        .collect();
    let holes = plan_mapping(&table(size, Vec::new()), Some(&runs))
        .into_iter()
        .filter(|p| matches!(p, Piece::Hole { .. }))
        .count();
    assert_eq!(holes, 256);
}

#[test]
fn advice_follows_the_burst() {
    assert_eq!(file_advice(9), FileAdvice::Normal);
    assert_eq!(file_advice(10), FileAdvice::Random);
    assert_eq!(device_advice(10, &[64, 70]), DeviceAdvice::PageAtATime);
    assert_eq!(device_advice(10, &[64, 63]), DeviceAdvice::ReadAround);
    assert_eq!(device_advice(9, &[100]), DeviceAdvice::ReadAround);
    assert_eq!(device_advice(100, &[]), DeviceAdvice::ReadAround);
}
