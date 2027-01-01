#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn the_mode_in_force_is_the_one_in_parentheses_and_lazy_alone_is_told_of() {
    for (modes, mode) in [
        ("full (lazy)\n", Preemption::Lazy),
        ("none voluntary full (lazy)\n", Preemption::Lazy),
        ("(full) lazy\n", Preemption::Full),
        ("none voluntary (full)\n", Preemption::Full),
        ("none (voluntary) full\n", Preemption::Voluntary),
        ("(none) voluntary full\n", Preemption::None),
        ("", Preemption::Unknown),
        ("lazy full\n", Preemption::Unknown),
        ("full (eager)\n", Preemption::Unknown),
    ] {
        assert_eq!(Preemption::of(modes), mode, "{modes:?}");
        let advice = mode.advice();
        assert_eq!(advice.is_some(), mode == Preemption::Lazy, "{modes:?}");
        assert!(advice.is_none_or(|advice| advice.contains("preempt=full")));
    }
}

#[test]
fn a_kernel_that_tells_nothing_is_not_guessed_at() {
    let dir = tempfile::tempdir().unwrap();
    let modes = dir.path().join("preempt");
    assert_eq!(look_at(&modes), Preemption::Unknown);
    std::fs::write(&modes, "full (lazy)\n").unwrap();
    assert_eq!(look_at(&modes), Preemption::Lazy);
}
