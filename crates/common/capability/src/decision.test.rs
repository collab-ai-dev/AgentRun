use std::cell::Cell;

use super::*;
use crate::capability::HostCapability as C;

fn present() -> ProbeOutcome {
    ProbeOutcome::present("found it")
}

fn absent() -> ProbeOutcome {
    ProbeOutcome::absent("not there")
}

#[test]
fn a_required_capability_is_taken_or_refuses_the_start() {
    let decision = decide(C::Kvm, Process::Control, None, present).unwrap();
    assert_eq!(decision.choice, Choice::Required);
    assert!(decision.enabled);
    assert_eq!(decision.probe, Some(present()));
    assert_eq!(decision.summary(), "enabled (present: found it)");

    let refusal = decide(C::Kvm, Process::Control, None, absent).unwrap_err();
    assert!(matches!(
        &refusal,
        Error::Refused { capability: C::Kvm, process: Process::Control, found, .. } if found == "not there"
    ));
    assert_eq!(refusal.refused_capability(), Some(C::Kvm));
    assert_eq!(
        refusal.to_string(),
        "the host lacks kvm, which the control process requires: not there"
    );
    // A setting does not soften a required capability.
    assert!(decide(C::Kvm, Process::Control, Some(Setting::Off), absent).is_err());
}

#[test]
fn auto_takes_the_feature_where_the_probe_finds_it() {
    let on = decide(
        C::UblkUserCopy,
        Process::Remote,
        Some(Setting::Auto),
        present,
    )
    .unwrap();
    assert_eq!((on.choice, on.enabled), (Choice::Auto, true));
    let off = decide(
        C::UblkUserCopy,
        Process::Remote,
        Some(Setting::Auto),
        absent,
    )
    .unwrap();
    assert_eq!((off.choice, off.enabled), (Choice::Auto, false));
    assert_eq!(off.probe, Some(absent()));
}

#[test]
fn on_refuses_a_host_without_the_feature() {
    let taken = decide(C::Userfaultfd, Process::Control, Some(Setting::On), present).unwrap();
    assert_eq!((taken.choice, taken.enabled), (Choice::On, true));
    let refusal = decide(C::Userfaultfd, Process::Control, Some(Setting::On), absent).unwrap_err();
    assert!(matches!(
        &refusal,
        Error::RefusedOn {
            setting: "remote_memory.userfaultfd",
            ..
        }
    ));
    assert!(
        refusal
            .to_string()
            .starts_with("remote_memory.userfaultfd is on")
    );
    // A capability with no setting key is named by its own name.
    let refusal = decide(C::UblkUserCopy, Process::Remote, Some(Setting::On), absent).unwrap_err();
    assert!(matches!(
        refusal,
        Error::RefusedOn {
            setting: "ublk_user_copy",
            ..
        }
    ));
}

#[test]
fn off_takes_the_second_path_without_probing() {
    let probed = Cell::new(false);
    let decision = decide(
        C::FirecrackerRounds,
        Process::Control,
        Some(Setting::Off),
        || {
            probed.set(true);
            present()
        },
    )
    .unwrap();
    assert!(!probed.get());
    assert_eq!((decision.choice, decision.enabled), (Choice::Off, false));
    assert_eq!(decision.probe, None);
    assert_eq!(decision.summary(), "disabled (not probed)");
}

#[test]
fn an_unset_optional_capability_takes_its_default() {
    let probed = Cell::new(0);
    let probe = || {
        probed.set(probed.get() + 1);
        present()
    };
    // userfaultfd defaults to off: no probe.
    let decision = decide(C::Userfaultfd, Process::Control, None, probe).unwrap();
    assert_eq!(decision.choice, Choice::Off);
    assert_eq!(probed.get(), 0);
    // direct I/O defaults to on.
    let decision = decide(C::FirecrackerDirectIo, Process::Control, None, probe).unwrap();
    assert_eq!(decision.choice, Choice::On);
    assert!(decide(C::FirecrackerDirectIo, Process::Control, None, absent).is_err());
    // io_uring defaults to auto.
    let decision = decide(C::FirecrackerIoUring, Process::Control, None, absent).unwrap();
    assert_eq!((decision.choice, decision.enabled), (Choice::Auto, false));
}

#[test]
fn an_automatic_capability_adapts() {
    let decision = decide(
        C::KvmTscControl,
        Process::Control,
        Some(Setting::On),
        absent,
    )
    .unwrap();
    assert_eq!(
        (decision.choice, decision.enabled),
        (Choice::Automatic, false)
    );
    let decision = decide(C::KvmTscControl, Process::Control, None, present).unwrap();
    assert!(decision.enabled);
}

#[test]
fn a_process_decides_only_what_it_uses() {
    let probed = Cell::new(false);
    let error = decide(C::Ublk, Process::Control, None, || {
        probed.set(true);
        present()
    })
    .unwrap_err();
    assert!(matches!(
        error,
        Error::NotUsedBy {
            capability: C::Ublk,
            process: Process::Control,
            ..
        }
    ));
    assert!(!probed.get());
    assert_eq!(error.refused_capability(), None);
}

#[test]
fn settings_parse_their_three_words() {
    for setting in [Setting::Auto, Setting::On, Setting::Off] {
        assert_eq!(setting.as_str().parse::<Setting>().unwrap(), setting);
        assert_eq!(setting.to_string(), setting.as_str());
    }
    let error = "yes".parse::<Setting>().unwrap_err();
    assert!(matches!(error, Error::InvalidSetting { .. }));
    assert!("Auto".parse::<Setting>().is_err());
    assert_eq!(serde_json::to_string(&Setting::Off).unwrap(), "\"off\"");
}

#[test]
fn choices_are_the_label_values() {
    let names: Vec<_> = [
        Choice::Required,
        Choice::Auto,
        Choice::On,
        Choice::Off,
        Choice::Automatic,
    ]
    .iter()
    .map(|choice| choice.as_str())
    .collect();
    assert_eq!(names, ["required", "auto", "on", "off", "automatic"]);
    assert_eq!(Choice::NAMES, &["choice"]);
    assert_eq!(serde_json::to_string(&Choice::Auto).unwrap(), "\"auto\"");
}

#[test]
fn outcomes_chain_a_precondition_and_a_proof() {
    let both = ProbeOutcome::present("tun opens").and(ProbeOutcome::present("a VM started"));
    assert_eq!(both, ProbeOutcome::present("tun opens; a VM started"));
    let proof_failed = ProbeOutcome::present("tun opens").and(ProbeOutcome::absent("no VM"));
    assert_eq!(proof_failed, ProbeOutcome::absent("tun opens; no VM"));
    let precondition_failed = ProbeOutcome::absent("no tun").and(ProbeOutcome::present("x"));
    assert_eq!(precondition_failed, ProbeOutcome::absent("no tun"));
    assert_eq!(ProbeOutcome::not_linux(), ProbeOutcome::absent("not Linux"));
    assert_eq!(ProbeOutcome::absent("x").to_string(), "absent: x");
}
