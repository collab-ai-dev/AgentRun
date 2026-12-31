use std::fs::{self, File};
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;

use serde_json::json;

use super::*;

fn disk(id: &str, path: &str, image_type: ImageType) -> DiskConfig {
    DiskConfig {
        id: id.into(),
        path: path.into(),
        readonly: image_type == ImageType::Raw,
        direct: false,
        num_queues: 1,
        queue_size: 128,
        image_type,
        backing_files: image_type == ImageType::LocalCow,
        sparse: image_type == ImageType::LocalCow,
        guest_block_size: 4096,
        guest_optimal_io_size: Some(524_288),
        no_guest_flush: false,
        rate_limiter_config: None,
    }
}

fn rewrite() -> ConfigRewrite {
    ConfigRewrite {
        vsock_socket: "/new/vmm/vsock.sock".into(),
        desktop: None,
        cpu_profile: None,
        pmem: Vec::new(),
        disks: vec![
            disk("d0", "/new/tools.erofs", ImageType::Raw),
            DiskConfig {
                rate_limiter_config: Some(RateLimiterConfig {
                    bandwidth: Some(crate::api::model::TokenBucket {
                        size: 10,
                        refill_time: 1000,
                    }),
                    ops: None,
                }),
                ..disk("d1", "/new/drive-1", ImageType::LocalCow)
            },
        ],
        nics: vec![NicRewrite {
            id: "net0".into(),
            limiter: RateLimiterConfig::default(),
            queues: 1,
        }],
    }
}

fn saved() -> Value {
    json!({
        "cpus": {"boot_vcpus": 2},
        "vsock": {"cid": 3, "socket": "/old/vmm/vsock.sock"},
        "fs": [{"tag": "work", "socket": "/old/fs.sock"}],
        "disks": [
            {"id": "d0", "path": "/old/tools.erofs", "image_type": "Raw"},
            {"id": "d1", "path": "/old/drive-1", "image_type": "LocalCow", "direct": false,
             "rate_limiter_config": {"ops": {"size": 1, "refill_time": 1}}}
        ],
        "net": [{"id": "net0", "tap": "tap0", "rate_limiter_config": {"ops": {"size": 1, "refill_time": 1}}}]
    })
}

#[test]
fn the_configuration_is_rewritten_for_this_vm() {
    let mut config = saved();
    rewrite().apply(&mut config).unwrap();
    assert_eq!(config["fs"], json!([]));
    assert_eq!(config["vsock"]["socket"], "/new/vmm/vsock.sock");
    assert_eq!(config["disks"][0]["path"], "/new/tools.erofs");
    assert_eq!(config["disks"][1]["path"], "/new/drive-1");
    assert_eq!(config["disks"][1]["backing_files"], true);
    assert_eq!(
        config["disks"][1]["rate_limiter_config"],
        json!({"bandwidth": {"size": 10, "refill_time": 1000}})
    );
    assert!(config["disks"][0].get("rate_limiter_config").is_none());
    assert!(config["net"][0].get("tap").is_none());
    assert_eq!(config["net"][0]["fds"], json!([-1]));
    assert!(config["net"][0].get("rate_limiter_config").is_none());
    assert_eq!(config["net"][0]["tx_rate_limit_only"], false);
    // A saved descriptor is replaced by the placeholder of the one this restore lends.
    let mut lent = saved();
    lent["net"][0]["fds"] = json!([41]);
    rewrite().apply(&mut lent).unwrap();
    assert_eq!(lent["net"][0]["fds"], json!([-1]));
}

#[test]
fn a_disagreement_refuses_the_rewrite() {
    let mut profiled = saved();
    profiled["cpus"]["profile"] = json!({"File": "/old/profile.json"});
    assert!(rewrite().apply(&mut profiled).is_err());
    // The host's own profile, which the VMM saves where none applied, is no profile.
    let mut host = saved();
    host["cpus"]["profile"] = json!("Host");
    rewrite().apply(&mut host).unwrap();
    assert_eq!(host["cpus"]["profile"], json!("Host"));
    let mut moved = saved();
    moved["cpus"]["profile"] = json!({"File": "/old/profile.json"});
    let mut with_profile = rewrite();
    with_profile.cpu_profile = Some("/p/x.json".into());
    with_profile.apply(&mut moved).unwrap();
    assert_eq!(moved["cpus"]["profile"], json!({"File": "/p/x.json"}));
    let mut host = saved();
    host["cpus"]["profile"] = json!("Host");
    assert!(with_profile.apply(&mut host).is_err());
    let mut with_profile = rewrite();
    with_profile.cpu_profile = Some("/p/x.json".into());
    assert!(with_profile.apply(&mut saved()).is_err());
    // A profile of any other shape is neither: refused whichever profile this node applies,
    // never counted as a file to replace.
    for shape in [
        json!("Other"),
        json!({"Tsc": "/old/profile.json"}),
        json!({"File": 7}),
        json!({"File": "/a", "Extra": 1}),
        json!(["/old/profile.json"]),
    ] {
        for node in [rewrite(), with_profile.clone()] {
            let mut odd = saved();
            odd["cpus"]["profile"] = shape.clone();
            assert!(node.apply(&mut odd).is_err(), "{shape}");
        }
    }
    let mut engine = saved();
    engine["disks"][1]["image_type"] = json!("Raw");
    assert!(rewrite().apply(&mut engine).is_err());
    // A guest that nobody can reach.
    for vsock in [None, Some(Value::Null)] {
        let mut unreachable = saved();
        let root = unreachable.as_object_mut().unwrap();
        root.remove("vsock").unwrap();
        root.extend(vsock.map(|vsock| ("vsock".to_string(), vsock)));
        let refused = rewrite().apply(&mut unreachable).unwrap_err().to_string();
        assert!(refused.contains("no vsock device"), "{refused}");
    }
    let mut fewer = saved();
    fewer["disks"].as_array_mut().unwrap().pop();
    assert!(rewrite().apply(&mut fewer).is_err());
    let mut other = saved();
    other["disks"][1]["id"] = json!("d9");
    assert!(rewrite().apply(&mut other).is_err());
}

const LOWER_BYTES: u64 = 10_485_760;

/// The checkpoint of a macOS guest: a display, and its pointers as the VMM saves them.
fn saved_desktop() -> Value {
    let mut config = saved();
    config["display"] = json!({"id": "display0", "path": "/old/a.fb", "size": 8_388_608});
    config["input"] = json!([
        {"id": "pointer0", "kind": "Tablet", "socket": "/old/vmm/tablet.sock"},
        {"id": "pointer1", "kind": "Mouse", "socket": "/old/vmm/mouse.sock"},
    ]);
    config
}

fn with_desktop() -> ConfigRewrite {
    ConfigRewrite {
        desktop: Some(DesktopDevices {
            framebuffer: "/new/b.fb".into(),
            framebuffer_bytes: 8 << 20,
            vmm_dir: "/new/vmm".into(),
        }),
        ..rewrite()
    }
}

#[test]
fn a_restored_desktop_has_this_vm_s_framebuffer_and_each_pointer_its_own_socket() {
    let mut config = saved_desktop();
    with_desktop().apply(&mut config).unwrap();
    assert_eq!(config["display"]["path"], "/new/b.fb");
    assert_eq!(config["display"]["size"], 8_388_608);
    assert_eq!(config["input"][0]["kind"], "Tablet");
    assert_eq!(config["input"][0]["socket"], "/new/vmm/tablet.sock");
    assert_eq!(config["input"][1]["kind"], "Mouse");
    assert_eq!(config["input"][1]["socket"], "/new/vmm/mouse.sock");
}

#[test]
fn a_checkpoint_and_a_vm_that_disagree_on_the_desktop_refuse() {
    // A desktop on a node that gives the VM none would open the files of the captured VM.
    assert!(is_unsupported(
        &rewrite().apply(&mut saved_desktop()).unwrap_err()
    ));
    assert!(is_unsupported(
        &with_desktop().apply(&mut saved()).unwrap_err()
    ));
    let without_its_mouse = |config: &mut Value| {
        config["input"].as_array_mut().unwrap().pop();
    };
    let changed_about = |config: &mut Value| config["input"].as_array_mut().unwrap().reverse();
    let without_its_display = |config: &mut Value| config["display"] = Value::Null;
    let changes: [&dyn Fn(&mut Value); 3] =
        [&without_its_mouse, &changed_about, &without_its_display];
    for change in changes {
        let mut config = saved_desktop();
        change(&mut config);
        assert!(is_unsupported(
            &with_desktop().apply(&mut config).unwrap_err()
        ));
    }
    let mut pointers_alone = saved_desktop();
    pointers_alone["display"] = Value::Null;
    assert!(rewrite().apply(&mut pointers_alone).is_err());
}

fn with_pmem() -> ConfigRewrite {
    ConfigRewrite {
        pmem: vec![PmemConfig {
            id: "pmem0".into(),
            file: "/this-node/decoded/x.img".into(),
            size: LOWER_BYTES,
            discard_writes: true,
        }],
        ..rewrite()
    }
}

fn saved_with_pmem() -> Value {
    let mut config = saved();
    config["pmem"] = json!([{
        "id": "pmem0",
        "file": "/other-node/decoded/x.img",
        "size": LOWER_BYTES,
        "discard_writes": true,
        "pci_segment": 0
    }]);
    config
}

fn is_unsupported(error: &DriverError) -> bool {
    matches!(error, DriverError::Unsupported { .. })
}

#[test]
fn a_restore_points_each_pmem_device_at_this_node_s_file() {
    let mut config = saved_with_pmem();
    with_pmem().apply(&mut config).unwrap();
    assert_eq!(
        config["pmem"],
        json!([{
            "id": "pmem0",
            "file": "/this-node/decoded/x.img",
            "size": LOWER_BYTES,
            "discard_writes": true,
            "pci_segment": 0
        }])
    );
    // The drives move as before.
    assert_eq!(config["disks"][0]["path"], "/new/tools.erofs");
    // A checkpoint and a VM with no pmem device both pass, with the list absent or empty.
    for absent in [None, Some(Value::Null), Some(json!([]))] {
        let mut config = saved();
        if let Some(value) = absent.clone() {
            config["pmem"] = value;
        }
        rewrite().apply(&mut config).unwrap();
    }
}

#[test]
fn a_pmem_device_of_another_size_or_id_refuses_the_rewrite() {
    let refused = |mut config: Value, node: ConfigRewrite| {
        let error = node.apply(&mut config).unwrap_err();
        assert!(is_unsupported(&error), "{error}");
    };
    let mut size = saved_with_pmem();
    size["pmem"][0]["size"] = json!(LOWER_BYTES * 2);
    refused(size, with_pmem());
    let mut id = saved_with_pmem();
    id["pmem"][0]["id"] = json!("pmem7");
    refused(id, with_pmem());
    // A writable pmem is no lower this node moves.
    let mut writable = saved_with_pmem();
    writable["pmem"][0]["discard_writes"] = json!(false);
    refused(writable, with_pmem());
    // A count that differs from the layout.
    let mut more = saved_with_pmem();
    more["pmem"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "pmem1", "file": "/other-node/decoded/y.img", "size": LOWER_BYTES, "discard_writes": true}));
    refused(more, with_pmem());
    // A checkpoint with pmem and a VM with none, and the other way round.
    refused(saved_with_pmem(), rewrite());
    refused(saved(), with_pmem());
    let mut odd = saved_with_pmem();
    odd["pmem"] = json!({"id": "pmem0"});
    refused(odd, with_pmem());
}

#[test]
fn a_checkpoint_is_staged_by_links_and_a_second_staging_refused() {
    let dir = tempfile::tempdir().unwrap();
    let checkpoint = dir.path().join("cp");
    let delta = dir.path().join("vm");
    fs::create_dir_all(&checkpoint).unwrap();
    fs::create_dir_all(&delta).unwrap();
    fs::write(checkpoint.join(CONFIG_FILE), saved().to_string()).unwrap();
    fs::write(checkpoint.join("state.json"), b"{}").unwrap();
    fs::write(checkpoint.join(MEMORY_FILE), b"memory").unwrap();
    fs::write(checkpoint.join(SANDBOX_MANIFEST_FILE), b"{}").unwrap();
    fs::write(checkpoint.join("drive-1.img"), b"disk").unwrap();
    let staged = stage(&checkpoint, &delta, StagedMemory::Checkpoint, &rewrite()).unwrap();
    assert_eq!(staged, delta.join(RESTORE_DIR));
    let ino = |p: &Path| fs::metadata(p).unwrap().ino();
    assert_eq!(
        ino(&staged.join("state.json")),
        ino(&checkpoint.join("state.json"))
    );
    assert_eq!(
        ino(&staged.join(MEMORY_FILE)),
        ino(&checkpoint.join(MEMORY_FILE))
    );
    assert!(!staged.join(SANDBOX_MANIFEST_FILE).exists());
    assert!(!staged.join("drive-1.img").exists());
    let config: Value =
        serde_json::from_slice(&fs::read(staged.join(CONFIG_FILE)).unwrap()).unwrap();
    assert_eq!(config["vsock"]["socket"], "/new/vmm/vsock.sock");
    assert!(stage(&checkpoint, &delta, StagedMemory::Checkpoint, &rewrite()).is_err());
    unstage(&staged);
    assert!(!staged.exists());

    // Another memory file is linked in place of the checkpoint's.
    let image = dir.path().join("image");
    fs::write(&image, b"other").unwrap();
    let staged = stage(
        &checkpoint,
        &delta,
        StagedMemory::Linked(&image),
        &rewrite(),
    )
    .unwrap();
    assert_eq!(ino(&staged.join(MEMORY_FILE)), ino(&image));
    unstage(&staged);

    // A configuration the rewrite refuses leaves nothing staged.
    let mut bad = rewrite();
    bad.cpu_profile = Some("/p.json".into());
    assert!(stage(&checkpoint, &delta, StagedMemory::Checkpoint, &bad).is_err());
    assert!(!delta.join(RESTORE_DIR).exists());
}

#[test]
fn memory_runs_are_checked() {
    assert!(MemoryRuns::new(vec![[0, 4096], [8192, 4096]], 12288).is_ok());
    assert!(MemoryRuns::new(vec![[0, 0]], 10).is_err());
    assert!(MemoryRuns::new(vec![[4096, 4096], [0, 4096]], 8192).is_err());
    assert!(MemoryRuns::new(vec![[0, 8192]], 4096).is_err());
    assert!(MemoryRuns::new(vec![[u64::MAX, 2]], u64::MAX).is_err());
    let file = tempfile::tempfile().unwrap();
    file.set_len(1 << 20).unwrap();
    let runs = MemoryRuns::of_file(&file).unwrap();
    assert!(runs.runs().iter().all(|[o, l]| o + l <= 1 << 20));
}

#[test]
fn a_memory_file_s_runs_are_found_once_and_checked() {
    use std::os::unix::fs::FileExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("memory");
    let file = File::create(&path).unwrap();
    file.write_all_at(&[7u8; 4096], 0).unwrap();
    file.set_len(8 << 20).unwrap();
    let cache = agentrun_vmm_driver::data_runs::DataRunCache::new(find_extents);
    let runs = MemoryRuns::cached(&cache, &path).unwrap();
    // A filesystem that maps no extents answers none, and the VMM seeks the holes itself.
    if let Some(runs) = runs {
        assert!(runs.runs().iter().all(|[o, l]| o + l <= 8 << 20));
        assert_eq!(runs.runs()[0][0], 0);
    }
    assert_eq!(cache.len(), 1);
    assert!(MemoryRuns::cached(&cache, &path).is_ok());
    assert_eq!(cache.len(), 1, "a file is kept once");
    assert!(
        MemoryRuns::cached(&cache, &dir.path().join("missing"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_request_orders_its_descriptors_and_checks_its_options() {
    let files: Vec<File> = (0..5).map(|_| tempfile::tempfile().unwrap()).collect();
    let id = |f: &File| f.metadata().unwrap().ino();
    let request = RestoreRequest {
        source: "/vm/restore".into(),
        mode: MemoryRestoreMode::CopyOnWrite,
        runs: None,
        nics: vec![RestoredNic {
            id: "net0".into(),
            queues: vec![files[0].as_fd(), files[1].as_fd()],
        }],
        clock_continues: true,
        chained: true,
        run_table: Some(files[2].as_fd()),
        layers: vec![files[3].as_fd()],
        pagemap: Some(files[4].as_fd()),
    };
    request.check().unwrap();
    let order: Vec<u64> = request
        .descriptors()
        .iter()
        .map(|fd| {
            File::from(fd.try_clone_to_owned().unwrap())
                .metadata()
                .unwrap()
                .ino()
        })
        .collect();
    assert_eq!(order, files.iter().map(id).collect::<Vec<_>>());
    let body = serde_json::to_value(request.body()).unwrap();
    assert_eq!(
        body,
        json!({"source_url": "file:///vm/restore", "memory_restore_mode": "CopyOnWrite",
               "resume": false, "memory_chained": true,
               "net_fds": [{"id": "net0", "num_fds": 2}], "net_queues_owned": true,
               "clock_continues": true, "irq_routes_at_once": true, "memory_layers": 1,
               "pagemap": true})
    );
    let copy = RestoreRequest {
        mode: MemoryRestoreMode::Copy,
        ..request
    };
    assert!(copy.check().is_err(), "a pagemap needs copy-on-write");
    let unchained = RestoreRequest {
        source: "/x".into(),
        mode: MemoryRestoreMode::CopyOnWrite,
        runs: None,
        nics: Vec::new(),
        clock_continues: false,
        chained: true,
        run_table: None,
        layers: Vec::new(),
        pagemap: None,
    };
    assert!(
        unchained.check().is_err(),
        "a chained memory needs the pagemap"
    );
    let staged_by: Vec<bool> = [
        "state.json",
        "config.json",
        "drive-2.cow",
        "x.index",
        ".t.tmp",
        "memory-ranges",
    ]
    .iter()
    .map(|n| staged_by_link(n))
    .collect();
    assert_eq!(staged_by, vec![true, false, false, false, false, true]);
}

/// A checkpoint as a capture leaves it, and the VM's delta directory a restore stages it in.
fn checkpoint_in(root: &Path) -> (PathBuf, PathBuf) {
    let checkpoint = root.join("cp");
    let delta = root.join("vm");
    fs::create_dir_all(&checkpoint).unwrap();
    fs::create_dir_all(&delta).unwrap();
    fs::write(checkpoint.join(CONFIG_FILE), saved().to_string()).unwrap();
    fs::write(checkpoint.join("state.json"), b"{}").unwrap();
    fs::write(checkpoint.join(MEMORY_FILE), b"memory").unwrap();
    fs::write(checkpoint.join(SANDBOX_MANIFEST_FILE), b"{}").unwrap();
    (checkpoint, delta)
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_staged_checkpoint_s_files_are_shared_to_read_and_linked_memory_kept_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let (checkpoint, delta) = checkpoint_in(dir.path());
    // The node wrote the state; the memory file is sealed.
    fs::set_permissions(
        checkpoint.join("state.json"),
        fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    fs::set_permissions(
        checkpoint.join(MEMORY_FILE),
        fs::Permissions::from_mode(0o400),
    )
    .unwrap();
    // A group this process may give a file to.
    let group = rustix::process::getegid().as_raw();
    let staged = stage(&checkpoint, &delta, StagedMemory::Checkpoint, &rewrite()).unwrap();
    share_staged(&staged, StagedMemory::Checkpoint, Some(group)).unwrap();
    for name in [CONFIG_FILE, "state.json", MEMORY_FILE] {
        let path = staged.join(name);
        assert_eq!(fs::metadata(&path).unwrap().gid(), group, "{name}");
        assert_eq!(
            mode(&path) & 0o077,
            0o040,
            "{name}: the group reads, no one else"
        );
    }
    assert_eq!(mode(&staged.join("state.json")), 0o640);
    assert_eq!(
        mode(&staged.join(MEMORY_FILE)),
        0o440,
        "a sealed file keeps no write bit"
    );
    // A link is the checkpoint's own file: it is read by the group for good.
    assert_eq!(mode(&checkpoint.join("state.json")), 0o640);
    unstage(&staged);

    // A memory file linked from elsewhere keeps its owner and mode.
    let image = dir.path().join("image");
    fs::write(&image, b"other").unwrap();
    fs::set_permissions(&image, fs::Permissions::from_mode(0o600)).unwrap();
    let staged = stage(
        &checkpoint,
        &delta,
        StagedMemory::Linked(&image),
        &rewrite(),
    )
    .unwrap();
    share_staged(&staged, StagedMemory::Linked(&image), None).unwrap();
    assert_eq!(mode(&staged.join(MEMORY_FILE)), 0o600);
    assert_eq!(mode(&image), 0o600);
    assert_eq!(mode(&staged.join("state.json")), 0o640);
    unstage(&staged);
}

#[test]
fn a_memory_file_is_no_device() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("image");
    fs::write(&file, b"memory").unwrap();
    assert_eq!(device_number(&file).unwrap(), None);
    assert_eq!(device_number(dir.path()).unwrap(), None);
    assert!(device_number(&dir.path().join("none")).is_err());
    // A file is staged by a hard link of it.
    let (checkpoint, delta) = checkpoint_in(dir.path());
    let staged = stage(&checkpoint, &delta, StagedMemory::Linked(&file), &rewrite()).unwrap();
    let ino = |p: &Path| fs::metadata(p).unwrap().ino();
    assert_eq!(ino(&staged.join(MEMORY_FILE)), ino(&file));
    unstage(&staged);
    // It is no device to make a node of: the staging fails whole.
    let error = stage(
        &checkpoint,
        &delta,
        StagedMemory::Device(&file, 7),
        &rewrite(),
    )
    .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(!delta.join(RESTORE_DIR).exists());
    assert!(file.exists());
}

/// A block device node of this host, if it has one.
#[cfg(target_os = "linux")]
fn some_block_device() -> Option<PathBuf> {
    use std::os::unix::fs::FileTypeExt;
    fs::read_dir("/dev")
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_block_device())
        })
}

/// Linux alone makes block device nodes, and only user 0 may (`mknod`): elsewhere the test
/// returns at once. A node of `/dev` must be on a filesystem that honours nodes: a temporary
/// directory on a `nodev` mount answers `EACCES` at the open, never at the make.
#[cfg(target_os = "linux")]
#[test]
fn a_memory_device_is_staged_as_a_node_of_the_vmm_s_own_group_or_a_link() {
    use std::os::unix::fs::FileTypeExt;
    if !rustix::process::geteuid().is_root() {
        return;
    }
    let Some(device) = some_block_device() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (checkpoint, delta) = checkpoint_in(dir.path());
    // A jailed VMM: a node of its own, read by its own group alone.
    let staged = stage(
        &checkpoint,
        &delta,
        StagedMemory::Device(&device, 4_000_123),
        &rewrite(),
    )
    .unwrap();
    let node = staged.join(MEMORY_FILE);
    let meta = fs::symlink_metadata(&node).unwrap();
    assert!(meta.file_type().is_block_device());
    assert_eq!(meta.rdev(), fs::metadata(&device).unwrap().rdev());
    assert_eq!((meta.uid(), meta.gid()), (0, 4_000_123));
    assert_eq!(meta.permissions().mode() & 0o777, 0o440);
    share_staged(&staged, StagedMemory::Device(&device, 4_000_123), Some(7)).unwrap();
    assert_eq!(fs::symlink_metadata(&node).unwrap().gid(), 4_000_123);
    unstage(&staged);
    assert!(device.exists());
    // A VMM of the node's own user: a name of the device.
    let staged = stage(
        &checkpoint,
        &delta,
        StagedMemory::Linked(&device),
        &rewrite(),
    )
    .unwrap();
    assert_eq!(fs::read_link(staged.join(MEMORY_FILE)).unwrap(), device);
    unstage(&staged);
    // A file is no device to make a node of: the staging fails whole.
    let file = dir.path().join("file");
    fs::write(&file, b"").unwrap();
    assert!(
        stage(
            &checkpoint,
            &delta,
            StagedMemory::Device(&file, 0),
            &rewrite()
        )
        .is_err()
    );
    assert!(!delta.join(RESTORE_DIR).exists());
}
