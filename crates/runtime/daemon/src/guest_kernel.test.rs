use agentrun_node_config::{GuestOs, NodeConfiguration};

use super::{ANDROID_OPTIONS, PVM_OPTIONS, refusal};
use crate::backend::BackendKind::{CloudHypervisor, Firecracker, Simulated};

/// A node of `os` guests whose kernel is a link to a file with the configuration `config`.
fn node(dir: &std::path::Path, os: GuestOs, config: Option<&str>) -> NodeConfiguration {
    let kernel = dir.join("vmlinux-6.12-recipe");
    std::fs::write(&kernel, b"kernel").unwrap();
    let beside = dir.join("vmlinux-6.12-recipe.config");
    match config {
        Some(text) => std::fs::write(beside, text).unwrap(),
        None => drop(std::fs::remove_file(beside)),
    }
    let link = dir.join("vmlinux");
    if !link.exists() {
        std::os::unix::fs::symlink(&kernel, &link).unwrap();
    }
    let mut configuration = NodeConfiguration::default();
    configuration.vmm.firecracker.kernel = Some(link);
    configuration.vmm.firecracker.runtime.platform.os = os;
    configuration
}

#[test]
fn a_pvm_node_starts_only_with_a_kernel_built_for_pvm() {
    let dir = tempfile::tempdir().unwrap();
    let both = format!(
        "CONFIG_KVM_GUEST=y\n{}\n{}  \n",
        PVM_OPTIONS[0], PVM_OPTIONS[1]
    );
    let one = format!("# CONFIG_PVM_GUEST is not set\n{}\n", PVM_OPTIONS[1]);
    let judged = |config: Option<&str>, pvm| {
        refusal(Firecracker, &node(dir.path(), GuestOs::Linux, config), pvm)
    };
    assert_eq!(judged(Some(&both), true), None);
    let lacking = judged(Some(&one), true).unwrap();
    assert!(
        lacking.contains("lacks CONFIG_PVM_GUEST=y; build"),
        "{lacking}"
    );
    assert!(lacking.contains("--recipe pvm-x86_64"), "{lacking}");
    let neither = judged(Some("CONFIG_X86_PIE=m\n"), true).unwrap();
    assert!(
        neither.contains("CONFIG_PVM_GUEST=y, CONFIG_X86_PIE=y"),
        "{neither}"
    );
    // The configuration lies beside the file that the link names.
    let missing = judged(None, true).unwrap();
    assert!(missing.contains("vmlinux-6.12-recipe.config"), "{missing}");
    // A hardware node boots a kernel of either kind.
    assert_eq!(judged(None, false), None);
}

#[test]
fn an_android_node_needs_its_kernel_and_no_pvm_host() {
    let dir = tempfile::tempdir().unwrap();
    let config = ANDROID_OPTIONS.join("\n");
    let android = node(dir.path(), GuestOs::Android, Some(&config));
    assert_eq!(refusal(Firecracker, &android, false), None);
    let on_pvm = refusal(Firecracker, &android, true).unwrap();
    assert!(on_pvm.contains("cannot run on a PVM host"), "{on_pvm}");
    let linux_kernel = node(dir.path(), GuestOs::Android, Some("CONFIG_PSI=y\n"));
    let lacking = refusal(Firecracker, &linux_kernel, false).unwrap();
    assert!(
        lacking.contains("CONFIG_MEMFD_ASHMEM_COMPAT=y"),
        "{lacking}"
    );
    let mut none = android;
    none.vmm.firecracker.kernel = None;
    assert!(refusal(Firecracker, &none, false).is_some());
}

#[test]
fn a_node_that_names_no_kernel_boots_its_releases_kernels() {
    let bare = NodeConfiguration::default();
    for pvm in [false, true] {
        for kind in [Firecracker, CloudHypervisor, Simulated] {
            assert_eq!(refusal(kind, &bare, pvm), None, "{kind:?}");
        }
    }
}
