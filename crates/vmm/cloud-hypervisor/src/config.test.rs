use std::path::Path;

use agentrun_vmm_driver::jail::account::AccountConfig;
use agentrun_vmm_driver::jail::cgroup::CgroupTree;
use agentrun_vmm_ir::{KvmAbiClass, OwnerKey};

use super::*;
use crate::features::{BUILD_FEATURES, REQUIRED_FEATURES};

pub(crate) fn sample() -> CloudHypervisorConfig {
    CloudHypervisorConfig::new(
        "/srv/sys",
        "/opt/ch",
        BinaryVersion {
            line: 55,
            build: "55.0.0".into(),
            features: BUILD_FEATURES
                .iter()
                .chain(REQUIRED_FEATURES.iter())
                .map(|f| f.to_string())
                .collect(),
        },
        OwnerKey::from_bytes([1; 32]),
        KvmAbiClass::Linux {
            major: 6,
            minor: 8,
            pvm: false,
        },
        CgroupTree::new(Path::new("/sys/fs/cgroup"), "n", Path::new("/srv/sys")),
        AccountConfig {
            base: 1_879_048_192,
            group_gid: 900,
            kvm_gid: 901,
            core_dumps: true,
        },
    )
}

#[test]
fn the_defaults_check() {
    let config = sample();
    config.check().unwrap();
    assert_eq!(config.optimal_io_bytes(), 512 * 1024);
    assert_eq!(config.disk_queues, 4);
    assert_eq!(config.timeouts.api_ready, DEFAULT_API_READY);
}

#[test]
fn bad_settings_are_refused() {
    let mut config = sample();
    config.kvm_abi = KvmAbiClass::Linux {
        major: 6,
        minor: 12,
        pvm: true,
    };
    let error = config.check().unwrap_err();
    assert!(error.to_string().contains("host.virt"));
    let mut config = sample();
    config.disk_queues = 32;
    assert!(config.check().is_err());
    let mut config = sample();
    config.guest_disk_read_ahead_kib = 100;
    assert!(config.check().is_err());
    let mut config = sample();
    config.guest_disk_read_ahead_kib = 132;
    assert!(config.check().is_err());
    let mut config = sample();
    config.desktop = Some(DesktopSettings {
        framebuffer_bytes: 3 << 20,
        display_dir: "/d".into(),
    });
    assert!(config.check().is_err());
    let mut config = sample();
    config.kvm_abi = KvmAbiClass::None;
    assert!(config.check().is_err());
}

#[test]
fn each_settings_draw_a_start_of_their_own_and_keep_the_ready_leaves() {
    let (first, second) = (sample(), sample());
    assert_ne!(first.backend_start, 0);
    assert_ne!(
        first.backend_start, second.backend_start,
        "no two starts name their VMMs alike"
    );
    assert_eq!(first.ready_leaves, DEFAULT_READY_LEAVES);
}
