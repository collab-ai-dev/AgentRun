#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn a_shape_s_reports_are_read_taken_and_measured() {
    let args = |shapes: &[&str], nodes| FactsArgs {
        nodes,
        rounds: 40,
        shapes: shapes.iter().map(|text| (*text).to_owned()).collect(),
    };
    let report = run(&args(&["3/0", "20/10"], 10)).unwrap();
    let [few, more] = &report.shapes[..] else {
        panic!("{report:?}");
    };
    assert_eq!((more.tenants, more.templates), (20, 10));
    assert!(more.full_bytes > few.full_bytes, "{report:?}");
    // What moved is said, not what is held.
    assert!(more.change_bytes < few.full_bytes * 2, "{report:?}");
    assert!(more.full_us.p50 > 0.0 && more.change_us.p50 > 0.0);

    for refused in [args(&["3"], 10), args(&["0/1"], 10), args(&["3/0"], 1)] {
        assert!(run(&refused).is_err());
    }
}
