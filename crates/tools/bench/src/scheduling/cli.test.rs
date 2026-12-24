use super::*;

#[test]
fn the_defaults_run_production_limits_and_pass_their_checks() {
    let args = CellArgs::default();
    args.check().unwrap();
    assert!(args.overrides().is_empty());
    assert_eq!(args.steady(), 1_000);
}

#[test]
fn a_wider_limit_is_listed() {
    let args = CellArgs {
        max_queued_operations: 1_001,
        beat_ms: 1_000,
        ..CellArgs::default()
    };
    assert_eq!(args.overrides(), ["max_queued_operations", "beat"]);
}

#[test]
fn what_a_run_cannot_mean_is_refused() {
    let bad = [
        CellArgs {
            beat_ms: 1_500,
            ..CellArgs::default()
        },
        CellArgs {
            warmup_ms: 1_000,
            ..CellArgs::default()
        },
        CellArgs {
            duration_ms: Some(2_000),
            warmup_ms: 2_000,
            ..CellArgs::default()
        },
        CellArgs {
            duration_ms: Some(2_000),
            rate: 0.0,
            ..CellArgs::default()
        },
        CellArgs {
            nodes: 100_000,
            node_batch: 10,
            ..CellArgs::default()
        },
    ];
    for args in bad {
        assert!(args.check().is_err(), "{args:?}");
    }
}

#[test]
fn a_duration_plans_its_creates() {
    let args = CellArgs {
        duration_ms: Some(2_000),
        rate: 20.0,
        ..CellArgs::default()
    };
    assert_eq!(args.steady(), 40);
}
