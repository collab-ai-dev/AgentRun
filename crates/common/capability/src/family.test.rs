use agentrun_metrics::{Registry, TextEncoder};

use super::*;
use crate::capability::HostCapability as C;
use crate::decision::{ProbeOutcome, Setting, decide};

#[test]
fn only_decided_capabilities_are_series() {
    static FAMILY: CapabilityFamily = CapabilityFamily::new();
    static REGISTRY: Registry = Registry::new();
    assert!(REGISTRY.register(&FAMILY));
    assert!(FAMILY.is_empty());
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(
        text.contains("# TYPE agentrun_capability_enabled gauge\n"),
        "{text}"
    );
    assert!(!text.contains("agentrun_capability_enabled{"), "{text}");

    let present = || ProbeOutcome::present("yes");
    let absent = || ProbeOutcome::absent("no");
    for decision in [
        decide(C::Ublk, Process::Remote, None, present).unwrap(),
        decide(
            C::UblkUserCopy,
            Process::Remote,
            Some(Setting::Auto),
            absent,
        )
        .unwrap(),
        decide(C::ProcessLandlock, Process::Remote, None, present).unwrap(),
        decide(
            C::ProcessLandlock,
            Process::Network,
            Some(Setting::On),
            present,
        )
        .unwrap(),
    ] {
        FAMILY.record(&decision).unwrap();
    }
    assert_eq!(FAMILY.len(), 4);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    for line in [
        "agentrun_capability_enabled{process=\"remote\",capability=\"ublk\",choice=\"required\"} 1\n",
        "agentrun_capability_enabled{process=\"remote\",capability=\"ublk_user_copy\",choice=\"auto\"} 0\n",
        "agentrun_capability_enabled{process=\"remote\",capability=\"process_landlock\",choice=\"off\"} 0\n",
        "agentrun_capability_enabled{process=\"network\",capability=\"process_landlock\",choice=\"on\"} 1\n",
    ] {
        assert!(text.contains(line), "missing {line:?} in\n{text}");
    }
    assert_eq!(FAMILY.enabled(Process::Remote, C::Ublk), Some(true));
    assert_eq!(
        FAMILY.enabled(Process::Remote, C::UblkUserCopy),
        Some(false)
    );
    assert_eq!(FAMILY.enabled(Process::Control, C::Kvm), None);
    assert!(format!("{FAMILY:?}").contains("decisions: 4"));
}

#[test]
fn a_decision_is_recorded_once_per_process() {
    let family = CapabilityFamily::default();
    let decision = decide(C::Cachestat, Process::Remote, None, || {
        ProbeOutcome::present("yes")
    })
    .unwrap();
    family.record(&decision).unwrap();
    let again = family.record(&decision).unwrap_err();
    assert!(matches!(
        again,
        Error::AlreadyDecided {
            capability: C::Cachestat,
            process: Process::Remote,
            ..
        }
    ));
    assert_eq!(family.len(), 1);
    assert_eq!(family.label_value(5, 0), "");
    assert_eq!(family.label_value(0, 3), "");
}
