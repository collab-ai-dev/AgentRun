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
    assert_eq!(report.refused_rows().count(), 0);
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
fn what_the_guests_need_fails_the_report_only_where_the_node_does_not_start() {
    let line = |what, state| GuestLine {
        what,
        state,
        found: format!("{what} seen"),
    };
    let mut report = DoctorReport::run_all(&AllBut(BTreeSet::new()), |_| None);
    let bare = report.to_json().unwrap();
    assert!(!bare.contains("guests"), "{bare}");
    report.add_guests(vec![
        line("firmware", GuestState::Passed),
        line("guest kernel", GuestState::NotApplicable),
        line("display directory", GuestState::Warned),
    ]);
    assert!(report.passed());
    let lines = report.lines();
    let at = HostCapability::ALL.len();
    assert!(lines[at].starts_with("guests: firmware "), "{}", lines[at]);
    assert!(lines[at].contains("passed") && lines[at].ends_with("firmware seen"));
    assert!(lines[at + 1].contains("not applicable"));
    report.add_guests(vec![line("TSC scaling", GuestState::Refused)]);
    assert!(!report.passed());
    let json: serde_json::Value = serde_json::from_str(&report.to_json().unwrap()).unwrap();
    assert_eq!(json["guests"][3]["state"], "refused");
    assert_eq!(json["guests"][1]["state"], "not_applicable");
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
    let refused: Vec<_> = report.refused_rows().map(|row| row.capability).collect();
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

#[test]
fn what_else_refuses_the_host_fails_the_report_and_is_printed() {
    let mut report = DoctorReport::run_all(&AllBut(BTreeSet::new()), |_| None);
    report.refuse(None);
    assert!(report.passed());
    report.refuse(Some("no guest kernel".to_owned()));
    report.refuse(None);
    assert!(!report.passed());
    assert_eq!(report.lines().last().unwrap(), "refused: no guest kernel");
    report.host.meltdown = Some("Mitigation: PTI".to_owned());
    let json: serde_json::Value = serde_json::from_str(&report.to_json().unwrap()).unwrap();
    assert_eq!(json["refusals"][0], "no guest kernel");
    assert_eq!(json["host"]["meltdown"], "Mitigation: PTI");
    assert_eq!(json["passed"], false);
}
