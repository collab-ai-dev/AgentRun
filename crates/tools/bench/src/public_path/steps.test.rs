use super::*;

fn cell(case: &'static str, threads: usize, ns: &[f64]) -> Cell {
    Cell {
        case,
        threads,
        ns: ns.to_vec(),
        median_ns: None,
    }
}

#[test]
fn sharing_the_processors_is_no_disturbance_and_waiting_in_turn_is() {
    // Four processors: 64 threads that do not disturb each other take 16 times as long each.
    let cells = [
        cell("apart", 1, &[100.0, 140.0]),
        cell("apart", 64, &[1_600.0, 9_000.0]),
        cell("in turn", 1, &[100.0]),
        cell("in turn", 64, &[6_400.0]),
        cell("never", 1, &[f64::INFINITY]),
        cell("never", 64, &[f64::INFINITY]),
    ];
    let found = disturbance(&cells, 4);
    assert_eq!(found[..2], [("apart", 1.0), ("in turn", 4.0)]);
    assert!(!found[2].1.le(&1e9));
}
