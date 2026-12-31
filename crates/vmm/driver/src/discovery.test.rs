use std::collections::HashMap;

use agentrun_identity::BackendKind;
use agentrun_vmm_ir::JailShape;
use agentrun_vmm_ir::test_support::networked_spec;
use agentrun_vmm_ir::{HostPath, OwnerClaim, VmDescription};

use super::*;

const NETNS: FileIdentity = FileIdentity {
    dev: 4,
    ino: 4026532000,
};

#[derive(Default)]
struct Host {
    ticks: HashMap<u32, u64>,
    netns: HashMap<u32, FileIdentity>,
    uids: HashMap<u32, u32>,
}

impl HostView for Host {
    fn start_ticks(&self, pid: u32) -> Option<u64> {
        self.ticks.get(&pid).copied()
    }
    fn process_netns(&self, pid: u32) -> Option<FileIdentity> {
        self.netns.get(&pid).copied()
    }
    fn process_uid(&self, pid: u32) -> Option<u32> {
        self.uids.get(&pid).copied()
    }
    fn path_identity(&self, path: &Path) -> Option<FileIdentity> {
        (path == Path::new("/run/netns/ariso-t")).then_some(NETNS)
    }
}

fn key() -> OwnerKey {
    OwnerKey::from_bytes([7; 32])
}

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn id(sequence: u64) -> BackendId {
    BackendId::new(BackendKind::Firecracker, 0xab, sequence).unwrap()
}

fn manifest(sequence: u64, pid: u32, key: &OwnerKey) -> OwnerManifest {
    OwnerManifest {
        version: 9,
        backend_id: id(sequence),
        pid,
        process_start_ticks: 1000 + u64::from(pid),
        owner_lease: OwnerClaim::sign(key, sandbox(), Some(sandbox().tenant()), 3, [9; 32]),
        template: "t0a1b2c3/base".into(),
        network_adapter_profile_version: 1,
        io_engine: Some(IoEngine::Async),
        track_dirty_pages: Some(false),
        written_pages: None,
        spec: VmDescription::new(networked_spec("/srv/vms/x").unwrap()).unwrap(),
        netns_path: HostPath::new("/run/netns/ariso-t").unwrap(),
        tap_queue_fds: vec![3],
        memory: MemoryState::BOOTED,
        attached_fs: Vec::new(),
    }
}

fn entry(sequence: u64, manifest: Option<&OwnerManifest>, live: bool) -> RunDirEntry {
    RunDirEntry {
        backend_id: id(sequence),
        dir: PathBuf::from(format!("/sys/vms/{}", id(sequence))),
        owner: manifest.map(|m| m.encode().unwrap()),
        pool_marker: None,
        unread: None,
        api_socket: if live {
            Presence::There
        } else {
            Presence::NotThere
        },
        process: Presence::Unknown,
    }
}

fn running(host: &mut Host, pid: u32) {
    host.ticks.insert(pid, 1000 + u64::from(pid));
    host.netns.insert(pid, NETNS);
}

#[test]
fn a_vm_whose_claim_matches_its_process_is_owned() {
    let mut host = Host::default();
    running(&mut host, 41);
    let m = manifest(1, 41, &key());
    let found = classify(vec![entry(1, Some(&m), true)], &key(), &host).unwrap();
    assert_eq!(found.owned.len(), 1);
    assert_eq!(found.owned[0].manifest, m);
    assert!(found.unowned.is_empty() && found.gone.is_empty());
}

#[test]
fn every_other_case_is_classified() {
    let mut host = Host::default();
    for pid in [41, 42, 43, 44, 45] {
        running(&mut host, pid);
    }
    // Pid 44 runs in another namespace; pid 45 is a reused pid with other start ticks.
    host.netns.insert(44, FileIdentity { dev: 4, ino: 1 });
    host.ticks.insert(45, 1);
    let other_key = OwnerKey::from_bytes([1; 32]);
    let marker = serde_json::to_vec(&PoolMarker {
        pid: 99,
        start_ticks: 5,
        jail: JailShape::ALL[0],
    })
    .unwrap();
    let mut stock = entry(9, None, true);
    stock.pool_marker = Some(marker);
    let mut garbage = entry(8, None, true);
    garbage.owner = Some(b"{".to_vec());
    let entries = vec![
        entry(1, Some(&manifest(1, 41, &key())), true),
        entry(2, Some(&manifest(2, 42, &other_key)), true),
        entry(3, Some(&manifest(30, 43, &key())), true),
        entry(4, Some(&manifest(4, 44, &key())), false),
        entry(5, Some(&manifest(5, 45, &key())), false),
        entry(6, Some(&manifest(6, 46, &key())), true),
        entry(7, None, true),
        garbage,
        stock,
        entry(10, None, false),
        entry(11, Some(&manifest(11, 47, &other_key)), false),
    ];
    let found = classify(entries, &key(), &host).unwrap();
    assert_eq!(found.owned.len(), 1);
    let reasons: Vec<_> = found
        .unowned
        .iter()
        .map(|u| (u.backend_id.sequence(), u.reason.clone()))
        .collect();
    assert_eq!(reasons.len(), 6, "{reasons:?}");
    assert!(reasons.contains(&(2, UnownedReason::ClaimDoesNotVerify)));
    assert!(reasons.contains(&(3, UnownedReason::ManifestElsewhere)));
    assert!(reasons.contains(&(4, UnownedReason::NamespaceMismatch)));
    assert!(reasons.contains(&(6, UnownedReason::ProcessMismatch)));
    assert!(reasons.contains(&(7, UnownedReason::NoManifest)));
    assert!(
        reasons
            .iter()
            .any(|(s, r)| *s == 8 && matches!(r, UnownedReason::ManifestUnreadable(_)))
    );
    let gone: Vec<_> = found.gone.iter().map(|g| g.backend_id.sequence()).collect();
    assert_eq!(gone, [5, 10, 11]);
    assert_eq!(found.pool_leftovers.len(), 1);
    assert_eq!(found.pool_leftovers[0].marker.unwrap().pid, 99);
}

#[test]
fn two_live_vmms_under_one_id_refuse_the_start() {
    let mut host = Host::default();
    running(&mut host, 41);
    let m = manifest(1, 41, &key());
    let mut twin = entry(1, Some(&m), true);
    twin.dir = PathBuf::from("/other/vms/x");
    let error = classify(vec![entry(1, Some(&m), true), twin], &key(), &host).unwrap_err();
    assert!(error.to_string().contains("two live VMMs"), "{error}");
}

fn expectation() -> AdoptionExpectation {
    AdoptionExpectation {
        sandbox_id: sandbox(),
        tenant: Some(sandbox().tenant()),
        generation: 3,
        io_engine: Some(IoEngine::Async),
        track_dirty_pages: Some(false),
        vmm_uid: None,
        to_end: false,
    }
}

#[test]
fn adoption_checks_the_claim_the_process_and_the_modes_again() {
    let mut host = Host::default();
    running(&mut host, 41);
    let found = DiscoveredVm {
        backend_id: id(1),
        run_dir: PathBuf::from("/sys/vms/x"),
        manifest: manifest(1, 41, &key()),
    };
    check_adoption(&found, &key(), &expectation(), &host).unwrap();

    let refused = |expect: &AdoptionExpectation, host: &Host| {
        check_adoption(&found, &key(), expect, host)
            .unwrap_err()
            .to_string()
    };
    let mut lost_tail = expectation();
    lost_tail.generation = 4;
    assert!(refused(&lost_tail, &host).contains("another sandbox"));
    let mut engine = expectation();
    engine.io_engine = Some(IoEngine::Sync);
    assert!(refused(&engine, &host).contains("block engine"));
    let mut tracking = expectation();
    tracking.track_dirty_pages = Some(true);
    assert!(refused(&tracking, &host).contains("tracking"));
    let mut account = expectation();
    account.vmm_uid = Some(1_879_048_233);
    assert!(refused(&account, &host).contains("account"));
    host.uids.insert(41, 1_879_048_233);
    check_adoption(&found, &key(), &account, &host).unwrap();
    assert!(
        check_adoption(
            &found,
            &OwnerKey::from_bytes([2; 32]),
            &expectation(),
            &host
        )
        .is_err()
    );
    let mut exited = Host::default();
    exited.netns.insert(41, NETNS);
    assert!(refused(&expectation(), &exited).contains("not the manifest's"));
    let error = check_adoption(&found, &key(), &lost_tail, &host).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
}

#[test]
fn a_layered_memory_forces_tracking() {
    let mut host = Host::default();
    running(&mut host, 41);
    let mut m = manifest(1, 41, &key());
    m.memory = MemoryState::Layered {
        base: HostPath::new("/srv/base").unwrap(),
        top: None,
        devices: Vec::new(),
    };
    m.track_dirty_pages = Some(true);
    let found = DiscoveredVm {
        backend_id: id(1),
        run_dir: PathBuf::from("/x"),
        manifest: m,
    };
    check_adoption(&found, &key(), &expectation(), &host).unwrap();
}

#[test]
fn manifests_are_written_by_rename_and_scanned_back() {
    let system = tempfile::tempdir().unwrap();
    let vms = system.path().join("vms");
    let run = vms.join(id(1).to_string());
    std::fs::create_dir_all(&run).unwrap();
    std::fs::create_dir_all(vms.join("not-a-backend-id")).unwrap();
    std::fs::create_dir_all(vms.join(id(2).to_string())).unwrap();
    std::fs::write(vms.join(id(2).to_string()).join(POOL_MARKER_FILE), b"{}").unwrap();
    let m = manifest(1, 41, &key());
    write_owner_manifest(&run, &m).unwrap();
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(run.join(OWNER_MANIFEST_FILE))
            .unwrap()
            .permissions(),
    );
    assert_eq!(mode & 0o777, 0o600);
    assert!(!run.join("owner.json.tmp").exists());
    let entries = scan_run_dirs(&vms, "api.sock", &|_| Presence::Unknown).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].backend_id, id(1));
    assert_eq!(
        OwnerManifest::decode(entries[0].owner.as_ref().unwrap()).unwrap(),
        m
    );
    assert_eq!(entries[0].api_socket, Presence::NotThere);
    assert!(entries[1].owner.is_none() && entries[1].pool_marker.is_some());
    assert!(
        scan_run_dirs(&system.path().join("none"), "api.sock", &|_| {
            Presence::Unknown
        })
        .unwrap()
        .is_empty()
    );
    remove_run_dir(&run).unwrap();
    remove_run_dir(&run).unwrap();
    assert!(!run.exists());
}

#[test]
fn proc_texts_parse() {
    let stat =
        "4242 (fire cracker) S 1 4242 4242 0 -1 4194560 300 0 0 0 1 2 0 0 20 0 5 0 987654 1000 200";
    assert_eq!(parse_start_ticks(stat), Some(987654));
    assert_eq!(parse_start_ticks("1 (a) S"), None);
    assert_eq!(parse_start_ticks("garbage"), None);
    let status = "Name:\tfirecracker\nUid:\t1879048233\t1879048233\t1879048233\t1879048233\n";
    assert_eq!(parse_status_uid(status), Some(1_879_048_233));
    assert_eq!(parse_status_uid("Name: x\n"), None);
}

/// The Linux view reads this process's own `/proc` entries.
#[cfg(target_os = "linux")]
#[test]
fn the_proc_view_reads_this_process() {
    let pid = std::process::id();
    assert!(ProcFs.start_ticks(pid).is_some());
    assert!(ProcFs.process_netns(pid).is_some());
    assert!(ProcFs.process_uid(pid).is_some());
}

#[test]
fn a_gone_vm_s_run_directory_goes_with_the_framebuffer_its_link_names() {
    let system = tempfile::tempdir().unwrap();
    let display = system.path().join("displays");
    let own = display.join(id(1).to_string());
    std::fs::create_dir_all(&own).unwrap();
    let run = system.path().join("vms").join(id(1).to_string());
    std::fs::create_dir_all(run.join("vmm")).unwrap();
    let framebuffer = own.join("framebuffer");
    std::fs::write(&framebuffer, b"pixels").unwrap();
    std::os::unix::fs::symlink(
        &framebuffer,
        run.join(crate::jail::run_dir::FRAMEBUFFER_LINK),
    )
    .unwrap();
    let other = display.join(id(2).to_string());
    std::fs::create_dir_all(&other).unwrap();
    remove_run_dir(&run).unwrap();
    assert!(!run.exists());
    assert!(!own.exists(), "the framebuffer's memory is freed");
    assert!(other.exists());
    // A run directory whose framebuffer went first, or that has none, goes all the same.
    std::fs::create_dir_all(&run).unwrap();
    std::os::unix::fs::symlink(
        &framebuffer,
        run.join(crate::jail::run_dir::FRAMEBUFFER_LINK),
    )
    .unwrap();
    remove_run_dir(&run).unwrap();
    assert!(!run.exists());
    std::fs::create_dir_all(&run).unwrap();
    remove_run_dir(&run).unwrap();
    assert!(!run.exists());
    // Of another directory only the file goes.
    std::fs::create_dir_all(&run).unwrap();
    let framebuffer = other.join("framebuffer");
    std::fs::write(&framebuffer, b"pixels").unwrap();
    std::os::unix::fs::symlink(
        &framebuffer,
        run.join(crate::jail::run_dir::FRAMEBUFFER_LINK),
    )
    .unwrap();
    remove_run_dir(&run).unwrap();
    assert!(!framebuffer.exists() && other.exists());
}

#[test]
fn a_directory_that_cannot_be_read_hides_no_other_and_is_not_called_gone() {
    let system = tempfile::tempdir().unwrap();
    let vms = system.path().join("vms");
    for sequence in 1..=3 {
        std::fs::create_dir_all(vms.join(id(sequence).to_string())).unwrap();
    }
    write_owner_manifest(&vms.join(id(1).to_string()), &manifest(1, 41, &key())).unwrap();
    // Neither a manifest nor its absence: the read of a directory fails.
    for sequence in [2, 3] {
        std::fs::create_dir(vms.join(id(sequence).to_string()).join(OWNER_MANIFEST_FILE)).unwrap();
    }
    let entries = scan_run_dirs(&vms, "api.sock", &|backend| {
        if backend == id(3) {
            Presence::NotThere
        } else {
            Presence::Unknown
        }
    })
    .unwrap();
    let mut host = Host::default();
    running(&mut host, 41);
    let found = classify(entries, &key(), &host).unwrap();
    assert_eq!(found.owned.len(), 1);
    assert_eq!(found.unowned.len(), 1);
    assert_eq!(found.unowned[0].backend_id, id(2));
    assert!(
        matches!(&found.unowned[0].reason, UnownedReason::InDoubt(why) if why.contains(OWNER_MANIFEST_FILE)),
        "{:?}",
        found.unowned[0].reason
    );
    // The kernel says that no process of this one is left: what its files say does not matter.
    assert_eq!(found.gone.len(), 1);
    assert_eq!(found.gone[0].backend_id, id(3));
}

#[test]
fn a_live_leaf_without_a_file_is_a_start_that_was_cut_off() {
    let mut started = entry(1, None, false);
    started.process = Presence::There;
    let mut unseen = entry(2, None, false);
    unseen.api_socket = Presence::Unknown;
    let mut ended = entry(3, None, false);
    ended.process = Presence::NotThere;
    let found = classify(vec![started, unseen, ended], &key(), &Host::default()).unwrap();
    let reasons: Vec<_> = found
        .unowned
        .iter()
        .map(|vmm| (vmm.backend_id, vmm.reason.clone()))
        .collect();
    assert_eq!(reasons.len(), 2, "{reasons:?}");
    assert_eq!(reasons[0], (id(1), UnownedReason::NoManifest));
    assert!(matches!(&reasons[1], (backend, UnownedReason::InDoubt(_)) if *backend == id(2)));
    assert_eq!(found.gone[0].backend_id, id(3));
}

/// A VMM whose API thread is stuck accepts nothing: its listener's queue fills, and a look that
/// waits for a place in it would wait for ever.
#[test]
fn a_listener_that_accepts_nothing_is_seen_at_once() {
    use rustix::net::{AddressFamily, SocketAddrUnix, SocketType, bind, listen, socket};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("api.sock");
    let listener = socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
    bind(&listener, &SocketAddrUnix::new(&path).unwrap()).unwrap();
    listen(&listener, 1).unwrap();
    let started = Instant::now();
    // Off Linux a full queue refuses, as no listener does.
    let looks = if cfg!(target_os = "linux") { 8 } else { 1 };
    for look in 0..looks {
        assert_eq!(listens(&path), Presence::There, "look {look}");
    }
    assert!(started.elapsed() < Duration::from_secs(5));
    drop(listener);
    assert_eq!(listens(&path), Presence::NotThere);
    assert_eq!(listens(&dir.path().join("none")), Presence::NotThere);
    std::fs::write(dir.path().join("file"), b"").unwrap();
    assert_ne!(listens(&dir.path().join("file")), Presence::There);
}

#[test]
fn a_vmm_is_ended_nameless_only_while_no_file_names_it() {
    let system = tempfile::tempdir().unwrap();
    let run = system.path().join("vms").join(id(1).to_string());
    let leaf = CgroupLeaf::at(system.path().join("leaf"));
    std::fs::create_dir_all(&run).unwrap();
    std::fs::create_dir_all(leaf.path()).unwrap();
    let end = || end_nameless(&leaf, &run, Duration::from_millis(20));
    for file in [POOL_MARKER_FILE, OWNER_MANIFEST_FILE] {
        std::fs::write(run.join(file), b"{").unwrap();
        assert!(end().unwrap_err().to_string().contains(file));
        std::fs::remove_file(run.join(file)).unwrap();
    }
    assert!(
        !leaf.path().join("cgroup.kill").exists(),
        "nothing was sent"
    );
    // A process that outlives its kill keeps the directory.
    std::fs::write(leaf.path().join("cgroup.events"), "populated 1\nfrozen 0\n").unwrap();
    assert_eq!(leaf.process(), Presence::There);
    let error = end().unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
    assert!(run.exists() && leaf.path().join("cgroup.kill").exists());
    std::fs::write(leaf.path().join("cgroup.events"), "populated 0\nfrozen 0\n").unwrap();
    end().unwrap();
    assert!(!run.exists());
    std::fs::remove_dir_all(leaf.path()).unwrap();
    assert_eq!(leaf.process(), Presence::NotThere);
}

/// What the look at a dense node costs, written out: it is one thread's work.
#[test]
fn two_thousand_run_directories_are_looked_at() {
    let system = tempfile::tempdir().unwrap();
    let vms = system.path().join("vms");
    for sequence in 1..=2000 {
        let run = vms.join(id(sequence).to_string());
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(run.join(OWNER_MANIFEST_FILE), b"{}").unwrap();
    }
    let started = Instant::now();
    let entries = scan_run_dirs(&vms, "api.sock", &|_| Presence::Unknown).unwrap();
    eprintln!("2,000 run directories: {:?}", started.elapsed());
    assert_eq!(entries.len(), 2000);
}
