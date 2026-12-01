use super::*;

fn healthy() -> Census {
    Census {
        fit_slots: 40,
        parked: 0,
        listed: 100,
        membership: 100,
        immediate: 9,
        feasible: 10,
    }
}

#[test]
fn signals_are_parts_per_million() {
    let signals = Signals::of(&healthy(), 0);
    assert_eq!(signals.demand_per_slot_ppm, 25_000);
    assert_eq!(signals.coverage_ppm, 1_000_000);
    assert_eq!(signals.immediate_ppm, 900_000);
    assert!(!signals.danger());
    assert!(signals.recovered());

    let none = Census {
        fit_slots: 0,
        ..healthy()
    };
    assert_eq!(Signals::of(&none, 0).demand_per_slot_ppm, u64::MAX);
    assert!(Signals::of(&none, 0).danger());
}

#[test]
fn each_danger_signal_alone_raises_high() {
    let cases = [
        Census {
            fit_slots: 0,
            parked: 1,
            ..healthy()
        },
        Census {
            fit_slots: 2,
            parked: 3,
            ..healthy()
        },
        Census {
            immediate: 2,
            ..healthy()
        },
        Census {
            listed: 50,
            ..healthy()
        },
    ];
    for census in cases {
        let mut shape = ShapePressure::new(UnixMs(0));
        assert_eq!(
            shape.observe(&census, UnixMs(0)),
            Pressure::High,
            "{census:?}"
        );
    }
    let mut shape = ShapePressure::new(UnixMs(0));
    for _ in 0..3 {
        shape.feed(true, UnixMs(0));
    }
    // 1 - (3/4)^3 = 57.8 % of refusals.
    assert_eq!(shape.refusals_ppm(), 578_125);
    assert_eq!(shape.observe(&healthy(), UnixMs(0)), Pressure::High);
}

#[test]
fn high_falls_to_suspect_after_five_seconds_then_low_after_recovery() {
    let mut shape = ShapePressure::new(UnixMs(0));
    let danger = Census {
        immediate: 0,
        ..healthy()
    };
    assert_eq!(shape.observe(&danger, UnixMs(0)), Pressure::High);
    assert_eq!(shape.observe(&healthy(), UnixMs(4_999)), Pressure::High);
    assert_eq!(shape.observe(&healthy(), UnixMs(5_000)), Pressure::Suspect);
    // Recovery has held since 4,999 over two observations, but not for a second yet.
    assert_eq!(shape.observe(&healthy(), UnixMs(5_500)), Pressure::Suspect);
    assert_eq!(shape.observe(&healthy(), UnixMs(5_999)), Pressure::Low);
    // Low stays low without danger, even when not recovered.
    let middling = Census {
        immediate: 5,
        ..healthy()
    };
    assert_eq!(shape.observe(&middling, UnixMs(7_000)), Pressure::Low);
}

#[test]
fn a_break_in_recovery_starts_it_again() {
    let mut shape = ShapePressure::new(UnixMs(0));
    assert_eq!(shape.pressure(), Pressure::Suspect);
    shape.observe(&healthy(), UnixMs(0));
    let middling = Census {
        immediate: 5,
        ..healthy()
    };
    shape.observe(&middling, UnixMs(500));
    assert_eq!(shape.observe(&healthy(), UnixMs(1_000)), Pressure::Suspect);
    assert_eq!(shape.observe(&healthy(), UnixMs(1_999)), Pressure::Suspect);
    assert_eq!(shape.observe(&healthy(), UnixMs(2_000)), Pressure::Low);
}

#[test]
fn the_refusal_average_falls_with_successes() {
    let mut shape = ShapePressure::new(UnixMs(0));
    shape.feed(true, UnixMs(0));
    assert_eq!(shape.refusals_ppm(), 250_000);
    shape.feed(false, UnixMs(1));
    assert_eq!(shape.refusals_ppm(), 187_500);
    assert_eq!(shape.last_seen(), UnixMs(1));
}

#[test]
fn the_mechanism_follows_pressure_size_and_stock() {
    let settings = PlacementSettings::default();
    let input = MechanismInput {
        pressure: Pressure::Low,
        immediate: 1,
        vcpus: 2,
        memory_mib: 2_048,
        stock_build: false,
    };
    assert_eq!(mechanism(&input, &settings), Mechanism::Direct);
    let suspect_none = MechanismInput {
        pressure: Pressure::Suspect,
        immediate: 0,
        ..input
    };
    assert_eq!(
        mechanism(&suspect_none, &settings),
        Mechanism::Tickets {
            fanout: 1,
            room_first: false
        }
    );
    let high = MechanismInput {
        pressure: Pressure::High,
        ..input
    };
    assert_eq!(
        mechanism(&high, &settings),
        Mechanism::Tickets {
            fanout: 3,
            room_first: false
        }
    );
    let large = MechanismInput { vcpus: 33, ..input };
    assert_eq!(
        mechanism(&large, &settings),
        Mechanism::Tickets {
            fanout: 8,
            room_first: true
        }
    );
    let stock = MechanismInput {
        stock_build: true,
        pressure: Pressure::Suspect,
        ..input
    };
    assert!(matches!(
        mechanism(&stock, &settings),
        Mechanism::Tickets { fanout: 1, .. }
    ));
    let stock_low = MechanismInput {
        stock_build: true,
        ..input
    };
    assert_eq!(mechanism(&stock_low, &settings), Mechanism::Direct);
    let no_offers = PlacementSettings {
        offers_enabled: false,
        ..settings
    };
    assert_eq!(mechanism(&high, &no_offers), Mechanism::Direct);
}
