//! The node's live mount provider over the real mount server binary (`agentrund mount-server`)
//! and a fake S3 store: the plane's first acquire starts the daemon; a restarted node adopts the
//! daemon and its sessions as they run; a daemon killed with a write its store never saw leaves its
//! session's journal, which the reconciliation's reacquire adopts, and the write reaches the store
//! at the release. A daemon that dies under a guest is started again, and the guest goes on with
//! the files it has open. A sandbox that ends while the daemon is dead or stopped loses no write,
//! and leaves no server.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agentrun_daemon::mounts::{LiveProviders, ServerProviders, UnformattedBases, mount_server_dir};
use agentrun_domain::{GuestPath, MountAccess, ProviderName, Volume};
use agentrun_identity::{ExecutionGeneration, OperationId, SandboxId, Tenancy};
use agentrun_mount_server::client::{Client, Watched, probe};
use agentrun_mount_server::fake_s3::FakeS3;
use agentrun_mount_server::test_nfs::Nfs;
use agentrun_mounts::credential::Credentials;
use agentrun_mounts::declaration::{ProviderMount, SecretRef, SnapshotPolicy};
use agentrun_mounts::scratch::SparseDeltas;
use agentrun_mounts::{
    AdmissionRequest, Declaration, DeclarationFields, LiveFsCapture, LiveProviderSpec,
    MemoryLedger, MountLedger, MountName, MountPlane, PlaneSettings, Providers, RemountGeneration,
    ScratchBases, Source, StartKind,
};
use agentrun_node_config::{MountProvider, ProviderKind};
use agentrun_vmm_ir::{CapabilityMatrix, GuestOs, HostPath};

const BINARY: &str = env!("CARGO_BIN_EXE_agentrund");

/// The time one release has here: long enough to start the daemon again and to upload a line.
const RELEASE_BUDGET: Duration = Duration::from_secs(5);

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn settings(s3: &FakeS3) -> MountProvider {
    MountProvider {
        kind: ProviderKind::S3,
        max_mounts: 4,
        server: BINARY.into(),
        endpoint: s3.endpoint(),
        region: None,
        product: None,
        cache_max_bytes: Some(16 << 20),
        file_mode: None,
        keep_attributes: None,
    }
}

/// A plane of the node whose system directory is `system`, over `ledger`.
fn plane(root: &Path, s3: &FakeS3, ledger: Arc<MemoryLedger>) -> MountPlane {
    let lake = ProviderName::parse("lake").unwrap();
    let provider = ServerProviders::new(mount_server_dir(&root.join("system")))
        .provider(&lake, &settings(s3))
        .unwrap();
    let mut plane_settings =
        PlaneSettings::new(HostPath::from_path(&root.join("deltas")).unwrap(), 8 << 30);
    plane_settings.release_budget = RELEASE_BUDGET;
    let mut matrix = CapabilityMatrix::simulated();
    matrix.backend = agentrun_vmm_ir::Backend::Firecracker;
    MountPlane::new(
        ledger,
        Providers::new(Arc::new(ScratchBases::new(
            HostPath::from_path(&root.join("bases")).unwrap(),
            Arc::new(UnformattedBases),
        )))
        .with_live(
            lake,
            LiveProviderSpec {
                driver: "s3".into(),
                max_mounts: 4,
                node_local: false,
            },
            provider,
        ),
        Credentials::new(Some(root.join("credentials"))),
        Arc::new(SparseDeltas),
        matrix,
        plane_settings,
    )
}

fn declaration() -> Declaration {
    Declaration::new(DeclarationFields {
        name: MountName::parse("data").unwrap(),
        guest_path: GuestPath::parse("/data").unwrap(),
        source: Source::Provider(ProviderMount {
            provider: ProviderName::parse("lake").unwrap(),
            volume: Volume::parse("lake-volume").unwrap(),
            subpath: None,
            secret_ref: Some(SecretRef::parse("key").unwrap()),
            access: MountAccess::Exclusive,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap()
}

/// The server port of the sandbox's one live mount, its mount set up.
fn set_up(plane: &MountPlane) -> u16 {
    let declaration = declaration();
    let admitted = plane
        .admit(&AdmissionRequest {
            sandbox: sandbox(),
            start: StartKind::Boot,
            template: &[],
            request: std::slice::from_ref(&declaration),
            live_fs: Some(LiveFsCapture::DetachOnPause),
            os: GuestOs::Linux,
            networked: true,
            unattended: agentrun_mounts::Unattended::default(),
        })
        .unwrap();
    plane.prepare(sandbox(), &admitted.set).unwrap();
    plane.acquire(sandbox(), OperationId::new_create()).unwrap();
    let armed = plane
        .arm(
            sandbox(),
            RemountGeneration::new(Tenancy(1), ExecutionGeneration(1)),
        )
        .unwrap();
    armed.forwards[0].server_port
}

fn kill(pid: u32) {
    signal(pid, "-KILL");
}

fn signal(pid: u32, signal: &str) {
    let status = std::process::Command::new("kill")
        .args([signal, &pid.to_string()])
        .status()
        .unwrap();
    assert!(status.success());
}

/// Waits until `done`, for at most 20 s.
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "{what}: not in time");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Writes the credential file of [`declaration`]'s reference.
fn give_credential(root: &Path, s3: &FakeS3) {
    let tenant = root.join("credentials").join(sandbox().tenant().as_str());
    std::fs::create_dir_all(&tenant).unwrap();
    std::fs::write(tenant.join("key"), s3.credential()).unwrap();
    std::fs::set_permissions(
        tenant.join("key"),
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )
    .unwrap();
}

fn write_through(port: u16, name: &str, bytes: &[u8]) {
    let mut nfs = Nfs::connect(port);
    let root = nfs.mount_root();
    let file = nfs.create(&root, name).unwrap();
    nfs.write(&file, 0, bytes).unwrap();
}

fn places(plane: &MountPlane) -> u32 {
    plane.room().held(&ProviderName::parse("lake").unwrap())
}

/// A short root: the control socket's path is bounded.
fn short_root() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("ms")
        .tempdir_in("/tmp")
        .unwrap()
}

#[test]
fn the_provider_starts_the_daemon_a_restart_adopts_it_and_a_killed_daemon_s_writes_are_adopted() {
    let root = short_root();
    let s3 = FakeS3::start("lake-volume", "AKBINARYTEST");
    give_credential(root.path(), &s3);
    let ledger = Arc::new(MemoryLedger::new());
    let first = plane(root.path(), &s3, Arc::clone(&ledger));
    first.reconcile(&|_| false).unwrap();
    // The first acquire starts the daemon from the provider's binary.
    let port = set_up(&first);
    let client = Client::new(mount_server_dir(&root.path().join("system")), BINARY);
    let daemon = client.hello().expect("the provider started the daemon");
    let mut nfs = Nfs::connect(port);
    let root_handle = nfs.mount_root();
    let file = nfs.create(&root_handle, "first.txt").unwrap();
    nfs.write(&file, 0, b"before the node restarted").unwrap();
    drop(nfs);

    // A restarted node: a new plane over the same ledger adopts the daemon as it runs.
    drop(first);
    let second = plane(root.path(), &s3, Arc::clone(&ledger));
    let report = second.reconcile(&|_| true).unwrap();
    assert_eq!(client.hello().unwrap(), daemon, "the same daemon serves on");
    assert!(probe(port, Duration::from_secs(2)), "{report:?}");

    // The daemon dies with a write the store never saw.
    let mut nfs = Nfs::connect(port);
    let root_handle = nfs.mount_root();
    let file = nfs.create(&root_handle, "second.txt").unwrap();
    nfs.write(&file, 0, b"held when the daemon was killed")
        .unwrap();
    drop(nfs);
    kill(daemon.pid);
    wait("the daemon's end", || client.hello().is_err());
    assert_eq!(s3.get("second.txt"), None);

    // The reconciliation finds the server missing with no VM holding it, and reacquires it: the
    // provider starts a daemon again, which adopts the session's journal.
    let report = second.reconcile(&|_| false).unwrap();
    let restarted = client.hello().expect("the reacquire started a daemon");
    assert_ne!(restarted.pid, daemon.pid);
    let sessions = ledger.sessions().unwrap();
    assert_eq!(sessions.len(), 1, "{report:?}");
    let Some(agentrun_mounts::Endpoint::NfsServer { port: again }) = sessions[0].endpoint else {
        panic!("no endpoint: {sessions:?}");
    };
    let mut nfs = Nfs::connect(again);
    let root_handle = nfs.mount_root();
    let file = nfs.lookup(&root_handle, "second.txt").unwrap();
    assert_eq!(
        nfs.read(&file, 0, 100).unwrap(),
        b"held when the daemon was killed"
    );
    drop(nfs);

    // The release sends both writes to the store and stops the server.
    second.teardown(sandbox()).unwrap();
    assert_eq!(s3.get("first.txt").unwrap(), b"before the node restarted");
    assert_eq!(
        s3.get("second.txt").unwrap(),
        b"held when the daemon was killed"
    );
    assert!(!probe(again, Duration::from_millis(300)));
    // No file of the server's directory holds the credential.
    let text = String::from_utf8_lossy(
        &std::process::Command::new("grep")
            .args(["-rl", "fake-secret-AKBINARYTEST"])
            .arg(mount_server_dir(&root.path().join("system")))
            .output()
            .unwrap()
            .stdout,
    )
    .into_owned();
    assert!(text.is_empty(), "{text}");
    kill(restarted.pid);
}

#[test]
fn a_guest_goes_on_with_its_open_files_after_the_daemon_was_killed_under_it() {
    let root = short_root();
    let s3 = FakeS3::start("lake-volume", "AKUNDERTEST");
    s3.put("dir/listed.txt", b"of the store");
    give_credential(root.path(), &s3);
    let ledger = Arc::new(MemoryLedger::new());
    let plane = plane(root.path(), &s3, Arc::clone(&ledger));
    plane.reconcile(&|_| false).unwrap();
    let port = set_up(&plane);
    plane.activate(sandbox()).unwrap();
    let client = Arc::new(Client::new(
        mount_server_dir(&root.path().join("system")),
        BINARY,
    ));
    let mut nfs = Nfs::connect(port);
    let top = nfs.mount_root();
    let made = nfs.create(&top, "made.txt").unwrap();
    nfs.write(&made, 0, b"one ").unwrap();
    let dir = nfs.lookup(&top, "dir").unwrap();
    let listed = nfs.lookup(&dir, "listed.txt").unwrap();

    assert_eq!(client.await_end(Duration::from_millis(50)), Watched::Serves);
    let watcher = Arc::clone(&client);
    let watched = std::thread::spawn(move || watcher.await_end(Duration::from_secs(20)));
    let daemon = client.hello().unwrap();
    kill(daemon.pid);
    assert_eq!(watched.join().unwrap(), Watched::Ended);
    let revival = plane.revive_servers().unwrap();
    assert_eq!((revival.started, revival.down), (1, 0));
    assert!(plane.take_moved().is_empty(), "it listens where it did");

    // The guest's client connects again and sends what it has under the handles it holds.
    let mut nfs = Nfs::connect(port);
    nfs.write(&made, 4, b"two").unwrap();
    assert_eq!(nfs.read(&made, 0, 100).unwrap(), b"one two");
    assert_eq!(nfs.read(&listed, 0, 100).unwrap(), b"of the store");
    assert_eq!(nfs.lookup(&top, "made.txt").unwrap(), made);
    drop(nfs);
    plane.teardown(sandbox()).unwrap();
    assert_eq!(s3.get("made.txt").unwrap(), b"one two");
    let again = client.hello().unwrap();
    assert_ne!(again.pid, daemon.pid);
    kill(again.pid);
    wait("the daemon's end", || client.hello().is_err());
    assert_eq!(client.await_end(Duration::from_millis(50)), Watched::Absent);
}

#[test]
fn a_sandbox_that_ends_while_the_daemon_is_dead_loses_no_write_and_leaves_no_server() {
    let root = short_root();
    let s3 = FakeS3::start("lake-volume", "AKDEADTEST");
    give_credential(root.path(), &s3);
    let ledger = Arc::new(MemoryLedger::new());
    let plane = plane(root.path(), &s3, Arc::clone(&ledger));
    plane.reconcile(&|_| false).unwrap();
    let port = set_up(&plane);
    write_through(port, "owed.txt", b"held when the daemon was killed");
    let client = Client::new(mount_server_dir(&root.path().join("system")), BINARY);
    let daemon = client.hello().unwrap();
    kill(daemon.pid);
    wait("the daemon's end", || client.hello().is_err());
    assert_eq!(s3.get("owed.txt"), None);

    // The sandbox's end starts a daemon, whose server takes the write up, sends it and stops.
    let teardown = plane.teardown(sandbox()).unwrap();
    assert_eq!(teardown.released.len(), 1, "{teardown:?}");
    assert_eq!(
        s3.get("owed.txt").unwrap(),
        b"held when the daemon was killed"
    );
    assert!(ledger.sessions().unwrap().is_empty());
    assert_eq!(places(&plane), 0);
    let restarted = client.hello().unwrap();
    assert_ne!(restarted.pid, daemon.pid);
    kill(restarted.pid);
}

#[test]
fn a_sandbox_that_ends_while_the_daemon_is_stopped_is_released_once_it_goes_on() {
    let root = short_root();
    let s3 = FakeS3::start("lake-volume", "AKSTOPTEST");
    give_credential(root.path(), &s3);
    let ledger = Arc::new(MemoryLedger::new());
    let plane = Arc::new(plane(root.path(), &s3, Arc::clone(&ledger)));
    plane.finish_in_background();
    plane.reconcile(&|_| false).unwrap();
    let port = set_up(&plane);
    write_through(port, "late.txt", b"written before the daemon stopped");
    let client = Client::new(mount_server_dir(&root.path().join("system")), BINARY);
    let daemon = client.hello().unwrap();
    signal(daemon.pid, "-STOP");
    let asked = std::time::Instant::now();
    let teardown = plane.teardown(sandbox()).unwrap();
    assert!(
        asked.elapsed() < RELEASE_BUDGET + Duration::from_secs(2),
        "the teardown took {:?}",
        asked.elapsed()
    );
    assert_eq!(teardown.failed.len(), 1, "{teardown:?}");
    assert_eq!(places(&plane), 1, "its server is still there");
    assert!(plane.is_finishing());

    signal(daemon.pid, "-CONT");
    wait("the end of the owed release", || !plane.is_finishing());
    assert_eq!(
        s3.get("late.txt").unwrap(),
        b"written before the daemon stopped"
    );
    assert!(!probe(port, Duration::from_millis(300)));
    assert!(ledger.sessions().unwrap().is_empty());
    assert_eq!(places(&plane), 0);
    assert_eq!(client.hello().unwrap(), daemon, "the same daemon serves on");
    kill(daemon.pid);
}
