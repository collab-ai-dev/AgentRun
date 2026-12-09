use super::*;

#[test]
fn a_missing_binary_is_a_host_error() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let missing = dir.path().join("no-such-binary");
    assert!(memory_runs(&missing, dir.path(), runtime.handle()).is_err());
}

#[test]
fn the_o_direct_bit_is_the_architectures() {
    #[cfg(target_arch = "aarch64")]
    assert_eq!(O_DIRECT_FLAG, 0o200000);
    #[cfg(not(target_arch = "aarch64"))]
    assert_eq!(O_DIRECT_FLAG, 0o40000);
}

#[test]
fn descriptors_of_another_path_have_no_flags() {
    let dir = tempfile::tempdir().unwrap();
    assert!(descriptor_flags(std::process::id(), &dir.path().join("none")).is_empty());
}

#[test]
fn a_kept_memory_device_answer_is_read_back_for_its_key() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("kept").join("memory-device.json");
    assert!(kept_answer(&file, "k1").is_none());
    let kept = KeptProof {
        key: "k1".into(),
        proved: true,
        found: "a snapshot loads".into(),
    };
    keep_answer(&file, &kept).unwrap();
    assert_eq!(kept_answer(&file, "k1"), Some(kept));
    // Another binary or kernel asks the proof again.
    assert!(kept_answer(&file, "k2").is_none());
}

#[test]
fn the_proof_key_follows_the_binary_and_the_kernel() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("firecracker");
    let kernel = dir.path().join("Image");
    fs::write(&binary, b"one").unwrap();
    fs::write(&kernel, b"kernel").unwrap();
    let first = proof_key(&binary, &kernel).unwrap();
    assert_eq!(proof_key(&binary, &kernel).unwrap(), first);
    fs::write(&binary, b"another binary").unwrap();
    assert_ne!(proof_key(&binary, &kernel).unwrap(), first);
    assert!(proof_key(&dir.path().join("missing"), &kernel).is_err());
}

#[test]
fn a_memory_device_proof_without_its_binary_fails() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let why = memory_device(
        &dir.path().join("no-such-binary"),
        &dir.path().join("no-such-kernel"),
        &dir.path().join("work"),
        runtime.handle(),
    )
    .unwrap_err();
    assert!(why.contains("did not start"), "{why}");
}

#[test]
fn the_hotplug_guest_keeps_a_process_alive_on_the_tools_root() {
    let line = hotplug_boot_args();
    // The root is named before the init's own arguments, which follow `--`.
    let (kernel, init) = line.split_once(" -- ").unwrap();
    assert!(kernel.contains("root=/dev/vda ro"), "{kernel}");
    assert!(kernel.contains("rootfstype=erofs"), "{kernel}");
    assert!(
        kernel.contains("memhp_default_state=online_movable"),
        "{kernel}"
    );
    assert!(kernel.contains("init=/agentrun/bin/sh"), "{kernel}");
    assert!(init.starts_with("-c \"") && init.ends_with('"'), "{init}");
    // The keyboard probe would hold the boot idle where a proof times its harvests.
    assert!(kernel.starts_with(PROBE_BOOT_ARGS), "{kernel}");
    assert!(
        PROBE_BOOT_ARGS.contains("i8042.dumbkbd"),
        "{PROBE_BOOT_ARGS}"
    );
}

#[test]
fn a_hotplug_step_is_judged_by_the_plugged_size() {
    assert_eq!(
        hotplug_verdict(Some(128), Some(0)),
        (
            true,
            true,
            "one 128 MiB step plugged and unplugged".to_owned()
        )
    );
    let (grow, shrink, why) = hotplug_verdict(Some(128), Some(64));
    assert!(grow && !shrink, "{why}");
    let (grow, shrink, why) = hotplug_verdict(Some(0), None);
    assert!(!grow && !shrink, "{why}");
}

#[test]
fn a_hotplug_proof_without_its_binary_fails() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let answer = memory_hotplug(
        &dir.path().join("no-such-binary"),
        &dir.path().join("no-such-kernel"),
        &dir.path().join("no-such-tools"),
        &dir.path().join("work"),
        runtime.handle(),
    );
    assert!(!answer.grow && !answer.shrink);
    assert!(answer.found.contains("did not start"), "{}", answer.found);
}
