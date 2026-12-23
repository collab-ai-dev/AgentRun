use super::*;

#[test]
fn every_built_in_scenario_loads() {
    for (name, _) in BUILT_IN {
        let scenario = Scenario::load(name).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(!scenario.classes(10).is_empty());
    }
    assert!(Scenario::load("/no/such/file").is_err());
}

#[test]
fn classes_take_their_parts_and_are_spread() {
    let scenario = Scenario::load("heterogeneous").unwrap();
    let classes = scenario.classes(50);
    assert_eq!(classes.iter().filter(|class| **class == 0).count(), 30);
    // No ten nodes in a row are far from the parts.
    for ten in classes.chunks(10) {
        let first = ten.iter().filter(|class| **class == 0).count();
        assert!((5..=7).contains(&first), "{ten:?}");
    }
}

#[test]
fn the_business_mix_has_its_shares_and_means() {
    let scenario = Scenario::load("business-mix").unwrap();
    let draws = 200_000u64;
    let (mut vcpus, mut mib) = (0, 0);
    for index in 0..draws {
        let of = scenario.workloads[scenario.workload(42, index)].resources;
        vcpus += of.vcpus;
        mib += of.memory_mib;
    }
    let (vcpus, gib) = (
        vcpus as f64 / draws as f64,
        mib as f64 / draws as f64 / 1_024.0,
    );
    assert!((vcpus - 3.66).abs() < 0.1, "{vcpus}");
    assert!((gib - 7.29).abs() < 0.2, "{gib}");
}

/// The turnover cell asks for the business mix, of nodes that its memory fills first.
#[test]
fn the_turnover_cell_asks_for_the_business_mix() {
    let mix = Scenario::load("business-mix").unwrap();
    let turnover = Scenario::load("turnover").unwrap();
    assert_eq!(turnover.workloads, mix.workloads);
    let node = turnover.sells(0, 1.0);
    assert_eq!(node.vcpu_millicores(), 1_200_000);
    assert_eq!(node.memory_mib(), 1_000 * 1_024);
}

#[test]
fn phases_come_in_their_order() {
    let scenario = Scenario::load("fragmentation").unwrap();
    assert_eq!(scenario.creates(), Some(386));
    assert_eq!(scenario.workload(1, 383), 0);
    assert_eq!(scenario.workload(1, 384), 1);
}

#[test]
fn a_scenario_that_does_not_add_up_is_refused() {
    let mut scenario = Scenario::load("mixed").unwrap();
    scenario.workloads[0].percent += 1.0;
    assert!(scenario.check().is_err());
    let mut scenario = Scenario::load("fragmentation").unwrap();
    scenario.phases[0].workload = "none".to_owned();
    assert!(scenario.check().is_err());
}

#[test]
fn a_node_sells_its_resources_times_the_factor() {
    let scenario = Scenario::load("small").unwrap();
    let sold = scenario.sells(0, 2.0);
    assert_eq!(sold.vcpu_millicores(), 128_000);
    assert_eq!(sold.memory_mib(), 131_072);
    assert_eq!(sold.sandboxes(), 4_096);
}
