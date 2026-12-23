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

fn danger() -> Census {
    Census {
        immediate: 0,
        ..healthy()
    }
}

/// Neither danger nor recovered: half of the feasible nodes have room.
fn between() -> Census {
    Census {
        immediate: 5,
        ..healthy()
    }
}

/// The pressure after each observation, in order.
fn observed(shape: &mut ShapePressure, seen: &[(Census, u64)]) -> Vec<Pressure> {
    seen.iter()
        .map(|(census, at)| shape.observe(census, UnixMs(*at)))
        .collect()
}

#[test]
fn high_falls_to_suspect_and_then_low_each_after_its_own_window() {
    use Pressure::{High, Low, Suspect};
    let mut shape = ShapePressure::new(UnixMs(0));
    assert_eq!(shape.observe(&danger(), UnixMs(0)), High);
    let seen = [0, 2_000, 4_900, 5_000, 5_900, 6_000].map(|at| (healthy(), at));
    assert_eq!(
        observed(&mut shape, &seen),
        [High, High, High, Suspect, Suspect, Low]
    );
    // Danger raises a low shape at once and starts both windows again.
    assert_eq!(shape.observe(&danger(), UnixMs(6_500)), High);
    let seen = [6_500, 11_499, 11_500].map(|at| (healthy(), at));
    assert_eq!(observed(&mut shape, &seen), [High, High, Suspect]);
}

#[test]
fn one_observation_after_a_silence_does_not_end_high() {
    let mut shape = ShapePressure::new(UnixMs(0));
    shape.observe(&danger(), UnixMs(0));
    // Nothing was seen to recover meanwhile: the window starts at this observation.
    assert_eq!(shape.observe(&healthy(), UnixMs(100_000)), Pressure::High);
}

#[test]
fn an_observation_between_takes_low_back_to_suspect() {
    let mut shape = ShapePressure::new(UnixMs(0));
    let seen = [0, 100, 1_100].map(|at| (healthy(), at));
    assert_eq!(
        observed(&mut shape, &seen).last().copied(),
        Some(Pressure::Low)
    );
    assert_eq!(shape.observe(&between(), UnixMs(1_200)), Pressure::Suspect);
}

#[test]
fn a_shape_is_calm_while_all_that_was_observed_was_recovered_and_again_once_it_is_low() {
    let mut shape = ShapePressure::new(UnixMs(0));
    assert!(!shape.is_calm(), "nothing was observed");
    // The pressure is still suspect, for want of time alone.
    assert_eq!(shape.observe(&healthy(), UnixMs(0)), Pressure::Suspect);
    assert!(shape.is_calm());
    // One observation that falls short ends it until the shape is low.
    assert_eq!(shape.observe(&between(), UnixMs(100)), Pressure::Suspect);
    assert!(!shape.is_calm());
    for (at, pressure, calm) in [
        (200, Pressure::Suspect, false),
        (1_199, Pressure::Suspect, false),
        (1_200, Pressure::Low, true),
    ] {
        assert_eq!(shape.observe(&healthy(), UnixMs(at)), pressure, "{at}");
        assert_eq!(shape.is_calm(), calm, "{at}");
    }
    shape.observe(&danger(), UnixMs(1_300));
    assert!(!shape.is_calm());
    shape.observe(&healthy(), UnixMs(1_400));
    shape.observe(&healthy(), UnixMs(6_400));
    assert_eq!(shape.pressure(), Pressure::Suspect);
    assert!(!shape.is_calm(), "suspect after a danger is no calm");
}

#[test]
fn a_break_in_recovery_starts_its_window_again() {
    use Pressure::{High, Low, Suspect};
    let mut shape = ShapePressure::new(UnixMs(0));
    shape.observe(&danger(), UnixMs(0));
    let seen = [
        (healthy(), 0),
        (healthy(), 4_000),
        (between(), 4_100),
        (healthy(), 4_200),
        (healthy(), 9_100),
        (healthy(), 9_200),
    ];
    assert_eq!(
        observed(&mut shape, &seen),
        [High, High, High, High, High, Suspect]
    );
    let seen = [
        (between(), 9_700),
        (healthy(), 10_200),
        (healthy(), 11_199),
        (healthy(), 11_200),
    ];
    assert_eq!(
        observed(&mut shape, &seen),
        [Suspect, Suspect, Suspect, Low]
    );
}

#[test]
fn figures_between_never_end_high() {
    let mut shape = ShapePressure::new(UnixMs(0));
    shape.observe(&danger(), UnixMs(0));
    for second in 1..600 {
        assert_eq!(
            shape.observe(&between(), UnixMs(second * 1_000)),
            Pressure::High
        );
    }
}

#[test]
fn a_shape_needs_two_observations_to_recover() {
    let mut shape = ShapePressure::new(UnixMs(0));
    shape.observe(&healthy(), UnixMs(0));
    assert_eq!(shape.observe(&healthy(), UnixMs(5_000)), Pressure::Suspect);
    assert_eq!(shape.observe(&healthy(), UnixMs(6_000)), Pressure::Low);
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
        calm: true,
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
    // Stock is sent once to a node with room while the shape is calm, whatever its size; else
    // nothing is sent and nothing waits.
    let stock = MechanismInput {
        stock_build: true,
        ..input
    };
    assert_eq!(mechanism(&stock, &settings), Mechanism::Direct);
    let large_stock = MechanismInput { vcpus: 33, ..stock };
    assert_eq!(mechanism(&large_stock, &settings), Mechanism::Direct);
    for declined in [
        MechanismInput {
            pressure: Pressure::Suspect,
            calm: false,
            ..stock
        },
        MechanismInput {
            pressure: Pressure::High,
            calm: false,
            ..stock
        },
        MechanismInput {
            immediate: 0,
            ..stock
        },
        MechanismInput {
            immediate: 0,
            ..large_stock
        },
    ] {
        assert_eq!(mechanism(&declined, &settings), Mechanism::Declined);
    }
    let no_offers = PlacementSettings {
        offers_enabled: false,
        ..settings
    };
    assert_eq!(mechanism(&high, &no_offers), Mechanism::Direct);
    // With no room now and no offer to wait for, nobody is asked.
    for pressure in [Pressure::Low, Pressure::Suspect, Pressure::High] {
        let full = MechanismInput {
            pressure,
            immediate: 0,
            ..high
        };
        assert_eq!(mechanism(&full, &no_offers), Mechanism::AwaitCapacity);
    }
    let scarce_stock = MechanismInput {
        calm: false,
        ..stock
    };
    assert_eq!(mechanism(&scarce_stock, &no_offers), Mechanism::Declined);
}

#[test]
fn a_walk_goes_as_far_as_its_mechanism_has_a_use_for() {
    let settings = PlacementSettings::default();
    let of =
        |pressure, vcpus, settings: &PlacementSettings| reach(pressure, vcpus, 1_024, settings);
    let four = |need| Reach { need, count: 4 };
    assert_eq!(of(Pressure::Low, 2, &settings), four(Need::Immediate));
    assert_eq!(of(Pressure::Suspect, 2, &settings), four(Need::Immediate));
    // Three tickets, best where there is room: a few nodes are looked at for it.
    let within = Need::ImmediateWithin(TICKETS_WITHIN);
    assert_eq!(of(Pressure::High, 2, &settings), four(within));
    let large = settings.large_above_vcpus + 1;
    for pressure in [Pressure::Low, Pressure::High] {
        assert_eq!(
            of(pressure, large, &settings),
            Reach {
                need: Need::ImmediateWithin(LARGE_WITHIN),
                count: 8,
            }
        );
    }
    // Without offers a node without room serves nothing.
    let without = PlacementSettings {
        offers_enabled: false,
        ..settings
    };
    assert_eq!(of(Pressure::High, large, &without), four(Need::Immediate));
}

/// Too few nodes heard is danger however well those that were heard do, for as long as it lasts.
#[test]
fn a_cell_mostly_unheard_never_gets_low() {
    let mut shape = ShapePressure::new(UnixMs(0));
    let thin = Census {
        listed: 1,
        membership: 10,
        ..healthy()
    };
    for second in 0..8 {
        assert_eq!(shape.observe(&thin, UnixMs(second * 1_000)), Pressure::High);
    }
}

/// One refusal is no scarcity, whatever the shape was thought of before.
#[test]
fn one_refusal_alone_raises_nothing() {
    let mut shape = ShapePressure::new(UnixMs(0));
    shape.feed(true, UnixMs(0));
    assert_eq!(shape.observe(&healthy(), UnixMs(0)), Pressure::Suspect);
    // Nor does it let the shape be low before more was heard.
    assert_eq!(shape.observe(&healthy(), UnixMs(9_000)), Pressure::Suspect);
}
