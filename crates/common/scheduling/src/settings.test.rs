use super::*;

#[test]
fn the_defaults_are_valid() {
    let settings = PlacementSettings::default().validate().unwrap();
    assert_eq!(settings.round_interval_ms, 100);
    assert_eq!(settings.node_silent_beats, 3);
    assert_eq!(
        (settings.fill_low_percent, settings.fill_high_percent),
        (20, 90)
    );
}

#[test]
fn bounds_are_checked() {
    let base = PlacementSettings::default();
    // Equal levels spread every create over the cell.
    let spread = PlacementSettings {
        fill_low_percent: 100,
        fill_high_percent: 100,
        ..base
    };
    assert!(spread.validate().is_ok());
    for settings in [
        PlacementSettings {
            fill_low_percent: 91,
            ..base
        },
        PlacementSettings {
            fill_high_percent: 101,
            ..base
        },
        PlacementSettings {
            node_silent_beats: 1,
            ..base
        },
        PlacementSettings {
            ticket_fanout: 0,
            ..base
        },
        PlacementSettings {
            ticket_fanout: 9,
            ..base
        },
        PlacementSettings {
            large_ticket_fanout: 9,
            ..base
        },
        PlacementSettings {
            round_interval_ms: 0,
            ..base
        },
    ] {
        assert!(settings.validate().is_err(), "{settings:?}");
    }
    assert!(
        PlacementSettings {
            node_silent_beats: 2,
            ..base
        }
        .validate()
        .is_ok()
    );
}

#[test]
fn a_large_create_is_above_either_bound() {
    let settings = PlacementSettings::default();
    assert!(!settings.is_large(32, 65_536));
    assert!(settings.is_large(33, 1));
    assert!(settings.is_large(1, 65_537));
}
