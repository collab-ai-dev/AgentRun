//! Declarations and identities for this crate's unit tests.

use std::collections::BTreeMap;

use agentrun_domain::{GuestPath, MountAccess, ProviderName, Volume};
use agentrun_identity::{MountSessionId, SandboxId};
use agentrun_vmm_ir::HostPath;

use crate::declaration::{
    Declaration, DeclarationFields, ExternalSocket, HostDirectory, InBandMount, MountName,
    ProviderMount, ScratchFs, ScratchSpec, SnapshotPolicy, Source,
};

pub(crate) fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

/// Another sandbox of the same tenant.
pub(crate) fn sibling() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v8-n9x8y7w6").unwrap()
}

/// A sandbox of another tenant.
pub(crate) fn foreign() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c4-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

pub(crate) fn name(text: &str) -> MountName {
    MountName::parse(text).unwrap()
}

pub(crate) fn guest(text: &str) -> GuestPath {
    GuestPath::parse(text).unwrap()
}

pub(crate) fn host(text: &str) -> HostPath {
    HostPath::new(text).unwrap()
}

pub(crate) fn provider(text: &str) -> ProviderName {
    ProviderName::parse(text).unwrap()
}

pub(crate) fn volume(text: &str) -> Volume {
    Volume::parse(text).unwrap()
}

pub(crate) fn fields(mount: &str, path: &str, source: Source) -> DeclarationFields {
    DeclarationFields {
        name: name(mount),
        guest_path: guest(path),
        source,
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    }
}

pub(crate) fn scratch(mount: &str, path: &str, size_bytes: u64) -> Declaration {
    Declaration::new(fields(
        mount,
        path,
        Source::Ephemeral(ScratchSpec {
            keeps_versions: false,
            from_version: None,
            size_bytes,
            fs: ScratchFs::Ext4,
            owner: None,
            mode: None,
        }),
    ))
    .unwrap()
}

pub(crate) fn live_source(name: &str, vol: &str, access: MountAccess) -> Source {
    Source::Provider(ProviderMount {
        provider: provider(name),
        volume: volume(vol),
        subpath: None,
        secret_ref: None,
        access,
    })
}

pub(crate) fn live(mount: &str, path: &str, vol: &str, access: MountAccess) -> Declaration {
    Declaration::new(fields(mount, path, live_source("s3", vol, access))).unwrap()
}

pub(crate) fn host_directory(
    mount: &str,
    path: &str,
    dir: &str,
    access: MountAccess,
) -> Declaration {
    Declaration::new(fields(
        mount,
        path,
        Source::HostDirectory(HostDirectory {
            path: host(dir),
            access,
        }),
    ))
    .unwrap()
}

pub(crate) fn socket(mount: &str, path: &str, socket: &str, access: MountAccess) -> Declaration {
    Declaration::new(fields(
        mount,
        path,
        Source::ExternalSocket(ExternalSocket {
            socket_path: host(socket),
            export_id: None,
            access,
        }),
    ))
    .unwrap()
}

pub(crate) fn in_band(mount: &str, path: &str) -> Declaration {
    Declaration::new(fields(
        mount,
        path,
        Source::InBand(InBandMount {
            provider: provider("gcsfuse"),
            volume: volume("bucket"),
            options: BTreeMap::from([("implicit-dirs".to_string(), "true".to_string())]),
        }),
    ))
    .unwrap()
}

// ---------------------------------------------------------------- a plane over fakes

use std::collections::BTreeMap as Map;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_vmm_ir::CapabilityMatrix;
use parking_lot::{Condvar, Mutex};

use crate::credential::Credentials;
use crate::declaration::ScratchFs as Fs;
use crate::ledger::MemoryLedger;
use crate::metrics::MountMetrics;
use crate::plane::{MountPlane, PlaneSettings};
use crate::provider::{
    AcquireDisposition, AcquireRequest, Health, LiveProviderSpec, Provider, Providers, Release,
};
use crate::scratch::{BaseFormatter, GIB, ScratchBases, SparseDeltas};
use crate::session::{Endpoint, SessionRecord};

/// A formatter that writes nothing: the base stays a sparse file of zeros.
#[derive(Debug, Default)]
pub(crate) struct NoFormat;

impl BaseFormatter for NoFormat {
    fn format(&self, _fs: Fs, _file: &Path) -> std::result::Result<(), String> {
        Ok(())
    }
}

fn fake_error(message: String) -> BoxError {
    BoxError::new(
        crate::error::InvalidSnafu {
            what: "the fake provider's call",
            reason: message,
        }
        .build(),
    )
}

/// A live mount provider whose servers are ports in a map.
#[derive(Debug)]
pub(crate) struct FakeLive {
    next_port: AtomicU16,
    pub(crate) servers: Mutex<Map<MountSessionId, u16>>,
    pub(crate) acquires: AtomicUsize,
    pub(crate) releases: Mutex<Vec<MountSessionId>>,
    pub(crate) credentials: Mutex<Vec<Vec<u8>>>,
    /// The next acquire fails with this text; `true` starts the server anyway.
    pub(crate) fail_next: Mutex<Option<(String, bool)>>,
    pub(crate) disposition: Mutex<Option<AcquireDisposition>>,
    pub(crate) health: Mutex<Option<Health>>,
    pub(crate) probe_delay: Mutex<Option<Duration>>,
    pub(crate) fail_release: Mutex<bool>,
    /// The sessions whose release alone fails.
    pub(crate) fail_release_of: Mutex<Vec<MountSessionId>>,
    /// The credential whose servers cannot send what they owe: the store refuses it.
    pub(crate) ended_credential: Mutex<Option<Vec<u8>>>,
    /// Each acquire fails, and says that the request is at fault.
    pub(crate) refuse_credential: Mutex<bool>,
    /// What each session's store lacks where no server runs: a release answers it, and an
    /// acquire takes it up.
    pub(crate) owes: Mutex<Map<MountSessionId, u64>>,
    /// A server that starts again listens where the last one did.
    pub(crate) keeps_port: Mutex<bool>,
    /// The calls of release, whatever they answered.
    pub(crate) release_calls: AtomicUsize,
    /// No acquire answers before this many are inside it at once.
    pub(crate) together: AtomicUsize,
    inside: Mutex<usize>,
    arrived: Condvar,
}

impl Default for FakeLive {
    fn default() -> Self {
        FakeLive {
            next_port: AtomicU16::new(30_000),
            servers: Mutex::new(Map::new()),
            acquires: AtomicUsize::new(0),
            releases: Mutex::new(Vec::new()),
            credentials: Mutex::new(Vec::new()),
            fail_next: Mutex::new(None),
            disposition: Mutex::new(None),
            health: Mutex::new(None),
            probe_delay: Mutex::new(None),
            fail_release: Mutex::new(false),
            fail_release_of: Mutex::new(Vec::new()),
            ended_credential: Mutex::new(None),
            refuse_credential: Mutex::new(false),
            owes: Mutex::new(Map::new()),
            keeps_port: Mutex::new(false),
            release_calls: AtomicUsize::new(0),
            together: AtomicUsize::new(1),
            inside: Mutex::new(0),
            arrived: Condvar::new(),
        }
    }
}

impl FakeLive {
    fn port(&self) -> u16 {
        self.next_port.fetch_add(1, Ordering::SeqCst)
    }

    /// Waits until as many acquires are inside as have to be: `false` where they did not come.
    pub(crate) fn wait_for_the_others(&self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut inside = self.inside.lock();
        *inside += 1;
        self.arrived.notify_all();
        while *inside < self.together.load(Ordering::SeqCst) {
            if self.arrived.wait_until(&mut inside, deadline).timed_out() {
                return false;
            }
        }
        true
    }

    pub(crate) fn running(&self) -> usize {
        self.servers.lock().len()
    }
}

impl Provider for FakeLive {
    fn acquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        self.acquires.fetch_add(1, Ordering::SeqCst);
        if let Some(credential) = request.credential {
            self.credentials.lock().push(credential.expose().to_vec());
        }
        if !self.wait_for_the_others() {
            return Err(fake_error("the other acquires never came".to_string()));
        }
        let id = request.session.id.clone();
        if let Some((message, applied)) = self.fail_next.lock().take() {
            if applied {
                let port = self.port();
                self.servers.lock().insert(id, port);
            }
            return Err(fake_error(message));
        }
        if *self.refuse_credential.lock() {
            return Err(fake_error("the store refuses the credential".to_string()));
        }
        self.owes.lock().remove(&id);
        let mut servers = self.servers.lock();
        let port = match servers.get(&id) {
            Some(port) => *port,
            None => {
                let port = self.port();
                servers.insert(id, port);
                port
            }
        };
        Ok(Endpoint::NfsServer { port })
    }

    fn disposition(
        &self,
        session: &SessionRecord,
    ) -> std::result::Result<AcquireDisposition, BoxError> {
        if let Some(disposition) = self.disposition.lock().clone() {
            return Ok(disposition);
        }
        Ok(match self.servers.lock().get(&session.id) {
            Some(port) => AcquireDisposition::Applied(Endpoint::NfsServer { port: *port }),
            None => AcquireDisposition::NotApplied,
        })
    }

    fn probe(&self, session: &SessionRecord) -> std::result::Result<Health, BoxError> {
        if let Some(delay) = *self.probe_delay.lock() {
            std::thread::sleep(delay);
        }
        if let Some(health) = *self.health.lock() {
            return Ok(health);
        }
        Ok(
            match (self.servers.lock().get(&session.id), &session.endpoint) {
                (Some(port), Some(Endpoint::NfsServer { port: recorded })) if port == recorded => {
                    Health::Healthy
                }
                (Some(_), _) => Health::Stale,
                (None, _) => Health::Missing,
            },
        )
    }

    fn reacquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        if let Some((message, _)) = self.fail_next.lock().take() {
            return Err(fake_error(message));
        }
        if let Some(credential) = request.credential {
            self.credentials.lock().push(credential.expose().to_vec());
        }
        *self.health.lock() = None;
        let port = match &request.session.endpoint {
            Some(Endpoint::NfsServer { port }) if *self.keeps_port.lock() => *port,
            _ => self.port(),
        };
        self.servers.lock().insert(request.session.id.clone(), port);
        Ok(Endpoint::NfsServer { port })
    }

    fn release(
        &self,
        session: &SessionRecord,
        _deadline: Instant,
    ) -> std::result::Result<Release, BoxError> {
        self.release_calls.fetch_add(1, Ordering::SeqCst);
        if *self.fail_release.lock() || self.fail_release_of.lock().contains(&session.id) {
            let failed = crate::error::EndpointSnafu {
                endpoint: "the store",
                reason: "the upload failed",
            };
            return Err(BoxError::new(failed.build()));
        }
        let ended = self.ended_credential.lock();
        if ended.is_some() && ended.as_ref() == self.credentials.lock().last() {
            return Err(fake_error("the store refuses the credential".to_string()));
        }
        if let Some(changes) = self.owes.lock().get(&session.id) {
            return Ok(Release::Owes { changes: *changes });
        }
        self.servers.lock().remove(&session.id);
        self.releases.lock().push(session.id.clone());
        Ok(Release::Done)
    }
}

/// An exporter that answers one socket for every directory.
#[derive(Debug)]
pub(crate) struct FakeExporter {
    pub(crate) socket: HostPath,
    pub(crate) releases: AtomicUsize,
    /// Whether the daemon ended (a device it served detached): its probe answers it missing.
    pub(crate) ended: std::sync::atomic::AtomicBool,
    pub(crate) reacquires: AtomicUsize,
}

impl Provider for FakeExporter {
    fn acquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        match request.inner {
            Some(Endpoint::Directory { .. }) => Ok(Endpoint::Socket {
                path: self.socket.clone(),
            }),
            _ => Err(fake_error("no directory under the exporter".to_string())),
        }
    }

    fn disposition(&self, _: &SessionRecord) -> std::result::Result<AcquireDisposition, BoxError> {
        Ok(AcquireDisposition::Applied(Endpoint::Socket {
            path: self.socket.clone(),
        }))
    }

    fn probe(&self, _: &SessionRecord) -> std::result::Result<Health, BoxError> {
        if self.ended.load(Ordering::SeqCst) {
            Ok(Health::Missing)
        } else {
            Ok(Health::Healthy)
        }
    }

    fn reacquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        let endpoint = self.acquire(request)?;
        self.reacquires.fetch_add(1, Ordering::SeqCst);
        self.ended.store(false, Ordering::SeqCst);
        Ok(endpoint)
    }

    fn release(
        &self,
        _: &SessionRecord,
        _deadline: Instant,
    ) -> std::result::Result<Release, BoxError> {
        self.releases.fetch_add(1, Ordering::SeqCst);
        Ok(Release::Done)
    }
}

/// A plane over a memory ledger, fake providers and a temporary directory.
pub(crate) struct Fixture {
    pub(crate) dir: tempfile::TempDir,
    pub(crate) ledger: Arc<MemoryLedger>,
    pub(crate) live: Arc<FakeLive>,
    pub(crate) exporter: Arc<FakeExporter>,
    pub(crate) plane: MountPlane,
    pub(crate) metrics: &'static MountMetrics,
}

impl Fixture {
    pub(crate) fn new(matrix: CapabilityMatrix, max_mounts: u32) -> Self {
        Fixture::build(matrix, max_mounts, false)
    }

    pub(crate) fn node_local(matrix: CapabilityMatrix, max_mounts: u32) -> Self {
        Fixture::build(matrix, max_mounts, true)
    }

    fn build(matrix: CapabilityMatrix, max_mounts: u32, node_local: bool) -> Self {
        let dir = tempfile::Builder::new().prefix("mp").tempdir().unwrap();
        let ledger = Arc::new(MemoryLedger::new());
        let live = Arc::new(FakeLive::default());
        let exporter = Arc::new(FakeExporter {
            socket: HostPath::from_path(&dir.path().join("exp.sock")).unwrap(),
            releases: AtomicUsize::new(0),
            ended: std::sync::atomic::AtomicBool::new(false),
            reacquires: AtomicUsize::new(0),
        });
        let credentials = dir.path().join("credentials");
        let tenant = credentials.join(sandbox().tenant().as_str());
        std::fs::create_dir_all(&tenant).unwrap();
        let key = tenant.join("key");
        std::fs::write(&key, b"secret=hunter2-hunter2\n").unwrap();
        std::fs::set_permissions(&key, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let mut fixture = Fixture {
            plane: Fixture::plane(
                dir.path(),
                &ledger,
                &live,
                &exporter,
                &matrix,
                max_mounts,
                node_local,
            ),
            dir,
            ledger,
            live,
            exporter,
            metrics: &crate::metrics::METRICS,
        };
        fixture.metrics = fixture.plane.metrics;
        fixture
    }

    /// A plane of a node that started again: the same ledger and servers, and nothing in
    /// memory.
    pub(crate) fn restarted(&self, max_mounts: u32) -> MountPlane {
        Fixture::plane(
            self.dir.path(),
            &self.ledger,
            &self.live,
            &self.exporter,
            self.plane.matrix(),
            max_mounts,
            false,
        )
    }

    fn plane(
        dir: &Path,
        ledger: &Arc<MemoryLedger>,
        live: &Arc<FakeLive>,
        exporter: &Arc<FakeExporter>,
        matrix: &CapabilityMatrix,
        max_mounts: u32,
        node_local: bool,
    ) -> MountPlane {
        let bases = Arc::new(ScratchBases::new(
            HostPath::from_path(&dir.join("scratch-bases")).unwrap(),
            Arc::new(NoFormat),
        ));
        let providers = Providers::new(bases)
            .with_exporter(Arc::clone(exporter) as Arc<dyn Provider>)
            .with_live(
                provider("s3"),
                LiveProviderSpec {
                    driver: "s3".to_string(),
                    max_mounts,
                    node_local,
                },
                Arc::clone(live) as Arc<dyn Provider>,
            );
        let metrics: &'static MountMetrics = Box::leak(Box::new(MountMetrics::new()));
        let mut settings =
            PlaneSettings::new(HostPath::from_path(&dir.join("deltas")).unwrap(), 100 * GIB);
        settings.reconcile_budget = Duration::from_secs(2);
        settings.host_paths = vec![shared_directory(dir)];
        MountPlane::new(
            Arc::clone(ledger) as Arc<dyn crate::ledger::MountLedger>,
            providers,
            Credentials::new(Some(dir.join("credentials"))),
            Arc::new(SparseDeltas),
            matrix.clone(),
            settings,
        )
        .with_metrics(metrics)
    }
}

/// The one directory of the host that a fixture's plane lets a sandbox mount.
fn shared_directory(dir: &Path) -> HostPath {
    HostPath::from_path(&dir.join("shared")).unwrap()
}

impl Fixture {
    /// The path of the directory that a sandbox may mount, made where it is missing.
    pub(crate) fn shared(&self) -> String {
        let shared = shared_directory(self.dir.path());
        std::fs::create_dir_all(shared.as_path()).unwrap();
        shared.to_string()
    }
}

/// Writes the program `text` at `path`, for a test that runs it. A child process holds the file while
/// it is written: held by this process, whose other tests fork at any moment, the file could still be
/// open for writing in one of their children when the program is to run ("Text file busy").
pub(crate) fn write_program(path: &Path, text: &str) {
    use std::io::Write as _;
    let mut writer = std::process::Command::new("/bin/sh")
        .args(["-c", "cat > \"$0\" && chmod 755 \"$0\""])
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = writer.stdin.take().unwrap();
    to.write_all(text.as_bytes()).unwrap();
    drop(to);
    assert!(writer.wait().unwrap().success());
}
