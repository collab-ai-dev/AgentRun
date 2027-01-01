use super::*;

#[test]
fn the_working_sandboxes_change_with_each_window_until_all_have_worked() {
    let block = |window| -> Vec<u32> {
        (0..1_250)
            .filter(|place| works(window, *place, 1_250, 20))
            .collect()
    };
    assert_eq!(block(0), (0..250).collect::<Vec<_>>());
    assert_eq!(block(1), (250..500).collect::<Vec<_>>());
    assert_eq!(block(5), block(0));
    for places in [1, 7, 10, 33] {
        for percent in [1, 20, 34, 100] {
            let worked: std::collections::BTreeSet<u32> = (0..first_steady(percent))
                .flat_map(|window| {
                    (0..places).filter(move |place| works(window, *place, places, percent))
                })
                .collect();
            assert_eq!(worked.len(), places as usize, "{places} at {percent} %");
        }
    }
    assert!(!works(0, 0, 0, 20));
}

#[test]
fn a_run_counts_from_the_window_after_every_place_has_worked() {
    assert_eq!(first_steady(20), 5);
    assert_eq!(first_steady(100), 1);
    assert_eq!(first_steady(30), 4);
}

#[test]
fn a_guest_whose_memory_climbs_is_not_steady() {
    let rising: Vec<f64> = (0..12).map(|n| 100.0 * 1.05_f64.powi(n)).collect();
    assert_eq!(climb(&rising, 20).steady, Steady::NotSteady);
    // Seven windows of one host that held 1,250 guests, after five in which each worked once.
    let held = [
        60.0, 80.0, 95.0, 108.0, 117.0, 122.6, 123.0, 122.9, 122.7, 122.8, 122.9, 122.7,
    ];
    let judged = climb(&held, 20);
    assert_eq!((judged.first_steady_window, judged.windows), (6, 7));
    assert_eq!(judged.steady, Steady::Steady);
    assert!((judged.mean_leaf_mib.unwrap() - 122.8).abs() < 0.05);
    assert!(judged.slope_mib_a_window.unwrap().abs() < 0.1);
}

#[test]
fn too_few_windows_say_nothing() {
    for windows in [0, 3, 5, 7] {
        let judged = climb(&vec![100.0; windows], 20);
        assert_eq!(judged.steady, Steady::Unknown, "{windows}");
        assert_eq!(judged.slope_mib_a_window, None);
    }
    assert_eq!(climb(&[100.0; 8], 20).steady, Steady::Steady);
}
