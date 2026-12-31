use super::*;

fn figures(ask: IdleReclaimAsk) -> [u32; 3] {
    [
        ask.after_secs(),
        ask.min_growth_mib(),
        ask.max_cpu_millicores(),
    ]
}

#[test]
fn an_ask_outside_its_bounds_is_refused_and_one_that_is_off_is_none() {
    let off = IdleReclaimAsk::checked(0, Some(0), Some(0)).unwrap();
    assert_eq!(
        off, None,
        "the other figures of an ask that is off are not looked at"
    );
    for (after, growth, cpu, taken) in [
        (1, None, None, [1, 32, 50]),
        (
            86_400,
            Some(1_048_576),
            Some(1_000_000),
            [86_400, 1_048_576, 1_000_000],
        ),
        (60, Some(1), Some(1), [60, 1, 1]),
    ] {
        let ask = IdleReclaimAsk::checked(after, growth, cpu)
            .unwrap()
            .unwrap();
        assert_eq!(figures(ask), taken);
    }
    for (after, growth, cpu) in [
        (86_401, None, None),
        (60, Some(0), None),
        (60, Some(1_048_577), None),
        (60, None, Some(0)),
        (60, None, Some(1_000_001)),
    ] {
        let error = IdleReclaimAsk::checked(after, growth, cpu).unwrap_err();
        assert!(matches!(error, DomainError::Invalid { .. }), "{error:?}");
    }
}

#[test]
fn a_record_holds_the_three_figures_and_nothing_else() {
    let ask = IdleReclaimAsk::checked(120, None, Some(20))
        .unwrap()
        .unwrap();
    let json = serde_json::to_value(ask).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"after_secs": 120, "min_growth_mib": 32, "max_cpu_millicores": 20})
    );
    assert_eq!(serde_json::from_value::<IdleReclaimAsk>(json).unwrap(), ask);
    for wrong in [
        serde_json::json!({"after_secs": 0, "min_growth_mib": 32, "max_cpu_millicores": 20}),
        serde_json::json!({"after_secs": 1, "min_growth_mib": 0, "max_cpu_millicores": 20}),
        serde_json::json!({"after_secs": 1, "min_growth_mib": 32}),
        serde_json::json!({"after_secs": 1, "min_growth_mib": 1, "max_cpu_millicores": 1, "x": 1}),
    ] {
        serde_json::from_value::<IdleReclaimAsk>(wrong).unwrap_err();
    }
}
