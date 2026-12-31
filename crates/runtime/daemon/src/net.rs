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
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_capability::{CAPABILITY_ENABLED, HostCapabilities, HostProber, Process};
use agentrun_node_config::{Listen, NetSection, NodeConfiguration};
use agentrun_owner_ingress::guest::VsockDial;
use agentrun_owner_ingress::process::{BACKLOG, Listeners, NetworkProcess};
use agentrun_owner_ingress::server::ListenerTransport;
use agentrun_owner_ingress::{
    ControlLink, Ingress, IngressConfig, RouteTable, Unit, load_forwarding_keys, load_ticket_keys,
};
use agentrun_telemetry::MetricsAccess;
use agentrun_tls::{HopIdentity, IdentityFiles};
use tokio::signal::unix::{Signal, SignalKind, signal};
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

/// Says where the host holds the data listener's queue below what the process asks for.
fn warn_of_a_short_queue() {
    let limit = std::fs::read_to_string("/proc/sys/net/core/somaxconn").ok();
    let limit = limit.and_then(|text| text.trim().parse::<i32>().ok());
    if let Some(limit) = limit.filter(|limit| *limit < BACKLOG) {
        tracing::warn!(
            limit,
            wanted = BACKLOG,
            "net.core.somaxconn is low: a restart drops the connections that do not fit its queue"
        );
    }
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
    REGISTRY.register(&CAPABILITY_ENABLED);
    &REGISTRY
}

/// The signals that ask the running process for something: `SIGHUP` and `SIGUSR2`. Each ends a
/// process that does not catch it, so a unit's process catches both before anything else, and
/// answers what came meanwhile once it serves.
#[derive(Debug)]
pub struct Asked {
    hangup: Signal,
    upgrade: Signal,
}

impl Asked {
    /// Catches the two from here on.
    pub fn catch() -> Result<Self> {
        let refused =
            |error| DaemonError::refused(format!("the signals cannot be caught: {error}"));
        // The handlers are the process's, and stay when this runtime goes. It has no thread: the
        // process has yet to restrict itself, and each of its threads with it.
        let catching = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()
            .map_err(refused)?;
        let _entered = catching.enter();
        Ok(Asked {
            hangup: signal(SignalKind::hangup()).map_err(refused)?,
            upgrade: signal(SignalKind::user_defined2()).map_err(refused)?,
        })
    }
}

/// Every signal that the serving process follows.
struct Signals {
    asked: Asked,
    terminate: Signal,
    interrupt: Signal,
}

impl Signals {
    fn catch(asked: Asked) -> Result<Self> {
        let refused =
            |error| DaemonError::refused(format!("the signals cannot be caught: {error}"));
        Ok(Signals {
            asked,
            terminate: signal(SignalKind::terminate()).map_err(refused)?,
            interrupt: signal(SignalKind::interrupt()).map_err(refused)?,
        })
    }
}

/// Runs the network process until `stop`, a hot upgrade's handoff or, with the signals of `asked`,
/// a stop signal; a `SIGHUP` reads the ticket keys and the forwarded metadata keys of `node_file`
/// again.
pub fn run(
    configuration: &NodeConfiguration,
    node_file: Option<&Path>,
    manager: Arc<Manager>,
    stop: CancellationToken,
    mode: RunMode,
    asked: Option<Asked>,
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
        warn_of_a_short_queue();
        progress.enter("decide the host capabilities");
        let wanted = decided_capabilities(Process::Network, None, configuration);
        let prober = HostProber::new(probe_context(Some(configuration)));
        HostCapabilities::decide(Process::Network, &wanted, &prober, &CAPABILITY_ENABLED)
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

    check_threads(settings.serving_threads)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(settings.serving_threads)
        .max_blocking_threads(BLOCKING_THREADS)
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
        let unit: &dyn Unit = &**manager;
        let mut listeners =
            Listeners::take_or_bind(&mut inherited, unit, settings.data, &settings.channel)
                .map_err(boxed("bind the listeners"))?;
        // A listener that cannot bind is logged and the process serves on without it: a
        // session never waits on metrics.
        if let Err(error) = listeners.take_or_bind_metrics(&mut inherited, unit, settings.metrics) {
            tracing::warn!(%error, "the process serves no metrics");
        }
        let data = listeners.data.local_addr().map_err(|error| {
            DaemonError::io("read the data listener of", &settings.channel, error)
        })?;
        let (executable, arguments) = upgrade_command();
        let process = NetworkProcess::new(
            Arc::clone(&ingress),
            settings.control_uid,
            transport,
            executable,
            arguments,
        )
        .in_unit(Arc::clone(manager) as Arc<dyn Unit>)
        .with_metrics(net_metrics(), settings.metrics_access.clone());
        let (upgrades, wanted) = tokio::sync::mpsc::channel(1);
        let serving = CancellationToken::new();
        // Before the service manager hears that the process is up, which may ask it at once.
        let signals = asked.map(Signals::catch).transpose()?;
        tokio::spawn(follow(
            Arc::clone(manager),
            KeySource::new(configuration, node_file),
            Arc::clone(&ingress),
            upgrades,
            stop,
            serving.clone(),
            signals,
        ));

        if mode.signals {
            let stop = serving.clone();
            tokio::spawn(agentrun_tls::keep_identities(stop.cancelled_owned()));
        }

        progress.enter("send READY=1");
        // Its predecessor names a candidate to the service manager when it hands off.
        if !candidate {
            manager.ready(&format!("serves on {data}"));
        }
        let watchdog = CancellationToken::new();
        {
            let manager = Arc::clone(manager);
            let ingress = Arc::clone(&ingress);
            let stop = watchdog.clone();
            tokio::spawn(async move {
                // The probe takes the route table's locks as a request would: where one of them
                // is never given back it does not return, and the watchdog hears nothing.
                let alive = move || {
                    ingress.table().probe();
                    true
                };
                manager.feed_watchdog(alive, stop).await;
            });
        }

        progress.enter("serve");
        let served = process.run(listeners, inherited, wanted, serving).await;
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

/// The threads for work that waits: the pictures of screens above all, a quarter of the CPUs at
/// once.
const BLOCKING_THREADS: usize = 64;
/// The threads that the process starts beside its runtime: its log, its metrics and the libraries'.
const OTHER_THREADS: u64 = 32;

/// Refuses the start where the host lets this process have fewer threads than it may need: the
/// first that could not start would be one of a busy moment.
fn check_threads(serving: usize) -> Result<()> {
    let terms = vec![
        ("serving threads", serving as u64),
        ("blocking threads", BLOCKING_THREADS as u64),
        ("the process's other threads", OTHER_THREADS),
    ];
    agentrun_remote::ThreadBound { terms }
        .check(&agentrun_remote::bound::host_thread_limits())
        .map_err(boxed("count the network process's threads"))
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
    signals: Option<Signals>,
) {
    let Some(mut signals) = signals else {
        stop.cancelled().await;
        manager.stopping("draining");
        serving.cancel();
        return;
    };
    loop {
        tokio::select! {
            () = stop.cancelled() => break,
            _ = signals.terminate.recv() => break,
            _ = signals.interrupt.recv() => break,
            _ = signals.asked.hangup.recv() => match keys.reload(&ingress) {
                Ok(()) => tracing::info!("the ticket and forwarded metadata keys are reloaded"),
                Err(error) => tracing::warn!(%error, "the keys stay as they were"),
            },
            _ = signals.asked.upgrade.recv() => {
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
