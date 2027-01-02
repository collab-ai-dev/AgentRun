use agentrun_capability::{
    CapabilityFamily, HostCapabilities, HostCapability, ProbeOutcome, Prober, Process, Setting,
};
use agentrun_ublk_sys::abi::{
    UBLK_F_CMD_IOCTL_ENCODE, UBLK_F_NO_AUTO_PART_SCAN, UBLK_F_UPDATE_SIZE, UBLK_F_USER_COPY,
    UBLK_F_USER_RECOVERY, UBLK_F_USER_RECOVERY_REISSUE,
};

use super::*;

struct Present;

impl Prober for Present {
    fn probe(&self, _: HostCapability) -> ProbeOutcome {
        ProbeOutcome::present("found")
    }
}

fn host(update_size: Setting) -> HostCapabilities {
    // A family decides each capability once: each host gets its own.
    let family = CapabilityFamily::new();
    HostCapabilities::decide(
        Process::Remote,
        &[
            (HostCapability::UblkWorkerRecovery, Some(Setting::Auto)),
            (HostCapability::UblkUserCopy, Some(Setting::Auto)),
            (HostCapability::UblkUpdateSize, Some(update_size)),
            (HostCapability::Cachestat, Some(Setting::Auto)),
        ],
        &Present,
        &family,
    )
    .unwrap()
}

const WORD: u64 = UBLK_F_USER_RECOVERY
    | UBLK_F_USER_RECOVERY_REISSUE
    | UBLK_F_USER_COPY
    | UBLK_F_CMD_IOCTL_ENCODE
    | UBLK_F_UPDATE_SIZE;

#[test]
fn decisions_over_the_feature_word() {
    let caps = DeviceCapabilities::from_host(&host(Setting::Auto), WORD);
    assert!(caps.worker_recovery);
    assert!(caps.user_copy);
    assert!(caps.update_size);
    assert!(caps.cachestat);
    assert!(caps.starts_ahead());
    assert!(caps.keeps_disks());
    assert!(caps.check_serves().is_ok());
    assert_eq!(
        caps.add_flags(),
        UBLK_F_USER_RECOVERY
            | UBLK_F_USER_RECOVERY_REISSUE
            | UBLK_F_USER_COPY
            | UBLK_F_CMD_IOCTL_ENCODE
    );
    assert!(caps.clears_admin_to_arm());
}

#[test]
fn a_word_without_reissue_has_no_recovery() {
    let caps = DeviceCapabilities::from_host(
        &host(Setting::Auto),
        UBLK_F_USER_RECOVERY | UBLK_F_USER_COPY,
    );
    assert!(!caps.worker_recovery);
    assert_eq!(caps.add_flags() & UBLK_F_USER_RECOVERY, 0);
}

#[test]
fn a_setting_off_wins_over_the_word() {
    let caps = DeviceCapabilities::from_host(&host(Setting::Off), WORD);
    assert!(!caps.update_size);
    assert!(!caps.starts_ahead());
}

#[test]
fn no_partition_scan_where_offered() {
    let caps = DeviceCapabilities::from_host(&host(Setting::Auto), WORD | UBLK_F_NO_AUTO_PART_SCAN);
    assert!(caps.no_auto_part_scan());
    assert!(!caps.clears_admin_to_arm());
    assert_ne!(caps.add_flags() & UBLK_F_NO_AUTO_PART_SCAN, 0);
}

#[test]
fn queues_need_user_copy() {
    let caps = DeviceCapabilities::from_host(&host(Setting::Auto), UBLK_F_USER_RECOVERY);
    assert!(caps.check_serves().is_err());
}

#[test]
fn a_device_adds_alike_where_its_compared_bits_are_the_process_s_own() {
    let caps = DeviceCapabilities::from_host(&host(Setting::Auto), WORD);
    let own = caps.add_flags();
    assert!(caps.adds_alike(own));
    // A bit the process does not compare (the kernel's own) changes nothing.
    assert!(caps.adds_alike(own | UBLK_F_UPDATE_SIZE));
    assert!(!caps.adds_alike(own & !UBLK_F_USER_COPY));
    assert!(!caps.adds_alike(own & !UBLK_F_USER_RECOVERY_REISSUE));
}

#[test]
fn only_a_missing_driver_is_told_as_one() {
    // No control file; a file with no driver behind it; a file that takes no command.
    for errno in [2, 6, 19, 95] {
        assert!(says_no_driver(errno), "{errno}");
    }
    // Permission, and a process or a system out of descriptors or memory: devices may be there.
    for errno in [1, 5, 11, 12, 13, 22, 23, 24] {
        assert!(!says_no_driver(errno), "{errno}");
    }
}
