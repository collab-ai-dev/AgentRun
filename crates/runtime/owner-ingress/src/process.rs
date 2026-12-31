//! The network process as a whole: its listeners (inherited or bound), the network channel, the
//! data plane, its metrics, `SIGHUP` (the ticket keys) and `SIGUSR2` (the hot upgrade).

use std::ffi::OsString;
use std::io;
use std::net::SocketAddr;
use std::os::fd::{AsFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_node_channel::net::v1 as wire;
use agentrun_telemetry::MetricsAccess;
use snafu::{ResultExt, ensure};
use tokio::net::UnixListener;
use tokio_util::sync::CancellationToken;

use crate::channel::ChannelServer;
use crate::error::{BindSnafu, ListenerMovedSnafu, Result, UpgradeRefusedSnafu, UpgradeSnafu};
use crate::guest::GuestDial;
use crate::server::{ListenerTransport, serve};
use crate::service::Ingress;
use crate::unit::{Unit, bind_once_closed};
use crate::upgrade::{
    CANDIDATE_DEADLINE, HANDOFF_NAME, Inherited, UpgradeGuard, confirm_serving, hand_off,
    predecessor_exit, receive_state, spawn_candidate,
};

/// The name of the data-plane listener's descriptor.
pub const DATA_LISTENER: &str = "data";

/// The name of the network channel listener's descriptor.
pub const CHANNEL_LISTENER: &str = "net";

/// The name of the metrics listener's descriptor.
pub const METRICS_LISTENER: &str = "metrics";

/// The connections that wait at most until the process accepts them. It is the buffer of a restart,
/// through which the unit keeps the listener: at a few thousand connections a second the standard
/// library's 128 fill within a tenth of a second, and a connection past them is asked for again only
/// after a second. The kernel takes `net.core.somaxconn` where that is less.
pub const BACKLOG: i32 = 4_096;

/// The listeners of the process, as descriptors it keeps for a candidate.
#[derive(Debug)]
pub struct Listeners {
    /// The data-plane listener.
    pub data: std::net::TcpListener,
    /// The network channel listener, `<run_dir>/net/net.sock`.
    pub channel: std::os::unix::net::UnixListener,
    /// The metrics listener, where there is one ([`Listeners::take_or_bind_metrics`]).
    pub metrics: Option<std::net::TcpListener>,
}

impl Listeners {
    /// The data-plane listener at `data` and the channel's at `channel`: each the inherited one
    /// where that is bound there, else one bound now, which `unit` keeps from here on.
    pub fn take_or_bind(
        inherited: &mut Inherited,
        unit: &dyn Unit,
        data: SocketAddr,
        channel: &Path,
    ) -> Result<Listeners> {
        let mut places = Places { inherited, unit };
        Ok(Listeners {
            data: places.tcp(DATA_LISTENER, "data-plane listener", data)?,
            channel: places.take_or_bind(
                CHANNEL_LISTENER,
                "network channel listener",
                &channel.display().to_string(),
                |kept: &std::os::unix::net::UnixListener| {
                    // A socket whose name is gone is one that nobody can dial.
                    let at = kept.local_addr().ok();
                    at.is_some_and(|at| at.as_pathname() == Some(channel)) && channel.exists()
                },
                || {
                    remove_socket(channel)?;
                    let bound = std::os::unix::net::UnixListener::bind(channel)?;
                    set_owner_only(channel)?;
                    Ok(bound)
                },
            )?,
            metrics: None,
        })
    }

    /// The metrics listener at `listen`, taken or bound as the others are. A process whose metrics
    /// listener cannot bind goes on without metrics and with its data plane.
    pub fn take_or_bind_metrics(
        &mut self,
        inherited: &mut Inherited,
        unit: &dyn Unit,
        listen: SocketAddr,
    ) -> Result<()> {
        let mut places = Places { inherited, unit };
        self.metrics = Some(places.tcp(METRICS_LISTENER, "metrics listener", listen)?);
        Ok(())
    }

    fn duplicate(&self) -> Result<Kept> {
        let data = self.data.try_clone().context(UpgradeSnafu {
            step: "keep the data listener",
        })?;
        let channel = self.channel.try_clone().context(UpgradeSnafu {
            step: "keep the channel listener",
        })?;
        let metrics = self
            .metrics
            .as_ref()
            .map(std::net::TcpListener::try_clone)
            .transpose()
            .context(UpgradeSnafu {
                step: "keep the metrics listener",
            })?;
        Ok(Kept {
            data: OwnedFd::from(data),
            channel: OwnedFd::from(channel),
            metrics: metrics.map(OwnedFd::from),
        })
    }
}

/// Where a start finds its listeners: among what it inherited, or by binding them.
struct Places<'a> {
    inherited: &'a mut Inherited,
    unit: &'a dyn Unit,
}

impl Places<'_> {
    fn tcp(
        &mut self,
        name: &'static str,
        what: &'static str,
        listen: SocketAddr,
    ) -> Result<std::net::TcpListener> {
        self.take_or_bind(
            name,
            what,
            &listen.to_string(),
            |kept: &std::net::TcpListener| {
                let at = kept.local_addr().ok();
                // Port 0 asks for any.
                at.is_some_and(|at| {
                    at.ip() == listen.ip() && (listen.port() == 0 || at.port() == listen.port())
                })
            },
            || std::net::TcpListener::bind(listen),
        )
    }

    /// The inherited listener `name` where it `is_wanted`, else the one that `bind` makes at
    /// `listen`. A listener that is bound elsewhere is closed, here and in the unit's store, before
    /// the new one is bound: the operator moved it, and the two may overlap. A candidate moves none,
    /// for its predecessor may serve on.
    fn take_or_bind<L: From<OwnedFd> + AsFd>(
        &mut self,
        name: &'static str,
        what: &'static str,
        listen: &str,
        is_wanted: impl FnOnce(&L) -> bool,
        bind: impl Fn() -> io::Result<L>,
    ) -> Result<L> {
        let queue = |listener: &L| rustix::net::listen(listener, BACKLOG);
        let mut moved = false;
        if let Some(fd) = self.inherited.take(name) {
            let kept = L::from(fd);
            // On a socket that listens already this sets its backlog.
            if is_wanted(&kept) && queue(&kept).is_ok() {
                return Ok(kept);
            }
            ensure!(
                !self.inherited.from_predecessor,
                ListenerMovedSnafu { what, listen }
            );
            tracing::info!(
                listener = name,
                listen,
                "a kept listener is bound elsewhere"
            );
            drop(kept);
            self.unit.forget(name);
            moved = true;
        }
        let bound = if moved {
            bind_once_closed(bind)
        } else {
            bind()
        };
        let bound = bound
            .and_then(|bound| {
                queue(&bound)?;
                Ok(bound)
            })
            .context(BindSnafu { what, listen })?;
        // What a candidate binds, the next start binds and keeps: it is not the unit's yet.
        if !self.inherited.from_predecessor {
            self.unit.keep(name, bound.as_fd());
        }
        Ok(bound)
    }
}

/// The listeners' descriptors the process keeps for a candidate.
struct Kept {
    data: OwnedFd,
    channel: OwnedFd,
    metrics: Option<OwnedFd>,
}

/// Removes the socket that an earlier process left at `path`. Anything else there is somebody's
/// file, which the settings name by mistake.
fn remove_socket(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::FileTypeExt;
    match std::fs::symlink_metadata(path) {
        Ok(found) if found.file_type().is_socket() => std::fs::remove_file(path),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} is no socket: it is left as it is", path.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn set_owner_only(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

/// The network process: owner ingress, the channel's server, and the upgrade's state.
pub struct NetworkProcess<D> {
    ingress: Arc<Ingress<D>>,
    channel: Arc<ChannelServer<D>>,
    transport: ListenerTransport,
    guard: Arc<UpgradeGuard>,
    unit: Arc<dyn Unit>,
    executable: PathBuf,
    arguments: Vec<OsString>,
    scraped: Option<(&'static agentrun_metrics::Registry, MetricsAccess)>,
}

impl<D> std::fmt::Debug for NetworkProcess<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetworkProcess")
            .field("executable", &self.executable)
            .finish_non_exhaustive()
    }
}

impl<D: GuestDial> NetworkProcess<D> {
    /// The process over `ingress`, accepting channel peers of `control_uid`, re-executing
    /// `executable` with `arguments` for a hot upgrade.
    pub fn new(
        ingress: Arc<Ingress<D>>,
        control_uid: Option<u32>,
        transport: ListenerTransport,
        executable: PathBuf,
        arguments: Vec<OsString>,
    ) -> Self {
        NetworkProcess {
            channel: Arc::new(ChannelServer::new(Arc::clone(&ingress), control_uid)),
            ingress,
            transport,
            guard: Arc::new(UpgradeGuard::new()),
            unit: Arc::new(()),
            executable,
            arguments,
            scraped: None,
        }
    }

    /// The same process in the unit `unit`.
    pub fn in_unit(mut self, unit: Arc<dyn Unit>) -> Self {
        self.unit = unit;
        self
    }

    /// The same process serving `GET /metrics` of `registry` on its metrics listener, to the
    /// callers of `access`.
    pub fn with_metrics(
        mut self,
        registry: &'static agentrun_metrics::Registry,
        access: MetricsAccess,
    ) -> Self {
        self.scraped = Some((registry, access));
        self
    }

    /// The process's ingress.
    pub fn ingress(&self) -> &Arc<Ingress<D>> {
        &self.ingress
    }

    /// Serves until a hot upgrade hands off and the drain ends, or `stop`. A candidate (one
    /// whose `inherited` holds the handoff) first takes its predecessor's state and confirms
    /// that it serves.
    pub async fn run(
        &self,
        listeners: Listeners,
        mut inherited: Inherited,
        upgrades: tokio::sync::mpsc::Receiver<()>,
        stop: CancellationToken,
    ) -> Result<()> {
        let accepting = CancellationToken::new();
        let kept = listeners.duplicate()?;
        listeners
            .channel
            .set_nonblocking(true)
            .context(UpgradeSnafu {
                step: "serve the channel listener",
            })?;
        let channel = UnixListener::from_std(listeners.channel).context(UpgradeSnafu {
            step: "serve the channel listener",
        })?;

        let mut handoff = inherited
            .take(HANDOFF_NAME)
            .map(|fd| {
                let stream = std::os::unix::net::UnixStream::from(fd);
                stream.set_nonblocking(true)?;
                tokio::net::UnixStream::from_std(stream)
            })
            .transpose()
            .context(UpgradeSnafu {
                step: "take the handoff",
            })?;
        if let Some(stream) = handoff.as_mut() {
            self.guard.try_begin();
            let state = tokio::time::timeout(CANDIDATE_DEADLINE, receive_state(stream))
                .await
                .map_err(|_| {
                    UpgradeRefusedSnafu {
                        reason: "the predecessor sent no state in time",
                    }
                    .build()
                })??;
            self.ingress.link.withhold_drains(true);
            self.channel_state(state);
        }

        // Served before the data plane: a process that takes sessions answers its scrapes.
        let scrapes = CancellationToken::new();
        if let (Some(listener), Some((registry, access))) = (listeners.metrics, &self.scraped) {
            serve_metrics(listener, access, registry, scrapes.clone());
        }
        let channel_stop = CancellationToken::new();
        let channels = tokio::spawn(Arc::clone(&self.channel).serve(channel, channel_stop.clone()));
        let data = self.transport.listen(listeners.data)?;
        let serving = tokio::spawn(serve(Arc::clone(&self.ingress), data, accepting.clone()));

        if let Some(mut stream) = handoff {
            tokio::time::timeout(CANDIDATE_DEADLINE, confirm_serving(&mut stream))
                .await
                .map_err(|_| {
                    UpgradeRefusedSnafu {
                        reason: "the predecessor did not accept the handoff in time",
                    }
                    .build()
                })??;
            let guard = Arc::clone(&self.guard);
            let ingress = Arc::clone(&self.ingress);
            tokio::spawn(async move {
                predecessor_exit(&mut stream).await;
                ingress.link.withhold_drains(false);
                ingress.table.acknowledge_drained(&ingress.link);
                guard.release();
            });
        }

        let mut upgrades = upgrades;
        // The predecessor's end of a successful handoff, kept open until this process exits:
        // the candidate reads its end as this process's exit.
        let mut successor = None;
        loop {
            tokio::select! {
                () = stop.cancelled() => break,
                asked = upgrades.recv() => {
                    if asked.is_none() {
                        stop.cancelled().await;
                        break;
                    }
                    match self.upgrade(&kept, &stop).await {
                        Ok(handoff) => {
                            accepting.cancel();
                            // The candidate holds the metrics listener too: from here every
                            // scrape reads the process that takes the sessions.
                            scrapes.cancel();
                            successor = Some(handoff);
                            break;
                        }
                        Err(error) => tracing::warn!(%error, "the hot upgrade failed; serving on"),
                    }
                }
            }
        }
        accepting.cancel();
        channel_stop.cancel();
        if successor.is_some() {
            // The control process dials the successor now, which is the only one that accepts:
            // it hears each route's changes there, and here until this process is gone.
            let _ = channels.await;
            self.ingress
                .link
                .send(wire::from_net::Message::HandedOver(wire::HandedOver {}));
        }
        // Agent streams end at the handoff, so their clients reconnect to the candidate.
        self.ingress.stops.agents.cancel();
        let _ = serving.await;
        // A stop's drain is still scraped; the listener's backlog is the next process's.
        scrapes.cancel();
        drop(successor);
        Ok(())
    }

    fn channel_state(&self, state: wire::State) {
        let routes = state
            .routes
            .into_iter()
            .filter_map(crate::route::Route::stated)
            .collect();
        self.ingress.table.restate(routes);
    }

    /// Starts a candidate and hands off to it; on any failure the candidate is killed and this
    /// process goes on accepting.
    async fn upgrade(
        &self,
        kept: &Kept,
        stop: &CancellationToken,
    ) -> Result<tokio::net::UnixStream> {
        if !self.guard.try_begin() {
            return UpgradeRefusedSnafu {
                reason: "an upgrade runs, or a predecessor still drains",
            }
            .fail();
        }
        let result = self.hand_off_to_candidate(kept, stop).await;
        if result.is_err() {
            self.ingress.link.withhold_drains(false);
            self.ingress.table.acknowledge_drained(&self.ingress.link);
            self.guard.release();
        }
        result
    }

    async fn hand_off_to_candidate(
        &self,
        kept: &Kept,
        stop: &CancellationToken,
    ) -> Result<tokio::net::UnixStream> {
        let (ours, theirs) = std::os::unix::net::UnixStream::pair().context(UpgradeSnafu {
            step: "make the handoff pair",
        })?;
        let theirs = OwnedFd::from(theirs);
        let mut descriptors = vec![
            (DATA_LISTENER, &kept.data),
            (CHANNEL_LISTENER, &kept.channel),
            (HANDOFF_NAME, &theirs),
        ];
        if let Some(metrics) = &kept.metrics {
            descriptors.push((METRICS_LISTENER, metrics));
        }
        let mut child = spawn_candidate(&self.executable, &self.arguments, &descriptors)?;
        drop(theirs);
        ours.set_nonblocking(true).context(UpgradeSnafu {
            step: "use the handoff pair",
        })?;
        let mut stream = tokio::net::UnixStream::from_std(ours).context(UpgradeSnafu {
            step: "use the handoff pair",
        })?;
        // From here the candidate may admit calls this process does not know: what it says of a
        // drained route would be said of its own calls alone.
        self.ingress.link.withhold_drains(true);
        let state = wire::State {
            routes: self
                .ingress
                .table
                .routes()
                .iter()
                .map(|route| route.to_wire())
                .collect(),
            admissions: Vec::new(),
            retiring: Vec::new(),
        };
        // Both processes accept from the candidate's readiness until this one sees the
        // handoff through; the caller stops accepting then.
        let named = AtomicBool::new(false);
        let serving = async {
            named.store(true, Ordering::Relaxed);
            self.name_main_process(child.id()).await;
        };
        // A stop does not wait for a candidate that says nothing.
        let handed = tokio::select! {
            handed = tokio::time::timeout(
                CANDIDATE_DEADLINE,
                hand_off(&mut stream, state, serving),
            ) => handed,
            () = stop.cancelled() => Ok(UpgradeRefusedSnafu {
                reason: "the process stops",
            }
            .fail()),
        };
        let error = match handed {
            Ok(Ok(())) => return Ok(stream),
            Ok(Err(error)) => error,
            Err(_) => UpgradeRefusedSnafu {
                reason: "the candidate was not ready within 15 s",
            }
            .build(),
        };
        // Before the candidate ends: its end as the main process would be the unit's.
        if named.load(Ordering::Relaxed) {
            self.name_main_process(std::process::id()).await;
        }
        let _ = child.kill();
        let _ = child.wait();
        Err(error)
    }

    /// The unit's main process is `pid`, once the service manager has heard it.
    async fn name_main_process(&self, pid: u32) {
        let unit = Arc::clone(&self.unit);
        let _ = tokio::task::spawn_blocking(move || unit.main_process(pid)).await;
    }
}

/// Serves `GET /metrics` of `registry` on `listener` until `stop`, on a task of its own. A
/// listener that cannot be served is logged: sessions never wait on metrics.
fn serve_metrics(
    listener: std::net::TcpListener,
    access: &MetricsAccess,
    registry: &'static agentrun_metrics::Registry,
    stop: CancellationToken,
) {
    match agentrun_telemetry::MetricsListener::from_tcp(listener, access, registry) {
        Ok(listener) => {
            tracing::info!(address = %listener.local_address(), "the network process serves its metrics");
            tokio::spawn(listener.serve(stop.cancelled_owned()));
        }
        Err(error) => tracing::warn!(%error, "the process serves no metrics"),
    }
}

#[cfg(test)]
#[path = "process.test.rs"]
mod tests;
