//! The network process (`agentrund net --config FILE`): owner ingress from
//! `agentrun-owner-ingress` under the `agentrun-net` account. It reads no secret and no store:
//! only the network section, the ticket keys and the forwarded metadata key.
//!
//! Its listeners (the data plane, the network channel and its metrics) are kept in the unit's
//! descriptor store, so a restart cuts connections but never refuses a dial. `SIGHUP` reloads the ticket
//! keys, `SIGUSR2` starts a hot upgrade (the candidate takes the listeners and the routes and
//! becomes the unit's main process), and `SIGTERM` stops accepting and drains the connections
//! for `node.stop_drain_secs`.

use std::ffi::OsString;
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_capability::{CapabilityFamily, HostCapabilities, HostProber, Process};
use agentrun_node_config::{Listen, NetSection, NodeConfiguration};
use agentrun_owner_ingress::guest::VsockDial;
use agentrun_owner_ingress::process::{
    CHANNEL_LISTENER, DATA_LISTENER, Listeners, METRICS_LISTENER, NetworkProcess,
};
use agentrun_owner_ingress::server::ListenerTransport;
use agentrun_owner_ingress::{
    ControlLink, Ingress, IngressConfig, RouteTable, load_forwarding_keys, load_ticket_keys,
};
use agentrun_telemetry::MetricsAccess;
use agentrun_tls::{HopIdentity, IdentityFiles};
use tokio_util::sync::CancellationToken;

use crate::backend::{decided_capabilities, probe_context, user_id};
use crate::error::{DaemonError, Result, boxed};
use crate::start::{LANDLOCK, Progress, RunMode, Step, step};
use crate::systemd::Manager;

/// The network process's start order.
pub const START_ORDER: &[Step] = &[
    step("load the configuration"),
    step("check the network account"),
    step("decide the host capabilities"),
    step(LANDLOCK),
    step("read the ticket keys and the forwarded metadata key"),
    step("take the kept listeners or bind them; keep them in the descriptor store"),
    step("send READY=1"),
    step("serve"),
    step("stop: stop accepting, drain the connections"),
];

/// The account the network process and the egress workers run as.
pub const NET_ACCOUNT: &str = "agentrun-net";

/// The network channel's socket under the run directory.
pub fn channel_socket(run_dir: &Path) -> PathBuf {
    run_dir.join("net").join("net.sock")
}

/// Refuses a host whose `/etc/passwd` text names no [`NET_ACCOUNT`].
pub fn check_account(passwd: &str) -> Result<u32> {
    user_id(passwd, NET_ACCOUNT).ok_or_else(|| {
        DaemonError::refused(format!(
            "the host has no account {NET_ACCOUNT}: install the sysusers file"
        ))
    })
}

/// What the network process reads of the node file, checked: its ingress bounds, its data
/// listener, its channel socket and its transport.
#[derive(Clone, Debug)]
pub struct NetSettings {
    /// The checks' and relays' bounds.
    pub ingress: IngressConfig,
    /// The data-plane listener.
    pub data: std::net::SocketAddr,
    /// The network channel's socket.
    pub channel: PathBuf,
    /// Where the process serves `GET /metrics` (`network.metrics_listen`).
    pub metrics: std::net::SocketAddr,
    /// Who may read them (`network.metrics_token_file`, `network.metrics_open`).
    pub metrics_access: MetricsAccess,
    /// The data plane's transport and the process's own identity files.
    pub transport: agentrun_node_config::Transport,
    /// The identity, where the transport serves TLS.
    pub identity: Option<IdentityFiles>,
    /// The control account the channel accepts; any where `None`.
    pub control_uid: Option<u32>,
    /// The runtime's workers.
    pub serving_threads: usize,
}

impl NetSettings {
    /// The settings of the network section of `configuration`; `control_uid` where the node file
    /// names none.
    pub fn of(configuration: &NodeConfiguration, control_uid: Option<u32>) -> Result<NetSettings> {
        let section = configuration.net();
        let network = section.network;
        let Listen::Tcp(data) = network.ingress.listen.clone() else {
            return Err(DaemonError::refused(
                "network.ingress.listen: the data plane listens on a TCP address",
            ));
        };
        Ok(NetSettings {
            ingress: IngressConfig::from_section(&section),
            data,
            channel: channel_socket(section.run_dir),
            metrics: network.metrics_listen,
            metrics_access: MetricsAccess {
                token_file: network.metrics_token_file.clone(),
                is_open: network.metrics_open,
            },
            transport: network.ingress.transport,
            identity: network.ingress.tls.as_ref().map(|tls| IdentityFiles {
                certificate: tls.cert_file.clone(),
                key: tls.key_file.clone(),
                ca: tls.ca_file.clone(),
            }),
            control_uid: network.native.control_uid.or(control_uid),
            serving_threads: usize::try_from(network.serving_threads.max(1)).unwrap_or(1),
        })
    }
}

/// The executable and arguments a hot upgrade starts: this binary as it was named, so a
/// replaced file is what the candidate runs.
pub fn upgrade_command() -> (PathBuf, Vec<OsString>) {
    let mut args = std::env::args_os();
    let named = args.next().map(PathBuf::from);
    let executable = match named {
        Some(path) if path.is_absolute() => path,
        _ => std::env::current_exe().unwrap_or_else(|_| PathBuf::from("agentrund")),
    };
    (executable, args.collect())
}

fn ingress(section: &NetSection<'_>, settings: &NetSettings) -> Result<Ingress<VsockDial>> {
    let keys = load_ticket_keys(section).map_err(boxed("read the ticket keys"))?;
    let forwarding = load_forwarding_keys(&section.network.ingress.forwarded_metadata_key_file)
        .map_err(boxed("read the forwarded metadata keys"))?;
    Ok(Ingress::new(
        settings.ingress,
        Arc::new(RouteTable::new()),
        Arc::new(ControlLink::new()),
        keys,
        forwarding,
        VsockDial {
            timeout: settings.ingress.handshake_timeout,
        },
    ))
}

/// The network process's registry: every family it serves.
static REGISTRY: agentrun_metrics::Registry = agentrun_metrics::Registry::new();

/// The network process's registry, with its families: owner ingress's, its listener's event
/// and request series, and the count of dropped log events every process exports.
pub fn net_metrics() -> &'static agentrun_metrics::Registry {
    agentrun_owner_ingress::register_metrics(&REGISTRY);
    &REGISTRY
}

/// Runs the network process until `stop`, a stop signal or a hot upgrade's handoff; a `SIGHUP`
/// reads the ticket keys and the forwarded metadata keys of `node_file` again.
pub fn run(
    configuration: &NodeConfiguration,
    node_file: Option<&Path>,
    manager: Arc<Manager>,
    stop: CancellationToken,
    mode: RunMode,
) -> Result<()> {
    let mut progress = Progress::new("net", START_ORDER, &manager);
    progress.enter("check the network account");
    if mode.qualify_host {
        // The candidate of a hot upgrade runs as its predecessor, which checked, and whose
        // ruleset leaves out the accounts.
        if !agentrun_owner_ingress::upgrade::is_candidate() {
            let passwd = std::fs::read_to_string("/etc/passwd")
                .map_err(|error| DaemonError::io("read", "/etc/passwd", error))?;
            check_account(&passwd)?;
        }
        progress.enter("decide the host capabilities");
        let wanted = decided_capabilities(Process::Network, None, configuration);
        let prober = HostProber::new(probe_context(Some(configuration)));
        HostCapabilities::decide(Process::Network, &wanted, &prober, &CapabilityFamily::new())
            .map_err(boxed("qualify the host"))?;
    }
    let settings = NetSettings::of(configuration, mode.qualify_host.then_some(0))?;
    let section = configuration.net();
    if let Some(dir) = settings.channel.parent() {
        make_private_dir(dir)?;
    }

    // Before any other thread, and before the keys: what the start cannot read under its ruleset,
    // a reload could not either.
    if mode.qualify_host {
        progress.enter(LANDLOCK);
        let (executable, _) = upgrade_command();
        crate::restrict::restrict("network process", section.landlock, |abi| {
            Ok(crate::restrict::network(
                abi,
                configuration,
                node_file,
                &settings,
                &executable,
            ))
        })?;
    }
    agentrun_telemetry::start_log_writer().map_err(boxed("start the log writer"))?;

    progress.enter("read the ticket keys and the forwarded metadata key");
    let ingress = Arc::new(ingress(&section, &settings)?);
    let identity = settings
        .identity
        .as_ref()
        .map(HopIdentity::load)
        .transpose()
        .map_err(boxed("load the network process's TLS identity"))?;
    let transport = ListenerTransport {
        transport: settings.transport,
        identity,
    };

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(settings.serving_threads)
        .thread_name("net-serving")
        .enable_all()
        .build()
        .map_err(|error| DaemonError::refused(format!("the runtime cannot start: {error}")))?;
    let shared = &manager;
    runtime.block_on(async move {
        let manager = shared;
        progress.enter("take the kept listeners or bind them; keep them in the descriptor store");
        let mut inherited = agentrun_owner_ingress::upgrade::inherited()
            .map_err(boxed("take the inherited listeners"))?;
        let candidate = inherited.from_predecessor;
        let fresh = inherited.is_empty();
        let mut listeners =
            Listeners::take_or_bind(&mut inherited, settings.data, &settings.channel)
                .map_err(boxed("bind the listeners"))?;
        // A listener that cannot bind is logged and the process serves on without it: a
        // session never waits on metrics.
        let metrics_bound = match listeners.bind_metrics(settings.metrics) {
            Ok(bound) => bound,
            Err(error) => {
                tracing::warn!(address = %settings.metrics, %error, "the process serves no metrics");
                false
            }
        };
        let data = listeners.data.local_addr().map_err(|error| {
            DaemonError::io("read the data listener of", &settings.channel, error)
        })?;
        if fresh {
            manager.store(DATA_LISTENER, listeners.data.as_fd());
            manager.store(CHANNEL_LISTENER, listeners.channel.as_fd());
        }
        // A candidate is not the unit's main process yet: what it binds, the next start
        // binds and keeps.
        if let (true, false, Some(metrics)) = (metrics_bound, candidate, &listeners.metrics) {
            manager.store(METRICS_LISTENER, metrics.as_fd());
        }
        let (executable, arguments) = upgrade_command();
        let process = NetworkProcess::new(
            Arc::clone(&ingress),
            settings.control_uid,
            transport,
            executable,
            arguments,
        )
        .with_metrics(net_metrics(), settings.metrics_access.clone());
        let (upgrades, asked) = tokio::sync::mpsc::channel(1);
        let serving = CancellationToken::new();
        tokio::spawn(follow(
            Arc::clone(manager),
            KeySource::new(configuration, node_file),
            Arc::clone(&ingress),
            upgrades,
            stop,
            serving.clone(),
            mode.signals,
        ));

        if mode.signals {
            let stop = serving.clone();
            tokio::spawn(agentrun_tls::keep_identities(stop.cancelled_owned()));
        }

        progress.enter("send READY=1");
        // A candidate tells the service manager itself once its predecessor hands off.
        if !candidate {
            manager.ready(&format!("serves on {data}"));
        }
        let watchdog = CancellationToken::new();
        {
            let manager = Arc::clone(manager);
            let ingress = Arc::clone(&ingress);
            let stop = watchdog.clone();
            tokio::spawn(async move {
                // The probe takes the route table's locks as a request would.
                let alive = move || {
                    let _ = ingress.table().len();
                    true
                };
                manager.feed_watchdog(alive, stop).await;
            });
        }

        progress.enter("serve");
        let served = process.run(listeners, inherited, asked, serving).await;
        progress.enter("stop: stop accepting, drain the connections");
        watchdog.cancel();
        served.map_err(boxed("serve owner ingress"))
    })
}

/// Where a `SIGHUP` reads the ticket keys and the forwarded metadata keys again: the files that the
/// node file names, read anew, or else those that the start read.
#[derive(Clone, Debug)]
pub struct KeySource {
    node_file: Option<PathBuf>,
    started: NodeConfiguration,
}

impl KeySource {
    /// The keys of `configuration`, read again from `node_file` where there is one.
    pub fn new(configuration: &NodeConfiguration, node_file: Option<&Path>) -> Self {
        let mut started = NodeConfiguration::default();
        started
            .auth
            .ticket_keys
            .clone_from(&configuration.auth.ticket_keys);
        started.auth.ticket_clock_skew_secs = configuration.auth.ticket_clock_skew_secs;
        let forwarding = &configuration.network.ingress.forwarded_metadata_key_file;
        started
            .network
            .ingress
            .forwarded_metadata_key_file
            .clone_from(forwarding);
        KeySource {
            node_file: node_file.map(Path::to_path_buf),
            started,
        }
    }

    /// Reads all the keys and gives them to `ingress`; where one file fails it keeps every key it
    /// holds.
    pub fn reload<D: agentrun_owner_ingress::guest::GuestDial>(
        &self,
        ingress: &Ingress<D>,
    ) -> Result<()> {
        let read;
        let configuration = match &self.node_file {
            Some(path) => {
                read = crate::control::load(path)?;
                &read
            }
            None => &self.started,
        };
        let section = configuration.net();
        let keys = load_ticket_keys(&section).map_err(boxed("read the ticket keys"))?;
        let forwarding = load_forwarding_keys(&section.network.ingress.forwarded_metadata_key_file)
            .map_err(boxed("read the forwarded metadata keys"))?;
        ingress.reload_keys(keys, forwarding);
        Ok(())
    }
}

fn make_private_dir(dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
        .map_err(|error| DaemonError::io("restrict", dir, error))
}

/// Follows the process's signals: `SIGHUP` reloads the ticket keys and the forwarded metadata keys,
/// `SIGUSR2` asks for a hot upgrade, and `SIGTERM`, `SIGINT` or `stop` start the stop.
async fn follow(
    manager: Arc<Manager>,
    keys: KeySource,
    ingress: Arc<Ingress<VsockDial>>,
    upgrades: tokio::sync::mpsc::Sender<()>,
    stop: CancellationToken,
    serving: CancellationToken,
    signals: bool,
) {
    use tokio::signal::unix::{SignalKind, signal};
    let handlers = signals
        .then(|| {
            Some((
                signal(SignalKind::terminate()).ok()?,
                signal(SignalKind::interrupt()).ok()?,
                signal(SignalKind::hangup()).ok()?,
                signal(SignalKind::user_defined2()).ok()?,
            ))
        })
        .flatten();
    let Some((mut terminate, mut interrupt, mut hangup, mut upgrade)) = handlers else {
        stop.cancelled().await;
        manager.stopping("draining");
        serving.cancel();
        return;
    };
    loop {
        tokio::select! {
            () = stop.cancelled() => break,
            _ = terminate.recv() => break,
            _ = interrupt.recv() => break,
            _ = hangup.recv() => match keys.reload(&ingress) {
                Ok(()) => tracing::info!("the ticket and forwarded metadata keys are reloaded"),
                Err(error) => tracing::warn!(%error, "the keys stay as they were"),
            },
            _ = upgrade.recv() => {
                if upgrades.try_send(()).is_err() {
                    tracing::warn!("a hot upgrade is already asked for");
                }
            }
        }
    }
    manager.stopping("draining");
    serving.cancel();
}

#[cfg(test)]
#[path = "net.test.rs"]
mod tests;
