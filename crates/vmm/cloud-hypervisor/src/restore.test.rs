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
        guest_block_size: 4096,
        guest_optimal_io_size: Some(524_288),
        rate_limiter_config: None,
    }
}

fn rewrite() -> ConfigRewrite {
    ConfigRewrite {
        vsock_socket: "/new/vmm/vsock.sock".into(),
        framebuffer: None,
        pointer_socket: None,
        cpu_profile: None,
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
        nics: vec![("net0".into(), RateLimiterConfig::default())],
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
    assert!(config["net"][0].get("rate_limiter_config").is_none());
    assert_eq!(config["net"][0]["tx_rate_limit_only"], false);
}

#[test]
fn a_disagreement_refuses_the_rewrite() {
    let mut profiled = saved();
    profiled["cpus"]["profile"] = json!("/old/profile.json");
    assert!(rewrite().apply(&mut profiled).is_err());
    let mut with_profile = rewrite();
    with_profile.cpu_profile = Some("/p/x.json".into());
    assert!(with_profile.apply(&mut saved()).is_err());
    let mut engine = saved();
    engine["disks"][1]["image_type"] = json!("Raw");
    assert!(rewrite().apply(&mut engine).is_err());
    let mut fewer = saved();
    fewer["disks"].as_array_mut().unwrap().pop();
    assert!(rewrite().apply(&mut fewer).is_err());
    let mut other = saved();
    other["disks"][1]["id"] = json!("d9");
    assert!(rewrite().apply(&mut other).is_err());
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
