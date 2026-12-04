//! The network process as a whole: its listeners (inherited or bound), the network channel, the
//! data plane, `SIGHUP` (the ticket keys) and `SIGUSR2` (the hot upgrade).

use std::ffi::OsString;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;

use agentrun_node_channel::net::v1 as wire;
use snafu::ResultExt;
use tokio::net::{TcpListener, UnixListener};
use tokio_util::sync::CancellationToken;

use crate::channel::ChannelServer;
use crate::error::{BindSnafu, Result, UpgradeRefusedSnafu, UpgradeSnafu};
use crate::guest::GuestDial;
use crate::server::{ListenerTransport, serve};
use crate::service::Ingress;
use crate::upgrade::{
    CANDIDATE_DEADLINE, HANDOFF_NAME, Inherited, UpgradeGuard, confirm_serving, hand_off,
    notify_main_ready, predecessor_exit, receive_state, spawn_candidate,
};

/// The name of the data-plane listener's descriptor.
pub const DATA_LISTENER: &str = "data";

/// The name of the network channel listener's descriptor.
pub const CHANNEL_LISTENER: &str = "net";

/// The listeners of the process, as descriptors it keeps for a candidate.
#[derive(Debug)]
pub struct Listeners {
    /// The data-plane listener.
    pub data: std::net::TcpListener,
    /// The network channel listener, `<run_dir>/net/net.sock`.
    pub channel: std::os::unix::net::UnixListener,
}

impl Listeners {
    /// The inherited listeners where both are, else listeners bound now.
    pub fn take_or_bind(
        inherited: &mut Inherited,
        data: std::net::SocketAddr,
        channel: &std::path::Path,
    ) -> Result<Listeners> {
        if let (Some(data_fd), Some(channel_fd)) = (
            inherited.take(DATA_LISTENER),
            inherited.take(CHANNEL_LISTENER),
        ) {
            return Ok(Listeners {
                data: std::net::TcpListener::from(data_fd),
                channel: std::os::unix::net::UnixListener::from(channel_fd),
            });
        }
        let bound = std::net::TcpListener::bind(data).context(BindSnafu {
            what: "data-plane listener",
            listen: data.to_string(),
        })?;
        let _ = std::fs::remove_file(channel);
        let socket = std::os::unix::net::UnixListener::bind(channel).context(BindSnafu {
            what: "network channel listener",
            listen: channel.display().to_string(),
        })?;
        set_owner_only(channel)?;
        Ok(Listeners {
            data: bound,
            channel: socket,
        })
    }

    fn duplicate(&self) -> Result<(OwnedFd, OwnedFd)> {
        let data = self.data.try_clone().context(UpgradeSnafu {
            step: "keep the data listener",
        })?;
        let channel = self.channel.try_clone().context(UpgradeSnafu {
            step: "keep the channel listener",
        })?;
        Ok((OwnedFd::from(data), OwnedFd::from(channel)))
    }
}

fn set_owner_only(path: &std::path::Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).context(BindSnafu {
        what: "network channel listener",
        listen: path.display().to_string(),
    })
}

/// The network process: owner ingress, the channel's server, and the upgrade's state.
pub struct NetworkProcess<D> {
    ingress: Arc<Ingress<D>>,
    channel: Arc<ChannelServer<D>>,
    transport: ListenerTransport,
    guard: Arc<UpgradeGuard>,
    executable: PathBuf,
    arguments: Vec<OsString>,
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
            executable,
            arguments,
        }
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
        let (data_fd, channel_fd) = listeners.duplicate()?;
        listeners.data.set_nonblocking(true).context(UpgradeSnafu {
            step: "serve the data listener",
        })?;
        listeners
            .channel
            .set_nonblocking(true)
            .context(UpgradeSnafu {
                step: "serve the channel listener",
            })?;
        let data = TcpListener::from_std(listeners.data).context(UpgradeSnafu {
            step: "serve the data listener",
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
            self.channel_state(state);
        }

        let channel_stop = CancellationToken::new();
        tokio::spawn(Arc::clone(&self.channel).serve(channel, channel_stop.clone()));
        let serving = tokio::spawn(serve(
            Arc::clone(&self.ingress),
            data,
            self.transport.clone(),
            accepting.clone(),
        ));

        if let Some(mut stream) = handoff {
            tokio::time::timeout(CANDIDATE_DEADLINE, confirm_serving(&mut stream))
                .await
                .map_err(|_| {
                    UpgradeRefusedSnafu {
                        reason: "the predecessor did not accept the handoff in time",
                    }
                    .build()
                })??;
            if let Err(error) = notify_main_ready() {
                tracing::warn!(%error, "the service manager was not told of the handoff");
            }
            let guard = Arc::clone(&self.guard);
            tokio::spawn(async move {
                predecessor_exit(&mut stream).await;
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
                    match self.upgrade(&data_fd, &channel_fd).await {
                        Ok(handoff) => {
                            accepting.cancel();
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
        // Agent streams end at the handoff, so their clients reconnect to the candidate.
        self.ingress.stops.agents.cancel();
        let _ = serving.await;
        drop(successor);
        Ok(())
    }

    fn channel_state(&self, state: wire::State) {
        let routes = state
            .routes
            .into_iter()
            .filter_map(|route| crate::route::Route::from_wire(route).ok())
            .collect();
        for (route, sessions) in self.ingress.table.restate(routes) {
            crate::sdk::follow(&route, &sessions, &self.ingress.link);
        }
    }

    /// Starts a candidate and hands off to it; on any failure the candidate is killed and this
    /// process goes on accepting.
    async fn upgrade(&self, data: &OwnedFd, channel: &OwnedFd) -> Result<tokio::net::UnixStream> {
        if !self.guard.try_begin() {
            return UpgradeRefusedSnafu {
                reason: "an upgrade runs, or a predecessor still drains",
            }
            .fail();
        }
        let result = self.hand_off_to_candidate(data, channel).await;
        if result.is_err() {
            self.guard.release();
        }
        result
    }

    async fn hand_off_to_candidate(
        &self,
        data: &OwnedFd,
        channel: &OwnedFd,
    ) -> Result<tokio::net::UnixStream> {
        let (ours, theirs) = std::os::unix::net::UnixStream::pair().context(UpgradeSnafu {
            step: "make the handoff pair",
        })?;
        let theirs = OwnedFd::from(theirs);
        let mut child = spawn_candidate(
            &self.executable,
            &self.arguments,
            &[
                (DATA_LISTENER, data),
                (CHANNEL_LISTENER, channel),
                (HANDOFF_NAME, &theirs),
            ],
        )?;
        drop(theirs);
        ours.set_nonblocking(true).context(UpgradeSnafu {
            step: "use the handoff pair",
        })?;
        let mut stream = tokio::net::UnixStream::from_std(ours).context(UpgradeSnafu {
            step: "use the handoff pair",
        })?;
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
        let handed =
            tokio::time::timeout(CANDIDATE_DEADLINE, hand_off(&mut stream, state, || {})).await;
        match handed {
            Ok(Ok(())) => Ok(stream),
            Ok(Err(error)) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                UpgradeRefusedSnafu {
                    reason: "the candidate was not ready within 15 s",
                }
                .fail()
            }
        }
    }
}

#[cfg(test)]
#[path = "process.test.rs"]
mod tests;
