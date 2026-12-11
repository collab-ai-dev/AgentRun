use agentrun_metrics::LabelSet;

use super::*;

#[test]
fn a_shape_s_label_is_its_name() {
    for shape in JailShape::ALL {
        let label = JailLabel::of(shape);
        assert_eq!(JailLabel::value(label.index(), 0), shape.as_str());
    }
}

#[test]
fn a_claim_is_counted_by_its_shape_and_outcome() {
    let shape = JailShape::ALL[3];
    let hits = METRICS.claims(shape, ClaimOutcome::Hit);
    let misses = METRICS.claims(shape, ClaimOutcome::Miss);
    METRICS.claim(shape, true);
    METRICS.claim(shape, false);
    METRICS.claim(shape, false);
    assert!(METRICS.claims(shape, ClaimOutcome::Hit) > hits);
    assert!(METRICS.claims(shape, ClaimOutcome::Miss) >= misses + 2);
}
