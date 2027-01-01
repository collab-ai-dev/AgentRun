//! The toolkit push owner: the tools images, guest kernels and toolkit images a cell pushes,
//! held ahead of any start that names them, and the files nothing keeps any more let go.
//!
//! Each accepted push replaces the owner's set. Of the push's tools images and of the tools its
//! template targets pin, the node holds those of its guests' architecture, and of the kernels
//! those of that architecture and of its backend; a file whose release names no copy at the
//! origin is booted only from the pool and never fetched. It holds every pushed toolkit image.
//! Files are held one at a time, tools images first, each through the fetch a start makes, so a
//! file held whole is not fetched again. A file named again keeps where it stood; a failed hold
//! is tried again 5 s later, doubling to 5 minutes.
//!
//! Once every file of an accepted push has been tried, and every 10 minutes after, the owner
//! evicts what has stayed an hour and nothing keeps: from the tools pool every file that no
//! image or kernel of the push names (of any architecture or backend), that no template target
//! pins, that is not the node's configured drive and that no sandbox row of the node names; from
//! the toolkits directory every image the push does not name and no sandbox row names. A push
//! that carries no list of tools (or of toolkits) lets nothing of that store go. A node that
//! reads no origin gives its pushes no owner: it boots only the pins its pool holds.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::ObjectDigest;
use agentrun_internal_api::models as internal;
use agentrun_node::pushed_tools::{Evicted, KEEP_UNNAMED};
use agentrun_node::{Engine, PoolPin, ToolkitImageRef, boots_kernel_of};
use agentrun_vmm_driver::Driver;
use parking_lot::{Condvar, Mutex};

/// The first wait after a failed hold.
pub const FIRST_RETRY: Duration = Duration::from_secs(5);

/// The longest wait after failed holds.
pub const LAST_RETRY: Duration = Duration::from_secs(300);

/// How often the owner evicts besides after a push.
pub const EVICT_EVERY: Duration = Duration::from_secs(600);

/// How long one hold may take.
pub const HOLD_BUDGET: Duration = Duration::from_secs(600);

/// The longest the owner's thread sleeps before it looks at the node again.
const IDLE: Duration = Duration::from_secs(5);

/// The architecture of a node's guests: the host's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestArchitecture {
    /// x86-64.
    X86_64,
    /// AArch64.
    Aarch64,
}

impl GuestArchitecture {
    /// The host's architecture; none on a host of another one.
    pub fn host() -> Option<Self> {
        match std::env::consts::ARCH {
            "x86_64" => Some(GuestArchitecture::X86_64),
            "aarch64" => Some(GuestArchitecture::Aarch64),
            _ => None,
        }
    }

    fn boots_image(self, architecture: internal::tools_image::Architecture) -> bool {
        matches!(
            (self, architecture),
            (
                GuestArchitecture::X86_64,
                internal::tools_image::Architecture::X8664
            ) | (
                GuestArchitecture::Aarch64,
                internal::tools_image::Architecture::Aarch64
            )
        )
    }

    fn boots_kernel(self, architecture: internal::tools_kernel::Architecture) -> bool {
        matches!(
            (self, architecture),
            (
                GuestArchitecture::X86_64,
                internal::tools_kernel::Architecture::X8664
            ) | (
                GuestArchitecture::Aarch64,
                internal::tools_kernel::Architecture::Aarch64
            )
        )
    }
}

/// Whether a node of `backend` boots a kernel built for `kernel`.
fn backend_boots(backend: internal::NodeBackend, kernel: internal::tools_kernel::Backend) -> bool {
    matches!(
        (backend, kernel),
        (
            internal::NodeBackend::Firecracker,
            internal::tools_kernel::Backend::Firecracker
        ) | (
            internal::NodeBackend::CloudHv,
            internal::tools_kernel::Backend::CloudHv
        )
    )
}

/// A file a push names that the node holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushedFile {
    /// A tools image or a guest kernel of the tools pool.
    Pool(PoolPin),
    /// A toolkit image.
    Toolkit(ToolkitImageRef),
}

impl PushedFile {
    /// Its digest, `sha256:<hex>`.
    pub fn digest(&self) -> String {
        match self {
            PushedFile::Pool(pin) => pin.digest.to_string(),
            PushedFile::Toolkit(image) => image.digest.clone(),
        }
    }
}

/// What one accepted push asks of the owner.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PushedSet {
    /// The files to hold, in order.
    pub hold: Vec<PushedFile>,
    /// The tools pool's files to keep; none where the push carried no list of tools.
    pub pool_keep: Option<Vec<ObjectDigest>>,
    /// The toolkit images to keep, `sha256:<hex>`; none where the push carried no list of
    /// toolkits.
    pub toolkits_keep: Option<Vec<String>>,
}

/// The files of a push, taken before the push is accepted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PushedFiles {
    tools: Option<Vec<internal::ToolsImage>>,
    kernels: Option<Vec<internal::ToolsKernel>>,
    toolkits: Option<Vec<internal::PushedToolkit>>,
}

/// Adds `pin` to the files `set` holds where the node boots it, its release names a copy to
/// fetch it at, and the set does not hold it already.
fn hold_pool(set: &mut PushedSet, pin: Option<PoolPin>, boots: bool) {
    let Some(pin) = pin else {
        return;
    };
    let named = set.hold.iter().any(|file| match file {
        PushedFile::Pool(held) => held.digest == pin.digest,
        PushedFile::Toolkit(_) => false,
    });
    if boots && pin.copy.is_some() && !named {
        set.hold.push(PushedFile::Pool(pin));
    }
}

/// Whether the node was tested with the SDK daemon that `image` holds, where it holds one: a
/// start refuses any other, so its image is not fetched.
fn runs_daemon_of(image: &internal::ToolsImage) -> bool {
    let Some(daemon) = agentrun_node::daemon_of(image) else {
        return true;
    };
    match agentrun_node::check_release(&daemon, &format!("the tools image {}", image.digest)) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "a pushed tools image is not fetched");
            false
        }
    }
}

/// A pool pin of `digest`; none, with a warning, where the digest does not parse.
fn pin_of(digest: &str, size: u64, copy: Option<&String>) -> Option<PoolPin> {
    match ObjectDigest::parse(digest) {
        Ok(digest) => Some(PoolPin {
            digest,
            size,
            copy: copy.cloned(),
        }),
        Err(error) => {
            tracing::warn!(%digest, %error, "a pushed tools file names no digest");
            None
        }
    }
}

impl PushedFiles {
    /// The files `push` names.
    pub fn of(push: &internal::TemplateTargetPush) -> Self {
        PushedFiles {
            tools: push.tools.clone(),
            kernels: push.kernels.clone(),
            toolkits: push.toolkits.clone(),
        }
    }

    /// What the owner of a node of the kind `virt` whose guests are of `architecture` (none boots
    /// no pushed tools) and whose backend is `backend` holds and keeps of these files and of the
    /// pins of the accepted `templates`.
    pub fn set(
        &self,
        templates: &[internal::RegisteredTemplateRef],
        architecture: Option<GuestArchitecture>,
        backend: internal::NodeBackend,
        virt: Option<internal::Virt>,
    ) -> PushedSet {
        let mut set = PushedSet::default();
        let images = self.tools.iter().flatten().chain(
            templates
                .iter()
                .filter_map(|template| template.tools.as_ref()),
        );
        for image in images {
            let boots = architecture.is_some_and(|arch| arch.boots_image(image.architecture))
                && runs_daemon_of(image);
            hold_pool(
                &mut set,
                pin_of(&image.digest, image.size_bytes, image.copy.as_ref()),
                boots,
            );
        }
        let kernels = self.kernels.iter().flatten().chain(
            templates
                .iter()
                .flat_map(|template| template.kernels.iter().flatten()),
        );
        for kernel in kernels {
            let boots = architecture.is_some_and(|arch| arch.boots_kernel(kernel.architecture))
                && backend_boots(backend, kernel.backend)
                && boots_kernel_of(virt, kernel.virt);
            hold_pool(
                &mut set,
                pin_of(&kernel.digest, kernel.size_bytes, kernel.copy.as_ref()),
                boots,
            );
        }
        for toolkit in self.toolkits.iter().flatten() {
            // One file per image, at the copy any toolkit of it names.
            let named = set.hold.iter_mut().find_map(|file| match file {
                PushedFile::Toolkit(held) if held.digest == toolkit.digest => Some(held),
                _ => None,
            });
            match named {
                Some(held) if held.copy.is_none() => held.copy.clone_from(&toolkit.copy),
                Some(_) => {}
                None => set.hold.push(PushedFile::Toolkit(ToolkitImageRef {
                    digest: toolkit.digest.clone(),
                    size_bytes: toolkit.size_bytes,
                    copy: toolkit.copy.clone(),
                })),
            }
        }
        // What is kept names every file of the push and of the targets' pins, whatever node
        // boots it.
        set.pool_keep = self.tools.as_ref().map(|tools| {
            let named = tools
                .iter()
                .map(|image| image.digest.as_str())
                .chain(
                    self.kernels
                        .iter()
                        .flatten()
                        .map(|kernel| kernel.digest.as_str()),
                )
                .chain(templates.iter().flat_map(|template| {
                    template
                        .tools
                        .iter()
                        .map(|image| image.digest.as_str())
                        .chain((template.kernels.iter().flatten()).map(|k| k.digest.as_str()))
                }));
            let mut keep: Vec<ObjectDigest> = Vec::new();
            for digest in named {
                if let Ok(digest) = ObjectDigest::parse(digest)
                    && !keep.contains(&digest)
                {
                    keep.push(digest);
                }
            }
            keep
        });
        set.toolkits_keep = self.toolkits.as_ref().map(|toolkits| {
            let mut keep: Vec<String> = Vec::new();
            for toolkit in toolkits {
                if !keep.contains(&toolkit.digest) {
                    keep.push(toolkit.digest.clone());
                }
            }
            keep
        });
        set
    }
}

/// What the owner does to the node.
pub trait PushHolder: Send + Sync {
    /// Whether the node still runs.
    fn alive(&self) -> bool;
    /// Holds `file`, fetched where the node does not hold it whole; why it is not held.
    fn hold(&self, file: &PushedFile) -> Result<(), String>;
    /// Lets go of the files `set` does not keep.
    fn evict(&self, set: &PushedSet) -> Evicted;
}

/// What the owner does next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// Hold this file.
    Hold(PushedFile),
    /// Evict against this set.
    Evict(PushedSet),
    /// Nothing is due for this long.
    Wait(Duration),
}

#[derive(Clone, Debug)]
struct Item {
    file: PushedFile,
    held: bool,
    failures: u32,
    retry: Option<Instant>,
}

#[derive(Debug, Default)]
struct State {
    items: Vec<Item>,
    set: PushedSet,
    /// A push was accepted whose eviction has not run.
    evict_owed: bool,
    last_evicted: Option<Instant>,
    pushed: bool,
    worker: bool,
    woken: bool,
}

/// The files the cell pushes, and their holds.
#[derive(Debug, Default)]
pub struct PushedTools {
    state: Mutex<State>,
    wake: Condvar,
}

impl PushedTools {
    /// Nothing pushed yet.
    pub fn new() -> Arc<Self> {
        Arc::new(PushedTools::default())
    }

    /// Applies the accepted `set`: a file named again keeps where it stood, one no longer named
    /// is forgotten, and an eviction is owed. The owner's thread starts with the first push.
    pub fn push(self: &Arc<Self>, holder: Arc<dyn PushHolder>, set: PushedSet) {
        let start = self.apply(set);
        self.wake.notify_all();
        if start {
            let owner = Arc::clone(self);
            let spawned = std::thread::Builder::new()
                .name("toolkit-push".to_owned())
                .spawn(move || owner.run(holder.as_ref()));
            if let Err(error) = spawned {
                tracing::warn!(%error, "the toolkit push owner did not start");
                self.state.lock().worker = false;
            }
        }
    }

    /// The state half of [`PushedTools::push`]: answers whether the owner's thread is to start.
    fn apply(&self, set: PushedSet) -> bool {
        let mut state = self.state.lock();
        let items = set
            .hold
            .iter()
            .map(|file| {
                match state
                    .items
                    .iter()
                    .find(|item| item.file.digest() == file.digest())
                {
                    Some(before) => Item {
                        file: file.clone(),
                        ..before.clone()
                    },
                    None => Item {
                        file: file.clone(),
                        held: false,
                        failures: 0,
                        retry: None,
                    },
                }
            })
            .collect();
        state.items = items;
        state.set = set;
        state.pushed = true;
        state.evict_owed = true;
        state.woken = true;
        let start = !state.worker;
        state.worker = true;
        start
    }

    /// What is due at `now`: the first file not held whose retry passed, else an eviction once
    /// every file of the push was tried (or [`EVICT_EVERY`] after the last), else a wait.
    pub fn next(&self, now: Instant) -> Next {
        let mut state = self.state.lock();
        if let Some(item) = state
            .items
            .iter()
            .find(|item| !item.held && item.retry.is_none_or(|retry| retry <= now))
        {
            return Next::Hold(item.file.clone());
        }
        let periodic = state
            .last_evicted
            .is_none_or(|at| now.saturating_duration_since(at) >= EVICT_EVERY);
        if state.pushed && (state.evict_owed || periodic) {
            state.evict_owed = false;
            state.last_evicted = Some(now);
            return Next::Evict(state.set.clone());
        }
        let next_retry = state
            .items
            .iter()
            .filter(|item| !item.held)
            .filter_map(|item| item.retry)
            .min();
        let next_evict = state.last_evicted.map_or(EVICT_EVERY, |at| {
            EVICT_EVERY.saturating_sub(now.saturating_duration_since(at))
        });
        let wait = next_retry
            .map_or(IDLE, |retry| retry.saturating_duration_since(now))
            .min(next_evict)
            .min(IDLE);
        Next::Wait(wait)
    }

    /// Records how the hold of `file` ended at `now`.
    pub fn ended(&self, file: &PushedFile, outcome: &Result<(), String>, now: Instant) {
        let mut state = self.state.lock();
        let digest = file.digest();
        let Some(item) = state
            .items
            .iter_mut()
            .find(|item| item.file.digest() == digest)
        else {
            return;
        };
        match outcome {
            Ok(()) => {
                item.held = true;
                item.failures = 0;
                item.retry = None;
            }
            Err(_) => {
                item.failures = item.failures.saturating_add(1);
                item.retry = Some(now + backoff(item.failures));
            }
        }
    }

    /// The owner's thread: holds, evictions and waits, until the node stops.
    fn run(&self, holder: &dyn PushHolder) {
        while holder.alive() {
            match self.next(Instant::now()) {
                Next::Hold(file) => {
                    let started = Instant::now();
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        holder.hold(&file)
                    }))
                    .unwrap_or_else(|_| Err("the hold panicked".to_owned()));
                    match &outcome {
                        Ok(()) => tracing::debug!(
                            digest = %file.digest(),
                            took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                            "a pushed file is held"
                        ),
                        Err(reason) => tracing::warn!(
                            digest = %file.digest(),
                            %reason,
                            "a pushed file was not held; it is tried again"
                        ),
                    }
                    self.ended(&file, &outcome, Instant::now());
                }
                Next::Evict(set) => {
                    let evicted = holder.evict(&set);
                    if evicted.files > 0 {
                        tracing::info!(
                            files = evicted.files,
                            bytes = evicted.bytes,
                            "files no push keeps are let go"
                        );
                    }
                }
                Next::Wait(wait) => {
                    let mut state = self.state.lock();
                    if !state.woken {
                        let _ = self.wake.wait_for(&mut state, wait);
                    }
                    state.woken = false;
                }
            }
        }
        self.state.lock().worker = false;
    }
}

/// The wait after `failures` failed holds in a row: 5 s, doubling, at most 5 minutes.
fn backoff(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    FIRST_RETRY.saturating_mul(1 << doublings).min(LAST_RETRY)
}

/// The node's own holds and evictions, through its engine.
pub struct EngineHolder<D: Driver + 'static> {
    engine: Engine<D>,
}

impl<D: Driver + 'static> EngineHolder<D> {
    /// The holds of `engine`.
    pub fn new(engine: Engine<D>) -> Self {
        EngineHolder { engine }
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

impl<D: Driver + 'static> PushHolder for EngineHolder<D> {
    fn alive(&self) -> bool {
        self.engine.is_alive()
    }

    fn hold(&self, file: &PushedFile) -> Result<(), String> {
        let deadline =
            unix_ms().saturating_add(u64::try_from(HOLD_BUDGET.as_millis()).unwrap_or(u64::MAX));
        let held = match file {
            PushedFile::Pool(pin) => self.engine.hold_pool_file(pin, deadline).map(drop),
            PushedFile::Toolkit(image) => self.engine.hold_toolkit(image, deadline).map(drop),
        };
        held.map_err(|error| error.to_string())
    }

    fn evict(&self, set: &PushedSet) -> Evicted {
        let pool = set
            .pool_keep
            .as_ref()
            .map_or_else(Evicted::default, |keep| {
                self.engine.evict_tools_pool(keep, KEEP_UNNAMED)
            });
        let toolkits = set
            .toolkits_keep
            .as_ref()
            .map_or_else(Evicted::default, |keep| {
                self.engine.evict_toolkits(keep, KEEP_UNNAMED)
            });
        pool.and(toolkits)
    }
}

#[cfg(test)]
#[path = "tools_push.test.rs"]
mod tests;
