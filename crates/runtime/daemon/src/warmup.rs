//! The warm-up run (`agentrund --warm-up-templates [FILE] --warm-up-toolkits [FILE] --config
//! FILE`): before a node joins its cell, hold the cell's pushed set once and exit.
//!
//! Each set is read from its file (an answer of the control store's distributed-templates or
//! pushed-toolkits read), or, where none is named, from the cell's internal read of it. The run
//! binds the control listener and serves nothing on it, which refuses a warm-up beside a
//! running control process; it starts no refill, no registration and no placement. It gives
//! each toolkit image to the node's toolkit holder (fetched from the durable origin through the
//! remote process and checked against its digest), and holds each distributed template as a
//! start's pull fetches it: its documents read at the template's durable location, and, past
//! the `head` level, its root and images decoded into the decoded store and its pinned tools in
//! the tools pool, so the template's first start fetches nothing. A template of another backend
//! or of an origin the node does not read is refused. The run reads where the set stands every
//! 2 s until it is complete, the deadline passes or a stop arrives, prints the last report as
//! JSON and exits zero only when the set is complete. An item is complete when it is held or
//! refused. The run logs an item once it is held or refused, and why one is still pending each
//! time that reason changes, so a run that ends incomplete says what it waited for.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_internal_api::models as internal;
use agentrun_node::ToolkitImageRef;
use agentrun_node::subsystems::{PublicationReads, RemoteChannel, RemoteStore};
use agentrun_node_config::{Backend, Listen, NodeConfiguration};
use serde::Serialize;

use crate::error::{DaemonError, Result};

/// How often the run reads where the set stands.
pub const POLL: Duration = Duration::from_secs(2);
/// The longest run.
pub const DEADLINE: Duration = Duration::from_secs(30 * 60);

/// Where one item of the set stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    /// The node holds it.
    Held,
    /// The node does not take it; the reason says why.
    Refused,
    /// Not held yet; the last attempt's error says why.
    Pending,
}

/// One item of the report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WarmUpItem {
    /// `template` or `toolkit`.
    pub kind: &'static str,
    /// The template's artifact ID or the toolkit image's digest.
    pub id: String,
    /// Where it stands.
    pub state: ItemState,
    /// Why it is refused or pending.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The digests of the tools image and the kernels a template's starts open, held with it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// The startup checkpoints of a template past `head`: the control process lays each out and
    /// fills it once it runs, so none is held at a warm-up's end.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub startups_to_fill: Vec<String>,
}

impl WarmUpItem {
    /// The item of `kind` named `id`, not held yet.
    fn of(kind: &'static str, id: String) -> Self {
        WarmUpItem {
            kind,
            id,
            state: ItemState::Pending,
            reason: None,
            tools: Vec::new(),
            startups_to_fill: Vec::new(),
        }
    }
}

/// The report a warm-up prints.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WarmUpReport {
    /// Every item held or refused.
    pub complete: bool,
    /// The items.
    pub items: Vec<WarmUpItem>,
}

/// The set a run warms up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WarmUpSet {
    /// The templates the cell distributes.
    pub templates: Vec<internal::RegisteredTemplateRef>,
    /// The toolkit images the cell pushes.
    pub toolkits: Vec<ToolkitImageRef>,
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path, what: &str) -> Result<T> {
    let bytes = std::fs::read(path)
        .map_err(|error| DaemonError::refused(format!("{what} {}: {error}", path.display())))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| DaemonError::refused(format!("{what} {}: {error}", path.display())))
}

/// The pushed toolkits of a pushed-toolkits answer.
pub fn toolkits_of(answer: &internal::PushedToolkits) -> Vec<ToolkitImageRef> {
    answer
        .toolkits
        .iter()
        .map(|toolkit| ToolkitImageRef {
            digest: toolkit.digest.clone(),
            size_bytes: toolkit.size_bytes,
            copy: toolkit.copy.clone(),
        })
        .collect()
}

/// Reads the set the flags name: each from its file, or from the cell where none is named.
pub fn read_set(
    configuration: &NodeConfiguration,
    templates: Option<Option<PathBuf>>,
    toolkits: Option<Option<PathBuf>>,
) -> Result<WarmUpSet> {
    let mut set = WarmUpSet::default();
    if let Some(file) = templates {
        let answer: internal::StoreDistributedTemplates = match file {
            Some(path) => read_json(&path, "the distributed templates")?,
            None => cell_read(configuration, "/internal/v1/templates/distributed")?,
        };
        set.templates = answer.templates;
    }
    if let Some(file) = toolkits {
        let answer: internal::PushedToolkits = match file {
            Some(path) => read_json(&path, "the pushed toolkits")?,
            None => cell_read(configuration, "/internal/v1/toolkits/pushed")?,
        };
        set.toolkits = toolkits_of(&answer);
    }
    Ok(set)
}

/// One read of the cell's internal API with the node's token.
fn cell_read<T: serde::de::DeserializeOwned>(
    configuration: &NodeConfiguration,
    path: &str,
) -> Result<T> {
    let client = crate::cell::cell_client(configuration)?.ok_or_else(|| {
        DaemonError::refused("a warm-up without a file reads the cell: the node names no cell")
    })?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| DaemonError::refused(format!("the runtime: {error}")))?;
    let bytes = runtime
        .block_on(client.get(path))
        .map_err(|error| DaemonError::refused(format!("the cell's read of {path}: {error}")))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| DaemonError::refused(format!("the cell's answer of {path}: {error}")))
}

/// Binds the control listener and holds it for the run: a control process that runs holds it
/// already, and refuses the warm-up.
#[derive(Debug)]
pub enum HeldListener {
    /// A TCP listener.
    Tcp(std::net::TcpListener),
    /// A Unix socket listener and its path, removed at the end.
    Unix(std::os::unix::net::UnixListener, PathBuf),
}

impl Drop for HeldListener {
    fn drop(&mut self) {
        if let HeldListener::Unix(_, path) = self {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Binds the node's control listener.
pub fn hold_listener(configuration: &NodeConfiguration) -> Result<Option<HeldListener>> {
    let refused = |error: std::io::Error| {
        DaemonError::refused(format!(
            "the control listener is taken ({error}): a warm-up runs only beside no control process"
        ))
    };
    Ok(match &configuration.api.listen {
        Some(Listen::Tcp(addr)) => Some(HeldListener::Tcp(
            std::net::TcpListener::bind(addr).map_err(refused)?,
        )),
        Some(Listen::Unix(path)) => Some(HeldListener::Unix(
            std::os::unix::net::UnixListener::bind(path).map_err(refused)?,
            path.clone(),
        )),
        None => None,
    })
}

/// Where a warm-up holds its set: the remote process it reads and fetches through, the node's
/// directories, and the backends and origins whose templates the node takes.
pub struct WarmUpPlace<'a> {
    /// What fetches objects of the durable origin.
    pub remote: &'a dyn RemoteStore,
    /// What reads a template's documents at its durable location.
    pub reads: &'a dyn PublicationReads,
    /// The toolkit images' directory.
    pub toolkits_dir: &'a Path,
    /// The data directory: its decoded store and tools pool.
    pub data_dir: &'a Path,
    /// The backends the node runs a template of.
    pub backends: &'a [internal::NodeBackend],
    /// The origins the node reads.
    pub origins: &'a [String],
}

impl std::fmt::Debug for WarmUpPlace<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WarmUpPlace")
            .field("toolkits_dir", &self.toolkits_dir)
            .field("data_dir", &self.data_dir)
            .field("backends", &self.backends)
            .field("origins", &self.origins)
            .finish_non_exhaustive()
    }
}

/// Why the node takes no template of `template`, where it takes none.
fn template_refusal(
    template: &internal::RegisteredTemplateRef,
    place: &WarmUpPlace<'_>,
) -> Option<String> {
    if !place.backends.contains(&template.backend) {
        return Some(format!(
            "the template runs on {}, a backend this node does not link",
            template.backend
        ));
    }
    if !place.origins.contains(&template.origin) {
        return Some(format!(
            "the template is published to {}, an origin this node does not read",
            template.origin
        ));
    }
    None
}

/// One attempt to hold `template` at its level, before `deadline_unix_ms`.
fn hold_template(
    template: &internal::RegisteredTemplateRef,
    place: &WarmUpPlace<'_>,
    deadline_unix_ms: u64,
) -> std::result::Result<(), agentrun_error::BoxError> {
    let root = agentrun_node::read_reference(place.reads, template, deadline_unix_ms)?;
    if template.level == internal::DistributionLevel::Head {
        return Ok(());
    }
    agentrun_node::hold_registered_files(place.remote, place.data_dir, &root, deadline_unix_ms)
        .map_err(agentrun_error::BoxError::new)
}

/// The digests of the files of the tools pool a start of `template` opens, and the IDs of its
/// startup checkpoints.
fn opened_by_starts(template: &internal::RegisteredTemplateRef) -> (Vec<String>, Vec<String>) {
    let tools = template.tools.iter().map(|image| image.digest.clone());
    let kernels = template.kernels.iter().flatten();
    let kernels = kernels.map(|kernel| kernel.digest.clone());
    let startups = template.startups.iter();
    (
        tools.chain(kernels).collect(),
        startups
            .map(|startup| startup.artifact_id.clone())
            .collect(),
    )
}

/// Whether an error of a template's hold refuses it for good, rather than leaving it pending.
fn refuses(error: &agentrun_error::BoxError) -> bool {
    agentrun_error::ErrorExt::as_any(error)
        .downcast_ref::<agentrun_node::EngineError>()
        .is_some_and(|error| {
            matches!(
                error,
                agentrun_node::EngineError::InvalidRequest { .. }
                    | agentrun_node::EngineError::Unsupported { .. }
            )
        })
}

/// Moves `item` to `state` for `reason`; answers whether either changed.
fn settle(item: &mut WarmUpItem, state: ItemState, reason: Option<String>) -> bool {
    if item.state == state && item.reason == reason {
        return false;
    }
    item.state = state;
    item.reason = reason;
    true
}

/// Logs where `item` stands now.
fn log_item(item: &WarmUpItem) {
    let reason = item.reason.as_deref().unwrap_or("");
    match item.state {
        ItemState::Held => {
            tracing::info!(kind = item.kind, id = %item.id, "the warm-up holds an item");
        }
        ItemState::Refused => {
            tracing::warn!(kind = item.kind, id = %item.id, reason, "the warm-up refuses an item");
        }
        ItemState::Pending => tracing::warn!(
            kind = item.kind,
            id = %item.id,
            reason,
            "a warm-up item is not held yet; it is tried again"
        ),
    }
}

/// Holds the set until it is complete, `deadline` passes or `stopped` says so; answers the
/// last report.
pub fn hold_set(
    set: &WarmUpSet,
    place: &WarmUpPlace<'_>,
    deadline: Duration,
    stopped: &dyn Fn() -> bool,
) -> WarmUpReport {
    let report = hold_set_noting(set, place, deadline, POLL, stopped, &mut log_item);
    if !report.complete {
        let pending = report
            .items
            .iter()
            .filter(|item| item.state == ItemState::Pending)
            .count();
        tracing::warn!(
            pending,
            items = report.items.len(),
            "the warm-up ended with items not held"
        );
    }
    report
}

/// [`hold_set`] over a deadline and the time between two reads of where the set stands;
/// `note` takes an item each time its state or the reason of it changes, and never one that
/// stands as it stood at the read before.
fn hold_set_noting(
    set: &WarmUpSet,
    place: &WarmUpPlace<'_>,
    deadline: Duration,
    poll: Duration,
    stopped: &dyn Fn() -> bool,
    note: &mut dyn FnMut(&WarmUpItem),
) -> WarmUpReport {
    let started = Instant::now();
    let mut items: Vec<WarmUpItem> = set
        .templates
        .iter()
        .map(|template| {
            let refusal = template_refusal(template, place);
            WarmUpItem {
                state: if refusal.is_some() {
                    ItemState::Refused
                } else {
                    ItemState::Pending
                },
                reason: refusal,
                ..WarmUpItem::of("template", template.artifact_id.to_string())
            }
        })
        .chain(
            set.toolkits
                .iter()
                .map(|toolkit| WarmUpItem::of("toolkit", toolkit.digest.clone())),
        )
        .collect();
    for item in items.iter().filter(|item| item.state == ItemState::Refused) {
        note(item);
    }
    loop {
        let left = deadline.saturating_sub(started.elapsed());
        let deadline_unix_ms =
            unix_ms().saturating_add(u64::try_from(left.as_millis()).unwrap_or(u64::MAX));
        for (item, template) in items
            .iter_mut()
            .filter(|item| item.kind == "template")
            .zip(set.templates.iter())
        {
            if item.state != ItemState::Pending {
                continue;
            }
            let (state, reason) = match hold_template(template, place, deadline_unix_ms) {
                Ok(()) => (ItemState::Held, None),
                Err(error) if refuses(&error) => (ItemState::Refused, Some(error.to_string())),
                Err(error) => (ItemState::Pending, Some(error.to_string())),
            };
            if state == ItemState::Held && template.level != internal::DistributionLevel::Head {
                (item.tools, item.startups_to_fill) = opened_by_starts(template);
            }
            if settle(item, state, reason) {
                note(item);
            }
        }
        for (item, toolkit) in items
            .iter_mut()
            .filter(|item| item.kind == "toolkit")
            .zip(set.toolkits.iter())
        {
            if item.state != ItemState::Pending {
                continue;
            }
            let (state, reason) = match agentrun_node::toolkits::hold_image(
                place.remote,
                place.toolkits_dir,
                toolkit,
                deadline_unix_ms,
            ) {
                Ok(_) => (ItemState::Held, None),
                Err(agentrun_node::EngineError::InvalidRequest { what, .. }) => {
                    (ItemState::Refused, Some(what))
                }
                // The origin lost it.
                Err(error) if !agentrun_error::ErrorExt::is_retryable(&error) => {
                    (ItemState::Refused, Some(error.to_string()))
                }
                Err(error) => (ItemState::Pending, Some(error.to_string())),
            };
            if settle(item, state, reason) {
                note(item);
            }
        }
        let complete = items.iter().all(|item| item.state != ItemState::Pending);
        if complete || started.elapsed() >= deadline || stopped() {
            return WarmUpReport { complete, items };
        }
        std::thread::sleep(poll.min(deadline.saturating_sub(started.elapsed())));
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The warm-up run over the node file: the listener held, the set read and held through the
/// node's remote process.
pub fn run(
    configuration: &NodeConfiguration,
    templates: Option<Option<PathBuf>>,
    toolkits: Option<Option<PathBuf>>,
) -> Result<WarmUpReport> {
    let _listener = hold_listener(configuration)?;
    let set = read_set(configuration, templates, toolkits)?;
    let remote = RemoteChannel::new(configuration.node.run_dir.join("remote.sock"));
    let node = &configuration.node;
    let data_dir = node
        .data_dirs()
        .into_iter()
        .next()
        .unwrap_or_else(|| node.system_dir.clone());
    let dir = configuration
        .artifact_storage
        .root
        .clone()
        .unwrap_or_else(|| data_dir.clone())
        .join("toolkits");
    let backends = backends(configuration);
    let origins = crate::cell::origins_of(configuration);
    let place = WarmUpPlace {
        remote: &remote,
        reads: &remote,
        toolkits_dir: &dir,
        data_dir: &data_dir,
        backends: &backends,
        origins: &origins,
    };
    Ok(hold_set(&set, &place, DEADLINE, &|| false))
}

/// The backends the node file runs a template of: the one it names, or under `auto` each one
/// whose binary it names.
pub fn backends(configuration: &NodeConfiguration) -> Vec<internal::NodeBackend> {
    let vmm = &configuration.vmm;
    match vmm.backend {
        Some(Backend::Firecracker) => vec![internal::NodeBackend::Firecracker],
        Some(Backend::CloudHv) => vec![internal::NodeBackend::CloudHv],
        Some(Backend::Simulated) => vec![internal::NodeBackend::Simulated],
        Some(Backend::Auto) => [
            (
                internal::NodeBackend::Firecracker,
                vmm.firecracker.binary.is_some(),
            ),
            (
                internal::NodeBackend::CloudHv,
                vmm.cloud_hv.binary.is_some(),
            ),
        ]
        .into_iter()
        .filter_map(|(backend, named)| named.then_some(backend))
        .collect(),
        None => Vec::new(),
    }
}

#[cfg(test)]
#[path = "warmup.test.rs"]
mod tests;
