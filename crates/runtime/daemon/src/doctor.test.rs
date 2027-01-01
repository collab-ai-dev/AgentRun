use super::*;

#[test]
fn the_doctor_reports_one_line_per_feature() {
    let (text, _passed) = doctor(None, false, false);
    assert!(text.lines().count() > 3, "{text}");
    let (json, _) = doctor(None, true, false);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let rows = value["capabilities"].as_array().unwrap();
    assert_eq!(rows.len(), HostCapability::ALL.len());
    // Without a node file only what every node needs can refuse the host.
    let refused: Vec<_> = rows
        .iter()
        .filter(|row| row["refused"] == true)
        .map(|row| row["capability"].as_str().unwrap().to_owned())
        .collect();
    let every: Vec<_> = OF_EVERY_NODE.iter().map(|of| of.as_str()).collect();
    assert!(
        refused.iter().all(|of| every.contains(&of.as_str())),
        "{refused:?}"
    );
}

#[test]
fn a_node_is_judged_by_what_its_own_processes_decide() {
    let mut configuration = NodeConfiguration::default();
    configuration.vmm.backend = Some(Configured::Firecracker);
    configuration.network.native.enabled = true;
    let report = examine(Some(&configuration), false);
    // Nothing of the VMM this node does not run.
    assert_eq!(report.row(HostCapability::CloudHypervisor), None);
    let row = |capability| report.row(capability).unwrap();
    assert!(!row(HostCapability::Ublk).refused, "no start asks for it");
    if cfg!(target_os = "linux") {
        for of in [
            HostCapability::NfTablesDestroy,
            HostCapability::NativeNetwork,
        ] {
            assert_eq!(row(of).state(), "unproven", "{of:?}");
        }
    }
    let decided: Vec<_> = decided(BackendKind::Firecracker, &configuration)
        .into_iter()
        .map(|(capability, _)| capability)
        .collect();
    assert!(decided.contains(&HostCapability::LocalBindDetection));
    assert!(decided.contains(&HostCapability::NativeNetwork));
    let mut once = decided.clone();
    once.sort_by_key(|of| of.as_str());
    once.dedup();
    assert_eq!(once.len(), decided.len(), "{decided:?}");
}

#[test]
fn a_node_file_that_no_start_takes_is_refused_and_the_development_profile_is_not() {
    let none = NodeConfiguration::default();
    let report = examine(Some(&none), false);
    assert!(!report.passed());
    assert!(
        report
            .refusals
            .iter()
            .any(|why| why.contains("vmm.backend")),
        "{:?}",
        report.refusals
    );
    let mut development = NodeConfiguration::default();
    development.vmm.backend = Some(Configured::Simulated);
    assert_eq!(examine(Some(&development), false).refused_rows().count(), 0);
}
