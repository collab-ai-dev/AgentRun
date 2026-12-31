use agentrun_metrics::{LabelSet, Registry, TextEncoder};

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

#[test]
fn a_spawn_s_steps_and_a_build_s_end_are_counted() {
    let shape = JailShape::ALL[0];
    let labels = BuildLabels {
        jail: JailLabel::of(shape),
        outcome: BuildEnd::Deferred,
    };
    let before = METRICS.process_pool_builds_total.get(labels);
    METRICS.build_ended(shape, BuildEnd::Deferred);
    assert!(METRICS.process_pool_builds_total.get(labels) > before);
    METRICS.spawn_step(SpawnStep::Clone, Duration::from_millis(3));
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&METRICS);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(text.contains("agentrun_vmm_spawn_step_seconds_count{step=\"clone\"}"));
}
