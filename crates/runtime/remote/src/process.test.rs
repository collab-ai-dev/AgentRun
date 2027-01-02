use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use agentrun_remote_reads::{Engine, EngineSettings};

use super::{
    DiscoveryRecords, ProcessLock, RemoteUnit, STOP_FETCHES, apply_hints, bind_socket,
    descriptor_need, end_within, raise_descriptor_limit, refuse_other_major, size_descriptor_table,
};
use crate::testkit::content;

#[test]
fn the_unit_names_its_files_under_its_directories() {
    let unit = RemoteUnit {
        run_dir: "/run/agentrun".into(),
        system_dir: "/var/lib/agentrun".into(),
    };
    assert_eq!(
        unit.socket(),
        std::path::Path::new("/run/agentrun/remote.sock")
    );
    assert_eq!(
        unit.lock_path(),
        std::path::Path::new("/run/agentrun/remote.lock")
    );
    assert_eq!(
        unit.range_identity(),
        std::path::Path::new("/var/lib/agentrun/range-identity.key")
    );
    let records = DiscoveryRecords::under(std::path::Path::new("/run/agentrun"));
    assert!(records.members.ends_with("remote.range-members.json"));
}

#[test]
fn the_descriptor_need_counts_devices_sandboxes_and_the_rest() {
    assert_eq!(descriptor_need(0), 16_384 + 4_096);
    assert_eq!(descriptor_need(10), 16_384 + 1_280 + 4_096);
    raise_descriptor_limit(256).unwrap();
}

#[test]
fn the_lock_is_taken_and_its_file_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("run").join("remote.lock");
    let lock = ProcessLock::take(&path).unwrap();
    assert_eq!(lock.path(), path);
    assert!(path.exists());
}

#[tokio::test]
async fn the_socket_is_bound_private_and_a_stale_one_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("remote.sock");
    std::fs::write(&path, b"stale").unwrap();
    let listener = bind_socket(&path).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    drop(listener);
}

#[test]
fn a_live_backing_of_another_major_refuses_the_start() {
    let dir = tempfile::tempdir().unwrap();
    refuse_other_major(dir.path()).unwrap();
    let backing = dir.path().join("root-backings").join("x-1");
    std::fs::create_dir_all(&backing).unwrap();
    std::fs::write(
        backing.join("worker.spec.json"),
        br#"{"version":{"major":1,"minor":3}}"#,
    )
    .unwrap();
    refuse_other_major(dir.path()).unwrap();
    let other = br#"{"version":{"major":2,"minor":0}}"#;
    std::fs::write(backing.join("worker.spec.json"), other).unwrap();
    // Nobody was told that it is open.
    refuse_other_major(dir.path()).unwrap();
    // An owner that says nothing of an end counts as live.
    std::fs::write(backing.join("owner.json"), other).unwrap();
    let error = refuse_other_major(dir.path()).unwrap_err().to_string();
    assert!(error.contains("x-1"), "{error}");
    let owner = |ended: bool| format!(r#"{{"version":{{"major":2,"minor":0}},"ended":{ended}}}"#);
    std::fs::write(backing.join("owner.json"), owner(false)).unwrap();
    assert!(refuse_other_major(dir.path()).is_err());
    std::fs::write(backing.join("owner.json"), owner(true)).unwrap();
    refuse_other_major(dir.path()).unwrap();
}

#[tokio::test]
async fn hints_reach_discovery_until_they_expire() {
    let engine = Engine::new(EngineSettings::default());
    let agentrun_artifact_format::ObjectName::Content(digest) = content(b"manifest") else {
        unreachable!()
    };
    let now = crate::clock::unix_secs();
    let record = serde_json::json!({
        "node_instance": "me/1",
        "consumer_endpoint": "aa".repeat(32),
        "manifests": {
            digest.to_string(): [{
                "endpoint": "ab".repeat(32),
                "node_instance": "node-b/1",
                "direct_addresses": ["127.0.0.1:7000"],
                "generation": 1,
                "sequence": 1,
                "read_permits": 4,
                "buffer_bytes": 1,
                "expires_at": now + 60
            }, {
                "endpoint": "cd".repeat(32),
                "node_instance": "node-c/1",
                "direct_addresses": [],
                "expires_at": now.saturating_sub(1)
            }]
        }
    });
    let applied = apply_hints(&engine, &serde_json::to_vec(&record).unwrap());
    assert_eq!(applied, 1);
    let holders = engine
        .discovery()
        .lock()
        .holders(&digest, tokio::time::Instant::now());
    assert_eq!(holders.len(), 1);
    assert_eq!(holders[0].weight, 4);
    assert_eq!(apply_hints(&engine, b"{broken"), 0);
    let _ = Arc::clone(&engine);
}

#[test]
fn the_descriptor_table_is_sized_once_for_what_the_process_needs() {
    // Sizing is idempotent and never takes a descriptor: the table keeps its size.
    let before = std::fs::File::open("/dev/null").unwrap();
    raise_descriptor_limit(descriptor_need(0)).unwrap();
    size_descriptor_table(1024).unwrap();
    size_descriptor_table(1024).unwrap();
    let after = std::fs::File::open("/dev/null").unwrap();
    assert!(
        std::os::fd::AsRawFd::as_raw_fd(&after) < 1024,
        "the sizing left no descriptor behind"
    );
    drop((before, after));
    // A need of nothing sizes nothing.
    size_descriptor_table(0).unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_stop_gives_its_tasks_one_wait_between_them_and_ends_the_rest() {
    // Tasks that never end on their own, as one held by a fetch that does not answer.
    let stuck: Vec<_> = (0..4)
        .map(|_| tokio::spawn(std::future::pending::<()>()))
        .collect();
    let aborts: Vec<_> = stuck.iter().map(|task| task.abort_handle()).collect();
    let ended = tokio::spawn(async {});
    let began = tokio::time::Instant::now();
    end_within(stuck.into_iter().chain([ended]).collect(), STOP_FETCHES).await;
    // One wait for all of them, not one for each.
    let waited = began.elapsed();
    assert!(
        waited >= STOP_FETCHES && waited < STOP_FETCHES * 2,
        "{waited:?}"
    );
    // The scheduler ends the aborted tasks once this one waits.
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    assert!(aborts.iter().all(|task| task.is_finished()));
}

#[test]
fn a_runtime_runs_no_more_work_at_once_than_the_bound_counts() {
    use crate::bound::{BACKGROUND_BLOCKING, BoundSettings, DEVICE_READS_BLOCKING};
    let settings = BoundSettings {
        serving_threads: 3,
        background_threads: 2,
        device_read_threads: 4,
        ..BoundSettings::default()
    };
    let runtimes = super::Runtimes::build(&settings).unwrap();
    let most = |runtime: &tokio::runtime::Runtime, jobs: u64| {
        let (gate, running) = (
            Arc::new((parking_lot::Mutex::new(false), parking_lot::Condvar::new())),
            Arc::new(std::sync::atomic::AtomicU64::new(0)),
        );
        let started: Vec<_> = (0..jobs)
            .map(|_| {
                let (gate, running) = (Arc::clone(&gate), Arc::clone(&running));
                runtime.spawn_blocking(move || {
                    running.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let mut is_open = gate.0.lock();
                    while !*is_open {
                        gate.1.wait(&mut is_open);
                    }
                })
            })
            .collect();
        let mut seen = 0;
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(2));
            seen = running.load(std::sync::atomic::Ordering::SeqCst);
        }
        *gate.0.lock() = true;
        gate.1.notify_all();
        for job in started {
            runtime.block_on(job).unwrap();
        }
        seen
    };
    let workers = |runtime: &tokio::runtime::Runtime| runtime.metrics().num_workers();
    assert_eq!(workers(&runtimes.serving), 3);
    assert_eq!(workers(&runtimes.background), 2);
    assert_eq!(workers(&runtimes.device_reads), 4);
    assert_eq!(
        most(&runtimes.background, BACKGROUND_BLOCKING + 3),
        BACKGROUND_BLOCKING
    );
    assert_eq!(
        most(&runtimes.device_reads, DEVICE_READS_BLOCKING + 3),
        DEVICE_READS_BLOCKING
    );
}

// Only Linux has capabilities.
#[cfg(target_os = "linux")]
#[test]
fn a_thread_that_gave_up_tracing_has_every_other_right_it_had() {
    use rustix::thread::{CapabilitySet, capabilities};

    use super::give_up_tracing;

    // A right is a thread's own: this one's ends with it.
    let (before, after) = std::thread::spawn(|| {
        let before = capabilities(None).unwrap();
        give_up_tracing().unwrap();
        (before, capabilities(None).unwrap())
    })
    .join()
    .unwrap();
    assert!(!after.permitted.contains(CapabilitySet::SYS_PTRACE));
    assert!(!after.effective.contains(CapabilitySet::SYS_PTRACE));
    assert_eq!(
        before.permitted.difference(CapabilitySet::SYS_PTRACE),
        after.permitted
    );
    assert_eq!(
        before.effective.difference(CapabilitySet::SYS_PTRACE),
        after.effective
    );
}
