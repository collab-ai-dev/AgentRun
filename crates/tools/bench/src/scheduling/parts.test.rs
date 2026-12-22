#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn each_part_is_timed_on_a_cell_that_does_what_it_says() {
    let report = run(&PartsArgs {
        nodes: vec![40],
        rounds: 20,
        tenants: 3,
    })
    .unwrap();
    let of = &report.sizes[0];
    // A create stops at its sample where there is room, and looks at every node where none has.
    assert!(of.nodes_looked_at < 40.0, "{of:?}");
    assert!((of.nodes_looked_at_full - 40.0).abs() < 1e-9, "{of:?}");
    assert!(of.burst_nodes > 1 && of.burst_most < 40, "{of:?}");
    assert!(of.read_us.p50 > 0.0 && of.put_us.p50 > 0.0 && of.census_us.p50 > 0.0);
}
