use std::cell::RefCell;
use std::collections::BTreeMap;

use super::*;
use crate::capability::HostCapability as C;
use crate::decision::{Choice, ProbeOutcome};

/// A prober that answers from a table and remembers what it was asked.
#[derive(Default)]
struct Table {
    answers: BTreeMap<HostCapability, ProbeOutcome>,
    asked: RefCell<Vec<HostCapability>>,
}

impl Table {
    fn with(mut self, capability: HostCapability, present: bool) -> Self {
        let outcome = if present {
            ProbeOutcome::present(format!("{capability} found"))
        } else {
            ProbeOutcome::absent(format!("{capability} missing"))
        };
        self.answers.insert(capability, outcome);
        self
    }
}

impl Prober for Table {
    fn probe(&self, capability: HostCapability) -> ProbeOutcome {
        self.asked.borrow_mut().push(capability);
        self.answers
            .get(&capability)
            .cloned()
            .unwrap_or_else(|| ProbeOutcome::absent("unknown"))
    }
}

#[test]
fn a_process_decides_each_capability_once_and_exports_it() {
    let family = CapabilityFamily::new();
    let prober = Table::default()
        .with(C::Ublk, true)
        .with(C::UblkWorkerRecovery, true)
        .with(C::UblkUserCopy, false)
        .with(C::UblkUpdateSize, true)
        .with(C::Cachestat, true)
        .with(C::ProcessLandlock, true);
    let capabilities = HostCapabilities::decide_all(
        Process::Remote,
        |capability| (capability == C::ProcessLandlock).then_some(Setting::Auto),
        &prober,
        &family,
    )
    .unwrap();
    assert_eq!(capabilities.process(), Process::Remote);
    assert_eq!(capabilities.decisions().len(), 7);
    assert!(capabilities.is_enabled(C::Ublk));
    assert!(capabilities.is_enabled(C::ProcessLandlock));
    assert!(!capabilities.is_enabled(C::UblkUserCopy));
    // Batch I/O defaults to off: decided, not probed.
    assert_eq!(
        capabilities
            .decision(C::UblkBatchIo)
            .map(|decision| decision.choice),
        Some(Choice::Off)
    );
    assert!(!prober.asked.borrow().contains(&C::UblkBatchIo));
    assert!(!capabilities.is_enabled(C::Kvm));
    assert_eq!(family.len(), 7);
    assert_eq!(family.enabled(Process::Remote, C::Cachestat), Some(true));
    let text = capabilities.to_string();
    assert_eq!(text.lines().count(), 7);
    assert!(text.contains("remote ublk_user_copy auto: disabled (absent: ublk_user_copy missing)"));

    // Deciding again in the same process is refused.
    let again = HostCapabilities::decide(Process::Remote, &[(C::Ublk, None)], &prober, &family);
    assert!(matches!(again, Err(Error::AlreadyDecided { .. })));
}

#[test]
fn every_capability_is_decided_and_logged_before_the_first_refusal_answers() {
    let family = CapabilityFamily::new();
    let prober = Table::default()
        .with(C::Kvm, false)
        .with(C::VmmAccounts, true)
        .with(C::Landlock, false);
    let wanted = [(C::Kvm, None), (C::VmmAccounts, None), (C::Landlock, None)];
    let refusal =
        HostCapabilities::decide(Process::Control, &wanted, &prober, &family).unwrap_err();
    assert_eq!(refusal.refused_capability(), Some(C::Kvm));
    assert_eq!(
        *prober.asked.borrow(),
        vec![C::Kvm, C::VmmAccounts, C::Landlock]
    );
    // The capability that was decided is exported; the refused ones are not.
    assert_eq!(family.len(), 1);
    assert_eq!(family.enabled(Process::Control, C::VmmAccounts), Some(true));
}

#[test]
fn a_bad_request_is_refused_before_anything_is_probed() {
    let family = CapabilityFamily::new();
    let prober = Table::default().with(C::Kvm, true);
    let twice = HostCapabilities::decide(
        Process::Control,
        &[(C::Kvm, None), (C::Kvm, None)],
        &prober,
        &family,
    );
    assert!(matches!(twice, Err(Error::AlreadyDecided { .. })));
    let foreign = HostCapabilities::decide(Process::Network, &[(C::Kvm, None)], &prober, &family);
    assert!(matches!(foreign, Err(Error::NotUsedBy { .. })));
    assert!(prober.asked.borrow().is_empty());
    assert!(family.is_empty());
}

#[test]
fn the_meltdown_line_is_stated_as_the_kernel_writes_it() {
    for (file, line) in [
        ("Not affected\n", Some("Not affected")),
        ("Mitigation: PTI\n", Some("Mitigation: PTI")),
        ("Vulnerable\n", Some("Vulnerable")),
        ("", None),
        (" \n", None),
    ] {
        assert_eq!(stated(file).as_deref(), line, "{file:?}");
    }
}
