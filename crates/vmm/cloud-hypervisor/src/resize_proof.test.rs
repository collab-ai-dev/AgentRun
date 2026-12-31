use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::api::model::VmState;

use super::*;

fn info(actual: Option<u64>) -> VmInfo {
    VmInfo {
        state: VmState::Running,
        memory_actual_size: actual,
        config: None,
        device_tree: None,
    }
}

#[test]
fn a_step_plugged_and_unplugged_proves_both() {
    let answer = memory_verdict(Some(128), Some(0), false);
    assert_eq!(
        answer,
        MemoryAnswer {
            grow: true,
            shrink: true,
            found: "one 128 MiB step plugged and unplugged".to_owned(),
            is_final: true,
        }
    );
    assert_eq!(answer.hint(), None);
    // A VMM that exited after the shrink was proved proved it.
    let late_exit = memory_verdict(Some(128), Some(0), true);
    assert!(late_exit.grow && late_exit.shrink && late_exit.is_final);
}

#[test]
fn a_step_that_stays_plugged_proves_the_grow_alone() {
    let answer = memory_verdict(Some(128), Some(64), false);
    assert!(
        answer.grow && !answer.shrink && !answer.is_final,
        "{answer:?}"
    );
    // Not one block given back is the guest kernel's answer.
    let whole = memory_verdict(Some(128), Some(128), false);
    assert!(whole.grow && !whole.shrink && whole.is_final, "{whole:?}");
    assert_eq!(
        answer.found,
        "one 128 MiB step plugged; 64 MiB stayed plugged 5 s after the unplug was asked"
    );
    let hint = answer.hint().unwrap();
    assert!(hint.contains("CONFIG_MEMORY_HOTREMOVE"), "{hint}");
    // No size read after the unplug was asked.
    let unread = memory_verdict(Some(128), None, false);
    assert!(unread.grow && !unread.shrink);
    assert!(
        unread.found.contains("unknown MiB stayed plugged"),
        "{}",
        unread.found
    );
}

#[test]
fn a_step_never_plugged_proves_neither() {
    let answer = memory_verdict(Some(0), None, false);
    assert!(!answer.grow && !answer.shrink, "{answer:?}");
    // Nobody knows whether the guest booted within the bound: the next start asks again.
    assert!(!answer.is_final);
    assert_eq!(
        answer.found,
        "0 MiB of a 128 MiB step plugged within 15 s of the boot"
    );
    let hint = answer.hint().unwrap();
    assert!(hint.contains("CONFIG_VIRTIO_MEM"), "{hint}");
    let partial = memory_verdict(Some(64), None, false);
    assert!(!partial.grow && !partial.shrink && !partial.is_final);
    let unread = memory_verdict(None, None, false);
    assert_eq!(
        unread.found,
        "unknown MiB of a 128 MiB step plugged within 15 s of the boot"
    );
}

#[test]
fn what_a_vmm_that_exited_did_not_prove_is_not_kept() {
    let never = memory_verdict(Some(0), None, true);
    assert!(!never.grow && !never.is_final, "{never:?}");
    assert!(
        never.found.ends_with("; the proof's VMM exited"),
        "{}",
        never.found
    );
    let grown = memory_verdict(Some(128), Some(128), true);
    assert!(grown.grow && !grown.shrink && !grown.is_final, "{grown:?}");
    // A failure before the guest answered is never kept.
    let failed = MemoryAnswer::failed("vm.boot: refused");
    assert!(!failed.grow && !failed.shrink && !failed.is_final);
    assert_eq!(failed.found, "vm.boot: refused");
}

#[test]
fn the_plugged_size_is_what_the_guest_holds_above_its_boot_memory() {
    assert_eq!(plugged_mib(&info(Some(256 << 20))), Some(128));
    assert_eq!(plugged_mib(&info(Some(128 << 20))), Some(0));
    assert_eq!(plugged_mib(&info(Some(192 << 20))), Some(64));
    // Below its boot memory (never, with no balloon) it holds nothing plugged.
    assert_eq!(plugged_mib(&info(Some(64 << 20))), Some(0));
    assert_eq!(plugged_mib(&info(None)), None);
}

#[test]
fn the_proof_vm_has_one_vcpu_one_step_of_region_and_no_disk() {
    let config = proof_vm_config(
        Path::new("/srv/kernel/vmlinux"),
        PathBuf::from("/srv/sys/vms/x/vmm/vsock.sock"),
        Some(39),
    );
    assert_eq!(config.cpus.boot_vcpus, 1);
    assert_eq!(config.cpus.max_vcpus, 1);
    assert_eq!(config.cpus.max_phys_bits, Some(39));
    assert_eq!(config.cpus.profile, None);
    assert_eq!(config.memory.size, 128 << 20);
    assert_eq!(config.memory.hotplug_method, Some(HotplugMethod::VirtioMem));
    assert_eq!(config.memory.hotplug_size, Some(128 << 20));
    assert_eq!(config.memory.hotplugged_size, None);
    assert!(config.disks.is_empty() && config.pmem.is_empty() && config.fs.is_empty());
    assert_eq!(config.balloon, None);
    assert_eq!(
        config.payload.kernel.as_deref(),
        Some(Path::new("/srv/kernel/vmlinux"))
    );
    let cmdline = config.payload.cmdline.clone().unwrap();
    assert!(
        cmdline.starts_with("console=off panic=0 i8042.dumbkbd "),
        "{cmdline}"
    );
    assert!(cmdline.contains("root=/dev/vda rootwait"), "{cmdline}");
    assert!(
        cmdline.contains("memhp_default_state=online_movable"),
        "{cmdline}"
    );
    assert_eq!(config.serial.mode, ConsoleMode::Null);
    assert_eq!(config.console.mode, ConsoleMode::Off);
    assert_eq!(config.vsock.cid, GUEST_CID);
    assert_eq!(
        config.vsock.socket,
        Path::new("/srv/sys/vms/x/vmm/vsock.sock")
    );
    assert_eq!(config.rng.src, Path::new(RNG_SOURCE));
    let body = serde_json::to_value(&config).unwrap();
    assert!(body.get("disks").is_none(), "{body}");
    assert_eq!(body["memory"]["hotplug_method"], "VirtioMem");
}

#[test]
fn a_poll_answers_once_the_size_is_reached() {
    let reads = Cell::new(0u64);
    let plugged = || {
        let read = reads.get();
        reads.set(read + 1);
        // The first read fails; then the guest plugs 64 MiB a read.
        (read > 0).then(|| (read - 1) * 64)
    };
    let found = poll_plugged(
        &plugged,
        |mib| mib >= 128,
        Instant::now() + Duration::from_secs(5),
        &|| false,
    );
    assert_eq!(found, Some(128));
    assert_eq!(reads.get(), 4);

    let found = poll_plugged(
        &|| Some(0),
        |mib| mib == 0,
        Instant::now() + Duration::from_secs(5),
        &|| false,
    );
    assert_eq!(found, Some(0));
}

#[test]
fn a_poll_stops_at_its_deadline_or_the_vmms_exit_with_the_last_size() {
    let started = Instant::now();
    let found = poll_plugged(
        &|| Some(64),
        |mib| mib == 0,
        started + Duration::from_millis(30),
        &|| false,
    );
    assert_eq!(found, Some(64));
    assert!(started.elapsed() >= Duration::from_millis(30));

    let reads = Cell::new(0u32);
    let plugged = || {
        reads.set(reads.get() + 1);
        None
    };
    let found = poll_plugged(
        &plugged,
        |_| true,
        Instant::now() + Duration::from_secs(5),
        &|| true,
    );
    assert_eq!(found, None);
    assert_eq!(reads.get(), 1);
}

#[test]
fn a_leaf_that_takes_a_threaded_child_proves_the_threaded_cpu_controller() {
    let dir = tempfile::tempdir().unwrap();
    let tree = CgroupTree::new(dir.path(), "n1", Path::new("/sys"));
    fs::create_dir_all(tree.vms()).unwrap();
    assert_eq!(threaded_cpu(&tree), Ok(()));
    let scratch = tree.vms().join(SCRATCH_LEAF);
    assert_eq!(
        fs::read_to_string(scratch.join("cgroup.subtree_control")).unwrap(),
        "+cpu"
    );
    // A tree with no `vms/` group takes no leaf.
    let tree_without_vms = CgroupTree::new(&dir.path().join("none"), "n1", Path::new("/sys"));
    let why = threaded_cpu(&tree_without_vms).unwrap_err();
    assert!(why.contains(SCRATCH_LEAF), "{why}");
}
