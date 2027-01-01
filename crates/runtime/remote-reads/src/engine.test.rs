use super::*;

#[test]
fn a_read_earns_a_twentieth_of_a_hedge_and_eight_are_held() {
    let hedges = HedgeTokens::new(0.95);
    assert!(!hedges.try_spend());
    for _ in 0..19 {
        hedges.earn();
    }
    assert!(!hedges.try_spend());
    hedges.earn();
    assert!(hedges.try_spend());
    for _ in 0..10_000 {
        hedges.earn();
    }
    assert_eq!(hedges.held(), 8_000_000);
    for _ in 0..8 {
        assert!(hedges.try_spend());
    }
    assert!(!hedges.try_spend());
}

/// A quantile far out earns little, and not nothing.
#[test]
fn a_share_below_a_hundredth_adds_up() {
    let hedges = HedgeTokens::new(0.996);
    for _ in 0..249 {
        hedges.earn();
    }
    assert!(!hedges.try_spend());
    hedges.earn();
    assert!(hedges.try_spend());
}

#[test]
fn an_engine_starts_with_its_rooms_free() {
    let engine = Engine::new(EngineSettings::default());
    assert_eq!(engine.window_budget().free(), WINDOW_BUDGET);
    assert_eq!(engine.guest_room().free(), GUEST_WRITE_BEHIND);
    assert_eq!(engine.background_room().free(), BACKGROUND_WRITE_BEHIND);
    assert_eq!(engine.scheduler().snapshot().floors, [8, 64, 1, 1]);
}
