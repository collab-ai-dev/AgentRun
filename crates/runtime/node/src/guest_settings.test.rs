use agentrun_artifact_format::AgentVersion;
use agentrun_vmm_ir::test_support::linux_spec;

use super::*;

fn guest(os: GuestOs, minor: u32) -> VmSpec {
    let mut spec = linux_spec("/vm").unwrap();
    spec.runtime.os = os;
    spec.tools.agent_wire = AgentVersion { major: 1, minor };
    spec
}

fn ask() -> IdleReclaimAsk {
    IdleReclaimAsk::checked(60, None, Some(20))
        .unwrap()
        .unwrap()
}

const ASKED: IdleReclaim = IdleReclaim {
    after_secs: 60,
    min_growth_mib: 32,
    max_cpu_millicores: 20,
};

#[test]
fn a_boot_says_what_was_asked_and_a_restore_also_what_was_not() {
    for os in [GuestOs::Linux, GuestOs::Android] {
        let guest = guest(os, 7);
        for (start, asked, idle_reclaim) in [
            (RunStart::Boot, None, None),
            (RunStart::Boot, Some(ask()), Some(ASKED)),
            (RunStart::Restore, None, Some(IdleReclaim::OFF)),
            (RunStart::Restore, Some(ask()), Some(ASKED)),
        ] {
            // An interval of 0 is said too: a restored guest may look at another.
            for every in [0, 10] {
                let said = GuestSettings::of_start(start, &guest, every, asked).unwrap();
                let wanted = GuestSettings {
                    trim_free_lists_secs: Some(every),
                    idle_reclaim,
                };
                assert_eq!(said, wanted, "{start:?} {asked:?}");
            }
        }
    }
}

#[test]
fn a_guest_that_cannot_is_told_nothing_and_an_ask_of_it_is_refused() {
    for (guest, why) in [
        (guest(GuestOs::Linux, 6), "wire 1.6"),
        (guest(GuestOs::Windows, 7), "windows"),
        (guest(GuestOs::Macos, 7), "macos"),
    ] {
        for start in [RunStart::Boot, RunStart::Restore] {
            let said = GuestSettings::of_start(start, &guest, 10, None).unwrap();
            assert_eq!(said, GuestSettings::default());
            let refused = GuestSettings::of_start(start, &guest, 10, Some(ask())).unwrap_err();
            assert!(matches!(refused, EngineError::Unsupported { .. }));
            assert!(refused.to_string().contains(why), "{refused}");
        }
    }
}

#[test]
fn a_take_says_its_ask_alone() {
    let said = GuestSettings::of_take(ask());
    assert_eq!(said.trim_free_lists_secs, None);
    assert_eq!(said.idle_reclaim, Some(ASKED));
}
