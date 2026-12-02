//! The warm-up run (`agentrund --warm-up-templates [FILE] --warm-up-toolkits [FILE] --config
//! FILE`): before a node joins its cell, hold the cell's pushed set once and exit.
//!
//! Each set is read from its file (an answer of the control store's distributed-templates or
//! pushed-toolkits read), or, where none is named, from the cell's internal read of it. The run
//! binds the control listener and serves nothing on it, which refuses a warm-up beside a
//! running control process; it starts no refill, no registration and no placement. It gives
//! each toolkit image to the node's toolkit holder (fetched from the durable origin through the
//! remote process and checked against its digest), reads where the set stands every 2 s until
//! it is complete, the deadline passes or a stop arrives, prints the last report as JSON and
//! exits zero only when the set is complete. An item is complete when it is held or refused.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_internal_api::models as internal;
use agentrun_node::ToolkitImageRef;
use agentrun_node::subsystems::RemoteChannel;
use agentrun_node_config::{Listen, NodeConfiguration};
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

/// Holds the set until it is complete, `deadline` passes or `stopped` says so; answers the
/// last report.
pub fn hold_set(
    set: &WarmUpSet,
    remote: &dyn agentrun_node::subsystems::RemoteStore,
    toolkits_dir: &Path,
    deadline: Duration,
    stopped: &dyn Fn() -> bool,
) -> WarmUpReport {
    let started = Instant::now();
    let mut items: Vec<WarmUpItem> = set
        .templates
        .iter()
        .map(|template| WarmUpItem {
            kind: "template",
            id: template.artifact_id.to_string(),
            // A template's pull is the cell's template distribution's: the warm-up holds
            // toolkits, and names each template it leaves to that pull.
            state: ItemState::Refused,
            reason: Some(
                "a template is pulled by the node's template distribution once it joins".to_owned(),
            ),
        })
        .chain(set.toolkits.iter().map(|toolkit| WarmUpItem {
            kind: "toolkit",
            id: toolkit.digest.clone(),
            state: ItemState::Pending,
            reason: None,
        }))
        .collect();
    loop {
        let left = deadline.saturating_sub(started.elapsed());
        let deadline_unix_ms =
            unix_ms().saturating_add(u64::try_from(left.as_millis()).unwrap_or(u64::MAX));
        for (item, toolkit) in items
            .iter_mut()
            .filter(|item| item.kind == "toolkit")
            .zip(set.toolkits.iter())
        {
            if item.state != ItemState::Pending {
                continue;
            }
            match agentrun_node::toolkits::hold_image(
                remote,
                toolkits_dir,
                toolkit,
                deadline_unix_ms,
            ) {
                Ok(_) => {
                    item.state = ItemState::Held;
                    item.reason = None;
                }
                Err(agentrun_node::EngineError::InvalidRequest { what, .. }) => {
                    item.state = ItemState::Refused;
                    item.reason = Some(what);
                }
                Err(error) => item.reason = Some(error.to_string()),
            }
        }
        let complete = items.iter().all(|item| item.state != ItemState::Pending);
        if complete || started.elapsed() >= deadline || stopped() {
            return WarmUpReport { complete, items };
        }
        std::thread::sleep(POLL.min(deadline.saturating_sub(started.elapsed())));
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
    let dir = configuration
        .artifact_storage
        .root
        .clone()
        .unwrap_or_else(|| {
            configuration
                .node
                .data_dirs()
                .into_iter()
                .next()
                .unwrap_or_else(|| configuration.node.system_dir.clone())
        })
        .join("toolkits");
    Ok(hold_set(&set, &remote, &dir, DEADLINE, &|| false))
}

#[cfg(test)]
#[path = "warmup.test.rs"]
mod tests;
