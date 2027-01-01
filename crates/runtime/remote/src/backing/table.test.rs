use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::{Backings, BackingsSettings, OpenedKind};
use crate::backing::{BackingDriver, BackingKey, BackingKind, ExpectedVmm};
use crate::records::backing::{MemoryBackingOwner, RootfsBackingOwner};
use crate::records::{self, Loaded};
use crate::testkit::{FakeDriver, memory_spec, root_spec, sandbox};

fn table(system: &Path, driver: Arc<FakeDriver>, pid: i32) -> Arc<Backings> {
    Backings::new(
        driver as Arc<dyn BackingDriver>,
        BackingsSettings {
            system_dir: system.to_path_buf(),
            pid,
            start_time: 100 + pid as u64,
            read_admission: Some(serde_json::json!({"origins": ["origin-a"]})),
            liveness_interval: Duration::from_millis(50),
        },
    )
}

fn key(kind: BackingKind, execution: u64) -> BackingKey {
    BackingKey {
        kind,
        sandbox: sandbox(),
        execution,
    }
}

#[tokio::test]
async fn an_open_writes_its_records_before_it_answers() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let spec = memory_spec(dir.path(), 1, "inc-1");
    let opened = backings
        .open_memory(&serde_json::to_vec(&spec).unwrap())
        .await
        .unwrap();
    let OpenedKind::Memory { owner } = &opened.kind else {
        panic!("a memory backing answers its owner");
    };
    let owner: MemoryBackingOwner = serde_json::from_slice(owner).unwrap();
    assert_eq!(owner.backing, opened.id);
    assert_eq!(owner.pid, 1);
    let records_dir = spec.state_dir.clone();
    for name in [
        "pager.spec.json",
        "pager.owner.json",
        "pager.device.json",
        "devices.json",
    ] {
        assert!(records_dir.join(name).exists(), "{name} was not written");
    }
    let written = records::load::<crate::records::backing::MemoryBackingSpec>(
        &records_dir.join("pager.spec.json"),
    )
    .record()
    .unwrap();
    assert_eq!(
        written.read_admission,
        Some(serde_json::json!({"origins": ["origin-a"]})),
        "the process writes the read admission itself"
    );
    assert_eq!(backings.serving(), 1);
    let listed = backings.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].backing, opened.id);
    assert!(!listed[0].ended);
}

#[tokio::test]
async fn an_open_refuses_a_specification_out_of_place() {
    let dir = tempfile::tempdir().unwrap();
    let backings = table(dir.path(), FakeDriver::new(&dir.path().join("dev")), 1);
    let mut spec = memory_spec(dir.path(), 1, "inc-1");
    spec.state_dir = dir.path().join("elsewhere");
    let error = backings
        .open_memory(&serde_json::to_vec(&spec).unwrap())
        .await
        .unwrap_err();
    assert!(!error.refusal().1);
    let mut spec = memory_spec(dir.path(), 1, "inc-1");
    spec.listener_path = dir.path().join("pager.sock");
    assert!(
        backings
            .open_memory(&serde_json::to_vec(&spec).unwrap())
            .await
            .is_err()
    );
    let mut spec = memory_spec(dir.path(), 1, "inc-1");
    spec.take_over = Some(crate::records::backing::TakeOver {
        pid: 1,
        start_time: 1,
        uid: 1,
    });
    assert!(
        backings
            .open_memory(&serde_json::to_vec(&spec).unwrap())
            .await
            .is_err()
    );
    assert!(backings.open_memory(b"{not json").await.is_err());
    let mut root = root_spec(dir.path(), 1, "inc-1");
    root.owner_path = dir.path().join("owner.json");
    assert!(
        backings
            .open_rootfs(&serde_json::to_vec(&root).unwrap())
            .await
            .is_err()
    );
    assert_eq!(backings.serving(), 0);
}

#[tokio::test]
async fn a_second_open_of_one_incarnation_is_refused_and_an_earlier_one_is_closed_first() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let spec = serde_json::to_vec(&root_spec(dir.path(), 2, "inc-1")).unwrap();
    let first = backings.open_rootfs(&spec).await.unwrap();
    assert!(
        first.descriptor.is_some(),
        "a root backing hands its device over"
    );
    let error = backings.open_rootfs(&spec).await.unwrap_err();
    assert!(
        !error.refusal().1,
        "the same incarnation is refused, not retryable"
    );
    let later = serde_json::to_vec(&root_spec(dir.path(), 2, "inc-2")).unwrap();
    let second = backings.open_rootfs(&later).await.unwrap();
    assert_ne!(second.id, first.id);
    assert_eq!(
        driver.log.lock().closed.len(),
        1,
        "the earlier backing was closed"
    );
    assert!(first.ended.borrow().is_some());
    let owner = records::load::<RootfsBackingOwner>(
        &backings
            .paths()
            .dir(&key(BackingKind::Rootfs, 2))
            .join("owner.json"),
    )
    .record()
    .unwrap();
    assert_eq!(owner.backing, second.id);
}

#[tokio::test]
async fn a_failed_open_leaves_no_records() {
    let dir = tempfile::tempdir().unwrap();
    let backings = table(dir.path(), FakeDriver::new(&dir.path().join("dev")), 1);
    let mut spec = root_spec(dir.path(), 3, "inc-1");
    spec.manifest = "refuse".into();
    assert!(
        backings
            .open_rootfs(&serde_json::to_vec(&spec).unwrap())
            .await
            .is_err()
    );
    assert!(!backings.paths().dir(&key(BackingKind::Rootfs, 3)).exists());
}

#[tokio::test]
async fn a_close_is_idempotent_and_leaves_a_replacement_alone() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let spec = serde_json::to_vec(&root_spec(dir.path(), 4, "inc-1")).unwrap();
    let opened = backings.open_rootfs(&spec).await.unwrap();
    let key = key(BackingKind::Rootfs, 4);
    backings.close(&key, Some(opened.id + 1)).await.unwrap();
    assert_eq!(
        backings.serving(),
        1,
        "a backing named and since replaced is left alone"
    );
    backings.close(&key, Some(opened.id)).await.unwrap();
    assert_eq!(backings.serving(), 0);
    assert!(!backings.paths().dir(&key).exists());
    backings.close(&key, None).await.unwrap();
    assert_eq!(driver.log.lock().closed.len(), 1);
}

#[tokio::test]
async fn a_close_of_a_closing_backing_waits_for_it_and_an_open_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let spec = serde_json::to_vec(&root_spec(dir.path(), 5, "inc-1")).unwrap();
    let opened = backings.open_rootfs(&spec).await.unwrap();
    let key = key(BackingKind::Rootfs, 5);
    // The device's close waits, as a delete waits for an open of the device still held.
    driver.closes.shut();
    let first = tokio::spawn({
        let (backings, key) = (Arc::clone(&backings), key.clone());
        async move { backings.close(&key, Some(opened.id)).await }
    });
    for _ in 0..500 {
        if driver.log.lock().closing == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        driver.log.lock().closing,
        1,
        "the first close reached the device"
    );
    let second = tokio::spawn({
        let (backings, key) = (Arc::clone(&backings), key.clone());
        async move { backings.close(&key, Some(opened.id)).await }
    });
    // An open is still refused at once while the close runs.
    let (reason, retryable) = backings.open_rootfs(&spec).await.unwrap_err().refusal();
    assert!(reason.contains("already opening or closing"), "{reason}");
    assert!(retryable);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !second.is_finished(),
        "the second close waits for the first"
    );
    driver.closes.open();
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
    assert_eq!(driver.log.lock().closed.len(), 1, "the device closed once");
    assert_eq!(backings.serving(), 0);
    assert!(!backings.paths().dir(&key).exists());
}

/// A close that waits for a block-file place is never dropped: its caller may give up, and the
/// member still leaves its device once a place is free.
#[tokio::test]
async fn a_close_that_waits_for_a_place_closes_its_device_whoever_waits_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let spec = serde_json::to_vec(&root_spec(dir.path(), 6, "inc-1")).unwrap();
    let opened = backings.open_rootfs(&spec).await.unwrap();
    let key = key(BackingKind::Rootfs, 6);
    let places = u32::try_from(crate::backing::BLOCK_FILE_PLACES).unwrap();
    let held = Arc::clone(&backings.block_files)
        .acquire_many_owned(places)
        .await
        .unwrap();
    let closing = tokio::spawn({
        let (backings, key) = (Arc::clone(&backings), key.clone());
        async move { backings.close(&key, Some(opened.id)).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!closing.is_finished(), "the close waits for its place");
    // The caller is gone; the place comes free; the device is closed all the same.
    closing.abort();
    drop(held);
    for _ in 0..500 {
        if !driver.log.lock().closed.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(driver.log.lock().closed.len(), 1, "the device closed");
}

/// A backing whose open runs has written its records and is not served yet: it is listed, not
/// ended, so a keeper never ends the run that waits on it. Records no open or served backing
/// stands behind are ended.
#[tokio::test]
async fn a_backing_whose_open_runs_is_listed_but_not_ended() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let spec = serde_json::to_vec(&root_spec(dir.path(), 5, "inc-1")).unwrap();
    let key = key(BackingKind::Rootfs, 5);
    driver.opens.shut();
    let opening = tokio::spawn({
        let backings = Arc::clone(&backings);
        async move { backings.open_rootfs(&spec).await }
    });
    let mut listed = Vec::new();
    for _ in 0..500 {
        listed = backings.list();
        if !listed.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(listed.len(), 1, "the open wrote its records");
    assert!(!listed[0].ended, "a backing whose open runs has not ended");
    assert_eq!(backings.serving(), 0);
    driver.opens.open();
    let opened = opening.await.unwrap().unwrap();
    let listed = backings.list();
    assert_eq!(listed[0].backing, opened.id);
    assert!(!listed[0].ended);
    // Records whose backing this process does not serve, with no open of the key, ended.
    let left = backings.paths().dir(&key);
    let other = backings.paths().dir(&BackingKey {
        execution: 6,
        ..key.clone()
    });
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    copy_dir(&left, &other);
    let listed = backings.list();
    assert_eq!(listed.len(), 2);
    assert!(
        listed.iter().any(|summary| summary.execution == 6
            && summary.ended
            && !summary.end_reason.is_empty())
    );
}

/// A memory backing writes its owner record only once its device is open: while that open runs
/// only its specification is on disk, and it is listed with no backing yet, not ended.
#[tokio::test]
async fn a_memory_backing_whose_open_runs_is_listed_but_not_ended() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let spec = serde_json::to_vec(&memory_spec(dir.path(), 5, "inc-1")).unwrap();
    driver.opens.shut();
    let opening = tokio::spawn({
        let backings = Arc::clone(&backings);
        async move { backings.open_memory(&spec).await }
    });
    let mut listed = Vec::new();
    for _ in 0..500 {
        listed = backings.list();
        if !listed.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(listed.len(), 1, "the open wrote its specification");
    assert_eq!(listed[0].backing, 0, "no owner record yet");
    assert!(!listed[0].ended, "a backing whose open runs has not ended");
    driver.opens.open();
    let opened = opening.await.unwrap().unwrap();
    let listed = backings.list();
    assert_eq!(listed[0].backing, opened.id);
    assert!(!listed[0].ended);
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        if entry.file_type().unwrap().is_file() {
            match std::fs::copy(entry.path(), to.join(entry.file_name())) {
                Ok(_) => {}
                // A record written by a rename holds its temporary file only for a moment.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => panic!("copy {}: {error}", entry.path().display()),
            }
        }
    }
}

#[tokio::test]
async fn a_flush_and_the_expected_vmm_reach_the_backing() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let spec = serde_json::to_vec(&memory_spec(dir.path(), 5, "inc-1")).unwrap();
    let mut opened = backings.open_memory(&spec).await.unwrap();
    assert!(
        backings
            .flush_reads(BackingKind::Memory, sandbox(), 5)
            .await
            .unwrap()
    );
    assert!(
        !backings
            .flush_reads(BackingKind::Memory, sandbox(), 6)
            .await
            .unwrap()
    );
    let vmm = ExpectedVmm {
        pid: 77,
        start_time: 8,
        uid: 1000,
    };
    backings.expect_vmm(&opened.served, vmm).unwrap();
    assert_eq!(driver.log.lock().vmms, vec![vmm]);
    assert_eq!(driver.log.lock().flushed, 1);
    // The list names the devices the backing reads through, with what each answered.
    let listed = backings.list();
    assert_eq!(listed.len(), 1);
    let devices = &listed[0].devices;
    assert_eq!(devices.len(), 1, "{devices:?}");
    assert_eq!(devices[0].answered, 1);
    assert_eq!(
        devices[0].disk_sequence,
        u64::from(devices[0].device_id) + 100
    );
    assert_eq!(
        opened.wakes.next().await,
        Some(1),
        "the armed record woke its waiter"
    );
}

#[tokio::test]
async fn a_process_that_leaves_keeps_its_records_for_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let first = table(dir.path(), Arc::clone(&driver), 1);
    let root = first
        .open_rootfs(&serde_json::to_vec(&root_spec(dir.path(), 6, "inc-1")).unwrap())
        .await
        .unwrap();
    let memory = first
        .open_memory(&serde_json::to_vec(&memory_spec(dir.path(), 6, "inc-1")).unwrap())
        .await
        .unwrap();
    first.leave_all().await;
    assert!(driver.log.lock().stopping && driver.log.lock().devices_left);
    assert_eq!(driver.log.lock().left.len(), 2);
    assert!(
        driver.log.lock().closed.is_empty(),
        "no device is taken down"
    );

    let second = table(dir.path(), Arc::clone(&driver), 2);
    let recovered = second.recover().await;
    assert_eq!(recovered.reopened.len(), 2, "{recovered:?}");
    assert_eq!(
        recovered.reopened[0].kind,
        BackingKind::Memory,
        "memory first"
    );
    // The devices are looked for before the first backing, and nothing goes before the last.
    assert_eq!(driver.log.lock().reopenings, [None, Some(false)]);
    let resumed: Vec<Option<u32>> = driver
        .log
        .lock()
        .opened
        .iter()
        .skip(2)
        .map(|(_, r)| *r)
        .collect();
    assert!(
        resumed.iter().all(Option::is_some),
        "each device is taken back"
    );
    let (id, _) = second.served(&key(BackingKind::Rootfs, 6)).unwrap();
    assert_eq!(id, root.id, "a reopened backing keeps its ID");
    let (id, _) = second.served(&key(BackingKind::Memory, 6)).unwrap();
    assert_eq!(id, memory.id);
    let owner = records::load::<RootfsBackingOwner>(
        &second
            .paths()
            .dir(&key(BackingKind::Rootfs, 6))
            .join("owner.json"),
    )
    .record()
    .unwrap();
    assert_eq!(owner.pid, 2, "the owner names the new process");
    let fresh = second
        .open_rootfs(&serde_json::to_vec(&root_spec(dir.path(), 7, "inc-1")).unwrap())
        .await
        .unwrap();
    assert!(
        fresh.id > root.id,
        "a new backing's ID is past every reopened one"
    );
}

#[tokio::test]
async fn a_restart_ends_what_it_cannot_take_back_and_removes_what_has_no_device() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let first = table(dir.path(), Arc::clone(&driver), 1);
    first
        .open_rootfs(&serde_json::to_vec(&root_spec(dir.path(), 8, "inc-1")).unwrap())
        .await
        .unwrap();
    first
        .open_rootfs(&serde_json::to_vec(&root_spec(dir.path(), 9, "inc-1")).unwrap())
        .await
        .unwrap();
    first.leave_all().await;
    let lost_dir = first.paths().dir(&key(BackingKind::Rootfs, 8));
    let lost = records::load::<RootfsBackingOwner>(&lost_dir.join("owner.json"))
        .record()
        .unwrap();
    driver.lock_lost(lost.device_id);
    let orphan = first.paths().dir(&key(BackingKind::Rootfs, 9));
    std::fs::remove_file(orphan.join("devices.json")).unwrap();
    let unreadable = first.paths().dir(&key(BackingKind::Rootfs, 10));
    std::fs::create_dir_all(&unreadable).unwrap();
    std::fs::write(unreadable.join("worker.spec.json"), b"{broken").unwrap();

    let second = table(dir.path(), Arc::clone(&driver), 2);
    let recovered = second.recover().await;
    assert_eq!(recovered.ended, vec![key(BackingKind::Rootfs, 8)]);
    assert_eq!(recovered.removed, vec![key(BackingKind::Rootfs, 9)]);
    assert_eq!(recovered.left, vec![unreadable.clone()]);
    // Which devices the unreadable one uses is not known.
    assert_eq!(driver.log.lock().reopenings.last(), Some(&Some(true)));
    assert!(lost_dir.join("worker.error").exists());
    let owner = records::load::<RootfsBackingOwner>(&lost_dir.join("owner.json"))
        .record()
        .unwrap();
    assert!(
        owner.ended,
        "a backing that could not be taken back is recorded ended"
    );
    assert!(!orphan.exists());
    assert!(
        unreadable.join("worker.spec.json").exists(),
        "an unreadable record stays"
    );
    let listed = second.list();
    let ended = listed.iter().find(|b| b.execution == 8).unwrap();
    assert!(ended.ended);
    assert!(matches!(
        records::load::<RootfsBackingOwner>(&unreadable.join("owner.json")),
        Loaded::Absent
    ));
}

#[test]
fn a_part_device_s_descriptor_names_its_part_over_the_base_and_holds_its_map() {
    let dir = tempfile::tempdir().unwrap();
    let records = crate::records::RecordDir::new(
        dir.path().to_path_buf(),
        crate::records::RecordWaker::new().0,
    );
    let chain = agentrun_identity::ContentDigest::from_bytes([4; 32]);
    let part = crate::records::backing::DevicePart {
        chain: chain.to_string(),
        first: 2,
        last: 3,
    };
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.device = Some(crate::records::backing::MemoryDeviceSpec {
        queues: 1,
        queue_depth: 64,
        max_io_bytes: 256 << 10,
        part: Some(part.clone()),
        base: Some("/vm/memory.image".into()),
    });
    let mut map = agentrun_cow::OwnershipMap::new(16 * 4096).unwrap();
    map.set_range(3..6, agentrun_cow::Ownership::Data).unwrap();
    map.set(9, agentrun_cow::Ownership::Zero).unwrap();
    // A descriptor a crash left is replaced.
    std::fs::write(
        records.path(crate::records::backing::PART_DESCRIPTOR),
        b"torn",
    )
    .unwrap();
    super::write_part_descriptor(&records, &spec, &part, &map, false).unwrap();

    let path = records.path(crate::records::backing::PART_DESCRIPTOR);
    let file = std::fs::File::open(&path).unwrap();
    let io = agentrun_cow::PositionalIo::new(file.try_clone().unwrap());
    let header = agentrun_cow::file::read_header(&io).unwrap();
    assert_eq!(
        header.part_kind,
        agentrun_cow::delta::PartKind::RemoteDescriptor
    );
    assert_eq!(header.parent_name, "memory.image");
    assert_eq!(
        header.remote,
        Some(agentrun_cow::delta::RemotePart {
            digest: [4; 32],
            first: 2,
            last: 3,
        })
    );
    assert_eq!(
        agentrun_cow::file::load_sealed_map(&file, &io, &header).unwrap(),
        map
    );
}

#[tokio::test]
async fn a_root_backing_records_its_image_devices_and_a_new_process_gives_it_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let first = table(dir.path(), Arc::clone(&driver), 1);
    let lower = crate::records::backing::LowerSpec {
        manifest: "image".to_owned(),
        grants: Vec::new(),
        recording: false,
        decoded: None,
    };
    let mut spec = root_spec(dir.path(), 6, "inc-1");
    spec.lowers = vec![lower.clone(), lower];
    first
        .open_rootfs(&serde_json::to_vec(&spec).unwrap())
        .await
        .unwrap();
    let records_dir = first.paths().dir(&key(BackingKind::Rootfs, 6));
    let kept = records::load::<crate::records::backing::BackingDevices>(
        &records_dir.join(crate::records::backing::DEVICES),
    )
    .record()
    .unwrap();
    let owner = records::load::<RootfsBackingOwner>(&records_dir.join("owner.json"))
        .record()
        .unwrap();
    let ids = owner.lower_devices.clone();
    assert_eq!(ids.len(), 2);
    assert_eq!(
        kept.images,
        ids.iter()
            .map(|id| format!("device-{id}"))
            .collect::<Vec<_>>(),
        "one device for each image, in order"
    );
    assert_eq!(
        owner.lower_bases,
        ids.iter()
            .map(|id| std::path::PathBuf::from(format!("/dev/ublkb{id}")))
            .collect::<Vec<_>>(),
        "the owner names each image's block device"
    );
    first.leave_all().await;

    let second = table(dir.path(), Arc::clone(&driver), 2);
    let recovered = second.recover().await;
    assert_eq!(recovered.reopened.len(), 1, "{recovered:?}");
    let resumed = driver.log.lock().lowers_resumed.clone();
    assert_eq!(resumed.len(), 1);
    assert_eq!(resumed[0].1, ids, "each image has its own device again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_open_told_another_founds_its_device_lets_go_waits_and_opens_again() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let (ended, watched) = tokio::sync::watch::channel(false);
    driver
        .elsewhere
        .lock()
        .push(crate::driver::shared::FoundingWait::new(watched));
    let spec = memory_spec(dir.path(), 1, "inc-1");
    let waits = crate::metrics::METRICS.device_found_waits_total.value();
    let open = {
        let (backings, spec) = (Arc::clone(&backings), serde_json::to_vec(&spec).unwrap());
        tokio::spawn(async move { backings.open_memory(&spec).await })
    };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while driver.places.lock().is_empty() {
        assert!(tokio::time::Instant::now() < deadline, "the open never ran");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    // It waits holding no place and leaving no records.
    assert!(!open.is_finished());
    assert_eq!(
        backings.block_files.available_permits(),
        super::BLOCK_FILE_PLACES
    );
    assert!(!spec.state_dir.exists(), "its records went");
    ended.send(true).unwrap();
    let opened = open.await.unwrap().unwrap();
    assert!(matches!(opened.kind, OpenedKind::Memory { .. }));
    assert!(spec.state_dir.join("pager.owner.json").exists());
    assert_eq!(driver.places.lock().len(), 2, "it opened again");
    assert!(crate::metrics::METRICS.device_found_waits_total.value() > waits);
    // The place goes back on the pool's thread once the answer is sent.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while backings.block_files.available_permits() != super::BLOCK_FILE_PLACES {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the place never went back"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_makes_its_records_directory_and_clears_one_an_earlier_open_left() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let spec = memory_spec(dir.path(), 1, "inc-1");
    std::fs::create_dir_all(&spec.state_dir).unwrap();
    std::fs::write(spec.state_dir.join("left-behind"), b"stale").unwrap();
    let opens = crate::metrics::METRICS.backing_opens_total.value();
    backings
        .open_memory(&serde_json::to_vec(&spec).unwrap())
        .await
        .unwrap();
    assert!(!spec.state_dir.join("left-behind").exists());
    assert!(spec.state_dir.join("pager.owner.json").exists());
    assert!(crate::metrics::METRICS.backing_opens_total.value() > opens);
    // The thread that opened it is kept for the next job.
    assert!(backings.block_file_pool().threads() >= 1);
}

#[tokio::test]
async fn a_reopened_backing_that_ends_later_is_recorded_ended_and_one_that_is_closed_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let first = table(dir.path(), Arc::clone(&driver), 1);
    let mut dirs = Vec::new();
    for execution in [1, 2] {
        let spec = root_spec(dir.path(), execution, "inc-1");
        first
            .open_rootfs(&serde_json::to_vec(&spec).unwrap())
            .await
            .unwrap();
        let spec = memory_spec(dir.path(), execution, "inc-1");
        first
            .open_memory(&serde_json::to_vec(&spec).unwrap())
            .await
            .unwrap();
        dirs.push([BackingKind::Rootfs, BackingKind::Memory].map(|kind| {
            let key = key(kind, execution);
            (key.clone(), first.paths().dir(&key))
        }));
    }
    first.leave_all().await;
    let second = table(dir.path(), Arc::clone(&driver), 2);
    assert_eq!(second.recover().await.reopened.len(), 4);
    // The device of each backing of the first execution is not taken back, which is known
    // after the reopening answered.
    let (root, memory) = (&dirs[0][0], &dirs[0][1]);
    let device = |dir: &Path, name: &str| {
        let owner = std::fs::read(dir.join(name)).unwrap();
        let owner: serde_json::Value = serde_json::from_slice(&owner).unwrap();
        (owner["device_id"].as_u64(), owner["ended"].as_bool())
    };
    for events in driver.events.lock().values().take(2) {
        events.end("the shared device was not taken back in time");
    }
    let ended = |dir: &Path, owner: &str, error: &str| {
        device(dir, owner).1 == Some(true)
            && std::fs::read_to_string(dir.join(error)).is_ok_and(|text| text.contains("in time"))
    };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !(ended(&root.1, "owner.json", "worker.error")
        && ended(&memory.1, "pager.owner.json", "pager.error"))
    {
        assert!(tokio::time::Instant::now() < deadline, "no end was written");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // A close takes the records along, and nothing writes there after it.
    for (key, dir) in dirs.iter().flatten() {
        second.close(key, None).await.unwrap();
        assert!(!dir.exists(), "{key}");
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(dirs.iter().flatten().all(|(_, dir)| !dir.exists()));
}

/// The list is asked each second, and a specification holds whole chain documents: those of what
/// this process serves are not read again.
#[tokio::test]
async fn what_the_process_serves_is_listed_without_its_records() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let memory = serde_json::to_vec(&memory_spec(dir.path(), 5, "inc-1")).unwrap();
    let root = serde_json::to_vec(&root_spec(dir.path(), 5, "inc-2")).unwrap();
    let opened = [
        backings.open_memory(&memory).await.unwrap().id,
        backings.open_rootfs(&root).await.unwrap().id,
    ];
    for kind in [BackingKind::Memory, BackingKind::Rootfs] {
        let records = backings.paths().dir(&key(kind, 5));
        for file in std::fs::read_dir(&records).unwrap() {
            let file = file.unwrap();
            if file.file_type().unwrap().is_file() {
                std::fs::write(file.path(), b"unread").unwrap();
            }
        }
    }
    let listed = backings.list();
    let told: Vec<_> = (listed.iter())
        .map(|one| (one.backing, one.incarnation.as_str(), one.ended))
        .collect();
    assert_eq!(
        told,
        [(opened[0], "inc-1", false), (opened[1], "inc-2", false)]
    );
}

/// The answer of an open cannot be written, and the device's close takes long: a new open of the key
/// must not have its records removed by it.
#[tokio::test]
async fn an_abandoned_open_closes_under_its_key_s_lock() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), Arc::clone(&driver), 1);
    let spec = serde_json::to_vec(&root_spec(dir.path(), 5, "inc-1")).unwrap();
    let opened = backings.open_rootfs(&spec).await.unwrap();
    let key = key(BackingKind::Rootfs, 5);
    driver.closes.shut();
    let abandoning = tokio::spawn({
        let (backings, key) = (Arc::clone(&backings), key.clone());
        async move { backings.abandon(&key, opened.id).await }
    });
    for _ in 0..500 {
        if driver.log.lock().closing == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let refused = backings.open_rootfs(&spec).await;
    driver.closes.open();
    let (reason, retryable) = refused.unwrap_err().refusal();
    assert!(
        reason.contains("already opening or closing") && retryable,
        "{reason}"
    );
    abandoning.await.unwrap();
    assert!(!backings.paths().dir(&key).exists());
    let again = backings.open_rootfs(&spec).await.unwrap();
    // One that was replaced since is left alone.
    backings.abandon(&key, opened.id).await;
    assert_eq!(backings.serving(), 1);
    assert_eq!(backings.list()[0].backing, again.id);
}

/// A guest whose backing's records cannot be read gets its device from nobody: its run is told so.
#[tokio::test]
async fn records_that_cannot_be_read_are_listed_as_ended_and_go_with_a_close() {
    let dir = tempfile::tempdir().unwrap();
    let driver = FakeDriver::new(&dir.path().join("dev"));
    let backings = table(dir.path(), driver, 1);
    let keys = [
        key(BackingKind::Memory, 1),
        key(BackingKind::Rootfs, 2),
        key(BackingKind::Rootfs, 3),
    ];
    let dirs = keys.each_ref().map(|key| backings.paths().dir(key));
    for dir in &dirs {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(dirs[0].join("pager.spec.json"), b"cut sho").unwrap();
    let other = br#"{"version":{"major":2,"minor":0},"ended":true}"#;
    std::fs::write(dirs[1].join("worker.spec.json"), other).unwrap();
    std::fs::write(dirs[1].join("owner.json"), other).unwrap();
    let recovered = backings.recover().await;
    assert_eq!(recovered.left.len(), 3, "{recovered:?}");
    let listed = backings.list();
    assert_eq!(listed.len(), 3);
    for one in &listed {
        assert!(
            one.ended && one.end_reason.contains("cannot be read"),
            "{one:?}"
        );
    }
    assert!(listed[0].end_reason.contains(dirs[0].to_str().unwrap()));
    for (key, dir) in keys.iter().zip(&dirs) {
        backings.close(key, Some(0)).await.unwrap();
        assert!(!dir.exists());
    }
    assert!(backings.list().is_empty());
}
