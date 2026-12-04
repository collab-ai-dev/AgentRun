use std::collections::BTreeSet;

use super::*;
use crate::capability::HostCapability as C;
use crate::decision::ProbeOutcome;

/// A prober that finds everything but the named capabilities, and warns once.
struct AllBut(BTreeSet<HostCapability>);

impl Prober for AllBut {
    fn probe(&self, capability: HostCapability) -> ProbeOutcome {
        if self.0.contains(&capability) {
            ProbeOutcome::absent(format!("{capability} missing"))
        } else {
            ProbeOutcome::present(format!("{capability} found"))
        }
    }

    fn warnings(&self) -> Vec<String> {
        vec!["the CPU's Meltdown line reads \"Vulnerable\"".to_owned()]
    }
}

#[test]
fn a_host_with_everything_passes_with_one_line_per_feature() {
    let report = DoctorReport::run_all(&AllBut(BTreeSet::new()), |_| None);
    assert!(report.passed());
    assert_eq!(report.capabilities.len(), HostCapability::ALL.len());
    assert_eq!(report.refusals().count(), 0);
    let lines = report.lines();
    assert_eq!(lines.len(), HostCapability::ALL.len() + 1);
    assert!(lines[0].starts_with("kvm "), "{}", lines[0]);
    assert!(lines[0].contains("required") && lines[0].contains("enabled"));
    assert!(lines.last().unwrap().starts_with("warning: "));
    // Off features are probed by the doctor, and stay off.
    let userfaultfd = report.row(C::Userfaultfd).unwrap();
    assert_eq!(userfaultfd.choice, Choice::Off);
    assert!(userfaultfd.present);
    assert!(!userfaultfd.enabled);
    assert_eq!(userfaultfd.state(), "disabled");
    assert_eq!(userfaultfd.setting, Some(Setting::Off));
}

#[test]
fn a_missing_required_feature_fails_the_report_and_names_itself() {
    let missing: BTreeSet<_> = [C::Landlock, C::UblkUserCopy, C::FirecrackerDirectIo]
        .into_iter()
        .collect();
    let report = DoctorReport::run_all(&AllBut(missing), |capability| {
        (capability == C::UblkUserCopy).then_some(Setting::On)
    });
    assert!(!report.passed());
    let refused: Vec<_> = report.refusals().map(|row| row.capability).collect();
    // Landlock is required; user copy is set on; direct I/O defaults to on.
    assert_eq!(
        refused,
        vec![C::FirecrackerDirectIo, C::Landlock, C::UblkUserCopy]
    );
    let landlock = report.row(C::Landlock).unwrap();
    assert_eq!(landlock.state(), "refused");
    assert_eq!(landlock.choice, Choice::Required);
    assert_eq!(landlock.found, "landlock missing");
    assert!(landlock.line().contains("refused"));
    let user_copy = report.row(C::UblkUserCopy).unwrap();
    assert_eq!(user_copy.choice, Choice::On);
}

#[test]
fn the_report_is_json() {
    let report = DoctorReport::run(
        &AllBut([C::Ublk].into_iter().collect()),
        &[
            (C::Kvm, None),
            (C::Ublk, None),
            (C::Cachestat, Some(Setting::Off)),
        ],
    );
    let json: serde_json::Value = serde_json::from_str(&report.to_json().unwrap()).unwrap();
    assert_eq!(json["passed"], false);
    let rows = json["capabilities"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["capability"], "kvm");
    assert_eq!(rows[0]["kind"], "required");
    assert_eq!(rows[0]["processes"], serde_json::json!(["control"]));
    assert!(rows[0].get("setting").is_none());
    assert_eq!(rows[1]["refused"], true);
    assert_eq!(rows[1]["condition"], "where the node serves a device");
    assert_eq!(rows[2]["setting"], "off");
    assert_eq!(rows[2]["choice"], "off");
    assert_eq!(rows[2]["enabled"], false);
    assert_eq!(json["warnings"].as_array().unwrap().len(), 1);
}
