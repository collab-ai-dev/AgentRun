use super::*;

#[test]
fn each_class_maps_to_its_priority() {
    let latency = Priority::of(SandboxClass::LatencySensitive, 2);
    assert_eq!(latency.share, CpuShare::Weight(200));
    assert_eq!(latency.oom_score_adj, 500);
    assert_eq!(latency.reclaim_age, Duration::from_secs(30));
    let best = Priority::of(SandboxClass::BestEffort, 8);
    assert_eq!(best.share, CpuShare::Idle);
    assert_eq!(best.oom_score_adj, 900);
    assert_eq!(best.reclaim_age, Duration::from_secs(5));
    assert_eq!(latency.oom_score_write(SPAWNED_OOM_SCORE_ADJ), Some(500));
    assert_eq!(latency.oom_score_write(STOCK_OOM_SCORE_ADJ), None);
    assert_eq!(best.oom_score_write(STOCK_OOM_SCORE_ADJ), Some(900));
}
