use super::*;

#[test]
fn a_spread_is_by_nearest_rank() {
    let spread = Spread::of((1..=200).rev().collect()).unwrap();
    assert_eq!(
        spread,
        Spread {
            count: 200,
            p50: 100,
            p75: 150,
            p90: 180,
            p99: 198,
            max: 200,
        }
    );
    assert_eq!(Spread::of(vec![7]).unwrap().p50, 7);
    assert_eq!(Spread::of(Vec::new()), None);
}

#[test]
fn every_part_is_a_whole_line_of_the_log_as_soon_as_it_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("run.jsonl");
    let journal = Journal::open(Some(&path)).unwrap();
    journal.keep("settings", json!({"creates": 3}));
    journal.keep("window", json!({"number": 0}));
    journal.keep("played", json!({"place": 1}));
    let lines: Vec<Value> = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(
        lines[1],
        json!({"event": "window", "window": {"number": 0}})
    );
    journal.keep("window", json!({"number": 1}));
    assert_eq!(
        journal.report(),
        json!({"settings": {"creates": 3}, "windows": [{"number": 0}, {"number": 1}]})
    );
}
