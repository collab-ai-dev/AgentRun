use std::path::{Path, PathBuf};

use agentrun_capability::{GuestState, HostCapability, ProbeOutcome, Prober};
use agentrun_node_config::{
    BootSettings, FirmwareSettings, GuestOs, NodeConfiguration, SectorSettings, VmShapeSettings,
};
use agentrun_vmm_cloud_hypervisor::features::DESKTOP_FEATURES;
use sha2::Digest as _;

use super::lines_on;
use crate::testkit::fake_binary;

/// A host whose KVM scales a guest's TSC, or does not.
struct Kvm {
    scales: bool,
}

impl Prober for Kvm {
    fn probe(&self, capability: HostCapability) -> ProbeOutcome {
        assert_eq!(capability, HostCapability::KvmTscControl);
        if self.scales {
            ProbeOutcome::present("KVM_CAP_TSC_CONTROL")
        } else {
            ProbeOutcome::absent("no KVM_CAP_TSC_CONTROL")
        }
    }
}

const FIRMWARE: &[u8] = b"a build of the firmware";

/// A VMM binary that lists every desktop feature but `without`.
fn binary(dir: &Path, without: Option<&str>) -> PathBuf {
    let listed: Vec<String> = DESKTOP_FEATURES
        .iter()
        .filter(|feature| Some(**feature) != without)
        .map(|feature| format!("\"{feature}\""))
        .collect();
    fake_binary(
        dir,
        &format!("cloud-hypervisor-{}", without.unwrap_or("whole")),
        &format!(
            "echo 'cloud-hypervisor v55.0.0'\necho 'Enabled features: [{}]'",
            listed.join(", ")
        ),
    )
}

/// A node of `os` guests with everything they need, under `dir`.
fn node(dir: &Path, os: GuestOs) -> NodeConfiguration {
    use std::os::unix::fs::PermissionsExt as _;
    let firmware = dir.join("CLOUDHV.fd");
    if !firmware.exists() {
        std::fs::write(&firmware, FIRMWARE).unwrap();
        std::fs::set_permissions(&firmware, std::fs::Permissions::from_mode(0o444)).unwrap();
    }
    let mut configuration = NodeConfiguration::default();
    configuration.vmm.backend = Some(agentrun_node_config::Backend::CloudHv);
    configuration.node.run_dir = dir.join("run");
    configuration.machine.default_vcpus = 4;
    configuration.machine.default_mem_mib = 8_192;
    let settings = &mut configuration.vmm.cloud_hv;
    settings.binary = Some(binary(dir, None));
    settings.firmware = Some(firmware);
    settings.runtime.platform.os = os;
    settings.runtime.platform.architecture = Some("x86_64".into());
    settings.runtime.boot = BootSettings {
        kind: "uefi".into(),
        firmware: Some(FirmwareSettings {
            sha256: hex::encode(sha2::Sha256::digest(FIRMWARE)),
            size_bytes: FIRMWARE.len() as u64,
        }),
        firmware_state: None,
        disk: Some(SectorSettings {
            logical_sector_bytes: 512,
            physical_sector_bytes: 512,
        }),
        vm_shape: (os == GuestOs::Macos).then_some(VmShapeSettings {
            vcpus: 4,
            memory_mib: 8_192,
        }),
    };
    configuration
}

/// The state of each line of `configuration`, by name, on a host that `scales` the TSC and keeps
/// the run directory in memory where `in_memory`.
fn states(
    configuration: &NodeConfiguration,
    scales: bool,
    in_memory: bool,
) -> Vec<(&'static str, GuestState)> {
    lines_on(configuration, &Kvm { scales }, &|_| Some(in_memory))
        .into_iter()
        .map(|line| (line.what, line.state))
        .collect()
}

#[test]
fn each_line_of_a_macos_node_fails_alone() {
    use GuestState::{NotApplicable, Passed, Refused, Warned};
    let dir = tempfile::tempdir().unwrap();
    let whole = node(dir.path(), GuestOs::Macos);
    let right = vec![
        ("runtime", Passed),
        ("firmware", Passed),
        ("agent disk", NotApplicable),
        ("guest kernel", NotApplicable),
        ("TSC scaling", Passed),
        ("machine default", Passed),
        ("desktop devices", Passed),
        ("display directory", Passed),
    ];
    assert_eq!(states(&whole, true, true), right);
    let but = |what: &str, state| -> Vec<(&'static str, GuestState)> {
        right
            .iter()
            .map(|&(name, was)| (name, if name == what { state } else { was }))
            .collect()
    };
    assert_eq!(states(&whole, false, true), but("TSC scaling", Refused));
    assert_eq!(
        states(&whole, true, false),
        but("display directory", Warned)
    );
    let broken = |change: &dyn Fn(&mut NodeConfiguration)| {
        let mut configuration = whole.clone();
        change(&mut configuration);
        states(&configuration, true, true)
    };
    let other_firmware = |configuration: &mut NodeConfiguration| {
        let firmware = &mut configuration.vmm.cloud_hv.runtime.boot.firmware;
        firmware.as_mut().unwrap().sha256 = "1".repeat(64);
    };
    assert_eq!(broken(&other_firmware), but("firmware", Refused));
    assert_eq!(
        broken(&|configuration| configuration.machine.default_vcpus = 2),
        but("machine default", Refused)
    );
    assert_eq!(
        broken(&|configuration| {
            configuration.vmm.tools_drive = Some(dir.path().join("no-such.img"));
        }),
        but("agent disk", Refused)
    );
    for feature in DESKTOP_FEATURES {
        let mut configuration = whole.clone();
        configuration.vmm.cloud_hv.binary = Some(binary(dir.path(), Some(feature)));
        assert_eq!(
            states(&configuration, true, true),
            but("desktop devices", Refused)
        );
        let lines = lines_on(&configuration, &Kvm { scales: true }, &|_| Some(true));
        assert!(
            lines.iter().any(|line| line.found.contains(feature)),
            "{lines:?}"
        );
    }
}

#[test]
fn a_windows_node_needs_no_desktop_and_a_kernel_node_has_no_such_line() {
    let dir = tempfile::tempdir().unwrap();
    let windows = node(dir.path(), GuestOs::Windows);
    let names: Vec<_> = states(&windows, false, false)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["runtime", "firmware", "agent disk", "guest kernel"]);
    assert!(states(&NodeConfiguration::default(), true, true).is_empty());
}

#[test]
fn a_display_directory_not_made_yet_is_judged_by_where_it_will_be() {
    let dir = tempfile::tempdir().unwrap();
    let configuration = node(dir.path(), GuestOs::Macos);
    let asked = parking_lot::Mutex::new(Vec::new());
    lines_on(&configuration, &Kvm { scales: true }, &|path| {
        asked.lock().push(path.to_path_buf());
        None
    });
    assert_eq!(*asked.lock(), [dir.path().to_path_buf()]);
}
