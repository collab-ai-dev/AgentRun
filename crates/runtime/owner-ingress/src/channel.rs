//! The network process's side of the network channel: the control process dials
//! `<run_dir>/net/net.sock`; the first message of a management connection is a `State`; an
//! `Inspect` connection is answered with an `Inventory` and closed. Each connection keeps the
//! channel's discipline at its serving end (`agentrun_node_channel::net::session`).
//!
//! A newer management connection replaces the older one, and what was queued on the older one is
//! dropped. Routes never wait behind anything: `Route`, `Unroute` and `Resumed` are applied as
//! they are read. A change this process does not know ends the connection, and the control
//! process states everything again when it reconnects. The process answers every second with a
//! `Beat`: its status and the activity of every routed sandbox that had a session.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_identity::SandboxId;
use agentrun_node_channel::net::session::{Delivery, ServerSession, SessionEnd};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{FRAME_HEADER_BYTES, encode_frame, frame_length};
use parking_lot::Mutex;
use prost::Message;
use snafu::ResultExt;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::clock::unix_secs;
use crate::control::{OUTBOUND_QUEUE, envelope};
use crate::error::{
    ChannelFrameSnafu, ChannelIoSnafu, ChannelRefusedSnafu, IngressError, PeerRefusedSnafu, Result,
    UnknownChangeSnafu,
};
use crate::guest::GuestDial;
use crate::metrics::METRICS;
use crate::route::Route;
use crate::service::Ingress;

/// How often the process beats.
pub const BEAT_INTERVAL: Duration = Duration::from_secs(1);

/// The network channel's server.
pub struct ChannelServer<D> {
    ingress: Arc<Ingress<D>>,
    control_uid: Option<u32>,
    next_connection: AtomicU64,
    /// The management connection that states the node now, and what ends it.
    current: Mutex<Option<(u64, CancellationToken)>>,
    started_at: i64,
}

impl<D> std::fmt::Debug for ChannelServer<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChannelServer")
            .field("control_uid", &self.control_uid)
            .finish_non_exhaustive()
    }
}

impl<D: GuestDial> ChannelServer<D> {
    /// A server applying what the control process sends to `ingress`, accepting only peers of
    /// `control_uid` (every peer where it is `None`, as in development).
    pub fn new(ingress: Arc<Ingress<D>>, control_uid: Option<u32>) -> Self {
        ChannelServer {
            ingress,
            control_uid,
            next_connection: AtomicU64::new(1),
            current: Mutex::new(None),
            started_at: unix_secs(),
        }
    }

    /// Accepts connections on `listener` until `stop`.
    pub async fn serve(self: Arc<Self>, listener: UnixListener, stop: CancellationToken) {
        loop {
            let accepted = tokio::select! {
                accepted = listener.accept() => accepted,
                () = stop.cancelled() => return,
            };
            match accepted {
                Ok((stream, _)) => {
                    let server = Arc::clone(&self);
                    tokio::spawn(async move {
                        if let Err(error) = server.connection(stream).await {
                            tracing::info!(%error, "a network channel connection ended");
                        }
                    });
                }
                Err(error) => {
                    tracing::warn!(%error, "the network channel's accept failed");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    }

    /// Serves one connection to its end.
    pub async fn connection(self: &Arc<Self>, stream: UnixStream) -> Result<()> {
        if let Some(expected) = self.control_uid {
            let uid = stream
                .peer_cred()
                .context(ChannelIoSnafu {
                    what: "read the peer's credentials",
                })?
                .uid();
            if uid != expected {
                METRICS.channel_refusals_total.inc();
                let (_, mut writer) = stream.into_split();
                let refused = wire::from_net::Message::Refused(wire::Refused {
                    reason: format!("peer uid {uid} is not the control account"),
                });
                let _ = write_message(&mut writer, &envelope(refused)).await;
                return PeerRefusedSnafu { uid, expected }.fail();
            }
        }
        let (mut reader, mut writer) = stream.into_split();
        let mut session = Session::default();
        match session.next(&mut reader).await? {
            Delivery::Inspect => {
                let inventory = wire::from_net::Message::Inventory(wire::Inventory {
                    status: Some(self.status()),
                    worker: None,
                    admissions: Vec::new(),
                });
                write_message(&mut writer, &envelope(inventory)).await
            }
            Delivery::State(state) => self.manage(state, session, reader, writer).await,
            Delivery::End(end) => end_connection(&mut writer, end).await,
            Delivery::Immediate(_) | Delivery::Queued => ChannelRefusedSnafu {
                reason: "a connection began with neither its state nor an inspection",
            }
            .fail(),
        }
    }

    async fn manage<R, W>(
        self: &Arc<Self>,
        state: wire::State,
        mut session: Session,
        mut reader: R,
        writer: W,
    ) -> Result<()>
    where
        R: AsyncRead + Unpin,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let ended = CancellationToken::new();
        let (sender, outbound) = mpsc::channel(OUTBOUND_QUEUE);
        let id = {
            let mut current = self.current.lock();
            let id = self.next_connection.fetch_add(1, Ordering::Relaxed);
            if let Some((_, older)) = current.replace((id, ended.clone())) {
                older.cancel();
            }
            self.ingress.link.attach(id, sender);
            // Nobody answers what was asked on the older one.
            self.ingress.wakes.abandon_all();
            self.restate(state);
            id
        };
        tracing::info!(connection = id, "a control process is connected");
        let beats = Arc::clone(self);
        let writing = tokio::spawn(beats.write_loop(outbound, writer, ended.clone()));

        let result = loop {
            let delivery = tokio::select! {
                biased;
                () = ended.cancelled() => break Ok(()),
                delivery = session.next(&mut reader) => delivery,
            };
            // Held while the delivery is applied: nothing of a replaced connection comes after the
            // state that the newer one gave.
            let current = self.current.lock();
            if current.as_ref().is_none_or(|(held, _)| *held != id) {
                break Ok(());
            }
            let applied = match delivery {
                Ok(Delivery::State(state)) => {
                    self.restate(state);
                    Ok(())
                }
                Ok(Delivery::Immediate(message)) => self.apply(*message),
                Ok(Delivery::Queued) => session.drain(|message| self.apply(message)),
                Ok(Delivery::End(end)) => {
                    // Best effort: the connection ends with it.
                    if let Some(message) = end.refusal().and_then(|refusal| refusal.message) {
                        self.ingress.link.send(message);
                    }
                    Err(end_error(end))
                }
                Ok(Delivery::Inspect) => ChannelRefusedSnafu {
                    reason: "an inspection is valid only first",
                }
                .fail(),
                Err(error) => Err(error),
            };
            drop(current);
            if let Err(error) = applied {
                break Err(error);
            }
        };
        ended.cancel();
        writing.abort();
        if self.ingress.link.detach(id) {
            self.ingress.wakes.abandon_all();
        }
        result
    }

    async fn write_loop<W>(
        self: Arc<Self>,
        mut outbound: mpsc::Receiver<wire::FromNet>,
        mut writer: W,
        ended: CancellationToken,
    ) where
        W: AsyncWrite + Unpin,
    {
        let mut beat = tokio::time::interval(BEAT_INTERVAL);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let message = tokio::select! {
                message = outbound.recv() => match message {
                    Some(message) => message,
                    None => break,
                },
                _ = beat.tick() => {
                    // What was owed while the queue was full or a predecessor still served.
                    self.ingress.table.acknowledge_drained(&self.ingress.link);
                    envelope(wire::from_net::Message::Beat(self.beat()))
                }
                () = ended.cancelled() => break,
            };
            if write_message(&mut writer, &message).await.is_err() {
                break;
            }
        }
        ended.cancel();
    }

    /// Applies one message of a management connection.
    fn apply(&self, message: wire::to_net::Message) -> Result<()> {
        use wire::to_net::Message as M;
        let link = &self.ingress.link;
        match message {
            M::State(state) => self.restate(state),
            M::Route(change) => {
                if let Some(route) = change.route {
                    self.apply_route(route);
                }
            }
            M::Unroute(unroute) => {
                if let Ok(sandbox) = SandboxId::parse(&unroute.sandbox_id) {
                    self.ingress.table.remove(&sandbox);
                }
            }
            M::Resumed(resumed) => self.ingress.wakes.resumed(resumed),
            // Admissions are the egress workers': this process serves none.
            M::Admit(admit) => {
                let key = admit.identity.map(|identity| wire::AdmissionKey {
                    network_epoch: identity.network_epoch,
                    mark: identity.mark,
                });
                link.send(wire::from_net::Message::AdmitRefused(wire::AdmitRefused {
                    key,
                    reason: "owner ingress serves no admission".into(),
                }));
            }
            M::Retire(retire) => {
                link.send(wire::from_net::Message::Retired(wire::Retired {
                    key: retire.key,
                }));
            }
            M::Usage(ask) => {
                link.send(wire::from_net::Message::Usage(wire::UsageAnswer {
                    ask: ask.ask,
                    traffic: None,
                }));
            }
            M::Idle(ask) => {
                let sandbox = SandboxId::parse(&ask.sandbox_id).ok();
                let activity = sandbox.and_then(|sandbox| {
                    let state = self.ingress.table.hold_if_idle(&sandbox)?;
                    Some(activity(sandbox, state))
                });
                link.send(wire::from_net::Message::Idle(wire::IdleAnswer {
                    ask: ask.ask,
                    activity,
                }));
            }
            M::ExportAdd(add) => {
                link.send(wire::from_net::Message::ExportAdded(wire::ExportAdded {
                    ask: add.ask,
                    refused: Some("owner ingress serves no export".into()),
                }));
            }
            M::PolicyTransfer(transfer) => {
                link.send(wire::from_net::Message::PolicyTransferAck(
                    wire::PolicyTransferAck {
                        operation: transfer.operation,
                        key: transfer.next.map(|next| wire::AdmissionKey {
                            network_epoch: next.network_epoch,
                            mark: next.mark,
                        }),
                        phase: transfer.phase,
                        error: Some("owner ingress serves no admission".into()),
                    },
                ));
            }
            M::PolicyContent(_)
            | M::PolicyBinding(_)
            | M::ForgetPolicyContent(_)
            | M::ExportImage(_) => {}
            M::Inspect(_) => {
                return ChannelRefusedSnafu {
                    reason: "an inspection is valid only first",
                }
                .fail();
            }
        }
        Ok(())
    }

    fn restate(&self, state: wire::State) {
        let routes = state.routes.into_iter().filter_map(Route::stated);
        let routes = routes.collect();
        for (route, sessions) in self.ingress.table.restate(routes) {
            sessions
                .sdk
                .acknowledge(route.sandbox_id, &self.ingress.link);
        }
    }

    fn apply_route(&self, route: wire::Route) {
        let Some(route) = Route::stated(route) else {
            return;
        };
        let sandbox = route.sandbox_id;
        let sessions = self.ingress.table.upsert(route);
        sessions.sdk.acknowledge(sandbox, &self.ingress.link);
    }

    /// The process's status.
    pub fn status(&self) -> wire::Status {
        wire::Status {
            pid: i32::try_from(std::process::id()).unwrap_or(i32::MAX),
            start_time: process_start_time(),
            started_at: self.started_at,
            active_sessions: u64::from(self.ingress.limits.open()),
            routes: self.ingress.table.len() as u64,
            admissions: 0,
        }
    }

    /// A beat: the status and the activity of every routed sandbox that had a session.
    pub fn beat(&self) -> wire::Beat {
        let states = self.ingress.table.activity().into_iter();
        wire::Beat {
            status: Some(self.status()),
            activity: states
                .map(|(sandbox, state)| activity(sandbox, state))
                .collect(),
        }
    }
}

/// What the channel says of a sandbox that is busy, or idle since a Unix time.
fn activity(sandbox: SandboxId, state: Result<(), i64>) -> wire::Activity {
    wire::Activity {
        sandbox_id: sandbox.to_string(),
        idle: Some(match state {
            Ok(()) => wire::activity::Idle::Busy(wire::Busy {}),
            Err(since) => wire::activity::Idle::Since(since),
        }),
    }
}

/// One connection's discipline. Owner ingress serves no admission and takes no descriptor: a
/// frame of a descriptor-carrying kind is answered as any other, and what the frame carried is
/// dropped as its bytes are read.
#[derive(Debug, Default)]
struct Session {
    session: ServerSession<()>,
}

impl Session {
    /// The next frame's delivery.
    async fn next<R: AsyncRead + Unpin>(&mut self, reader: &mut R) -> Result<Delivery> {
        let frame = read_frame(reader).await?;
        self.session
            .receive(&frame, || Some(()))
            .context(ChannelFrameSnafu)
    }

    /// Applies every queued message, in order.
    fn drain(&mut self, mut apply: impl FnMut(wire::to_net::Message) -> Result<()>) -> Result<()> {
        while let Some(ordered) = self.session.next_ordered() {
            apply(ordered.message)?;
        }
        Ok(())
    }
}

/// Reads one frame's message bytes.
async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Vec<u8>> {
    let mut header = [0u8; FRAME_HEADER_BYTES];
    reader
        .read_exact(&mut header)
        .await
        .context(ChannelIoSnafu {
            what: "read a frame",
        })?;
    let length = frame_length(header).context(ChannelFrameSnafu)?;
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await.context(ChannelIoSnafu {
        what: "read a frame",
    })?;
    Ok(body)
}

/// The error a connection's end is.
fn end_error(end: SessionEnd) -> IngressError {
    match end {
        SessionEnd::Unknown => UnknownChangeSnafu.build(),
        SessionEnd::OtherMajor { peer } => ChannelRefusedSnafu {
            reason: format!("the peer speaks major {peer}"),
        }
        .build(),
        SessionEnd::Refused(reason) => ChannelRefusedSnafu { reason }.build(),
    }
}

/// Ends a connection before it manages anything: answers its refusal, where it has one.
async fn end_connection<W: AsyncWrite + Unpin>(writer: &mut W, end: SessionEnd) -> Result<()> {
    if let Some(refusal) = end.refusal() {
        METRICS.channel_refusals_total.inc();
        let _ = write_message(writer, &refusal).await;
    }
    Err(end_error(end))
}

/// Writes one message as a frame.
pub(crate) async fn write_message<W, M>(writer: &mut W, message: &M) -> Result<()>
where
    W: AsyncWrite + Unpin,
    M: Message,
{
    let frame = encode_frame(message).context(ChannelFrameSnafu)?;
    writer.write_all(&frame).await.context(ChannelIoSnafu {
        what: "write a frame",
    })?;
    writer.flush().await.context(ChannelIoSnafu {
        what: "write a frame",
    })
}

/// The process's start time in clock ticks since boot, which with the pid names the process.
fn process_start_time() -> u64 {
    #[cfg(target_os = "linux")]
    {
        // Field 22 of /proc/self/stat; the command name (field 2) may hold spaces, so fields
        // are counted after its closing parenthesis.
        if let Ok(stat) = std::fs::read_to_string("/proc/self/stat")
            && let Some((_, rest)) = stat.rsplit_once(')')
            && let Some(ticks) = rest.split_whitespace().nth(19)
        {
            return ticks.parse().unwrap_or(0);
        }
        0
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

/// A broken connection's error, for tests.
#[allow(dead_code)]
pub(crate) fn is_unknown_change(error: &IngressError) -> bool {
    matches!(error, IngressError::UnknownChange { .. })
}

#[cfg(test)]
#[path = "channel.test.rs"]
pub(crate) mod tests;
