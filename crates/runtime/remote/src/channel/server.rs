//! The remote channel's server: `<run_dir>/remote.sock`, every exchange one connection.
//!
//! - The peer's uid is checked before anything it sent is read; a peer that fails the check
//!   loses only its connection.
//! - One request frame, then one answer frame. Background work answers `Accepted` at once and
//!   its outcome later on the same connection. `Watch` answers a beat every 500 ms until the
//!   connection closes.
//! - An open keeps its connection as the backing's handoff: the control process sends the
//!   expected VMM on it, and the backing writes one byte each time it publishes a record the
//!   control process waits on; the connection closing is the first sign the backing ended. The
//!   control process closing its end ends nothing.
//! - An accept error sleeps 50 ms and goes on.

use std::sync::Arc;
use std::time::Duration;

use agentrun_node_channel::ContractVersion;
use agentrun_node_channel::remote::v1::{self as wire, answer, backing_message, request};
use prost::Message;
use tokio::net::{UnixListener, UnixStream};
use tokio_util::sync::CancellationToken;

use super::protocol::{Decoded, decode_request, request_kind};
use super::{Connection, PeerCheck};
use crate::backing::{ExpectedVmm, Opened, OpenedKind};
use crate::durable::FetchPurpose;
use crate::error::Result;
use crate::metrics::METRICS;
use crate::service::{RemoteService, Reply};

/// How often `Watch` beats.
pub const BEAT_INTERVAL: Duration = Duration::from_millis(500);

/// How long the server waits for a connection's request frame.
pub const REQUEST_WAIT: Duration = Duration::from_secs(5);

/// How the server behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelSettings {
    /// Who may connect.
    pub check: PeerCheck,
    /// How often `Watch` beats.
    pub beat: Duration,
    /// How long a connection may take to send its request.
    pub request_wait: Duration,
}

impl ChannelSettings {
    /// The settings of a channel that accepts only `check`.
    pub fn new(check: PeerCheck) -> Self {
        ChannelSettings {
            check,
            beat: BEAT_INTERVAL,
            request_wait: REQUEST_WAIT,
        }
    }
}

/// The remote channel's server.
#[derive(Debug)]
pub struct ChannelServer {
    service: Arc<RemoteService>,
    settings: ChannelSettings,
}

enum Handoff {
    Read(Result<usize>),
    Woken(Option<u64>),
    Ended,
}

impl ChannelServer {
    /// A server of `service`.
    pub fn new(service: Arc<RemoteService>, settings: ChannelSettings) -> Arc<Self> {
        Arc::new(ChannelServer { service, settings })
    }

    /// The service.
    pub fn service(&self) -> &Arc<RemoteService> {
        &self.service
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
                    // Taken at the accept, before the task is spawned: an open's log counts
                    // the time from here to its start.
                    let accepted = std::time::Instant::now();
                    let server = Arc::clone(&self);
                    tokio::spawn(async move {
                        if let Err(error) = server.connection_accepted(stream, accepted).await {
                            tracing::debug!(%error, "a remote channel connection ended");
                        }
                    });
                }
                Err(error) => {
                    tracing::warn!(%error, "the remote channel's accept failed");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    }

    /// Serves one connection to its end.
    pub async fn connection(self: &Arc<Self>, stream: UnixStream) -> Result<()> {
        self.connection_accepted(stream, std::time::Instant::now())
            .await
    }

    /// Serves one connection accepted at `accepted` to its end: an open's log counts the time
    /// from then to its start.
    pub async fn connection_accepted(
        self: &Arc<Self>,
        stream: UnixStream,
        accepted: std::time::Instant,
    ) -> Result<()> {
        if let Err(error) = self.settings.check.check(&stream) {
            METRICS.channel_refusals_total.inc();
            return Err(error);
        }
        let mut conn = Connection::new(stream);
        let frame = match tokio::time::timeout(self.settings.request_wait, conn.read_frame()).await
        {
            Ok(Ok(Some(frame))) => frame,
            Ok(Ok(None)) | Err(_) => return Ok(()),
            Ok(Err(error)) => return Err(error),
        };
        let request = match decode_request(&frame) {
            Decoded::Request(request) => request,
            Decoded::Refuse(reason) => return conn.refuse(reason, false).await,
            Decoded::Unsupported(reason) => {
                METRICS.channel_unsupported_total.inc();
                return conn
                    .answer(answer::Answer::Unsupported(wire::Unsupported { reason }))
                    .await;
            }
        };
        let kind = request_kind(&request);
        tracing::trace!(kind, "a remote channel request");
        if let Some(reason) = self.service.refuses_now(&request) {
            return conn.refuse(reason, true).await;
        }
        match request {
            request::Request::Watch(_) => self.watch(&mut conn).await,
            request::Request::OpenMemory(open) => {
                let opened = self
                    .service
                    .backings()
                    .open_memory_accepted(&open.spec, accepted)
                    .await;
                self.handoff(conn, opened).await
            }
            request::Request::OpenRootfs(open) => {
                let opened = self
                    .service
                    .backings()
                    .open_rootfs_accepted(&open.spec, accepted)
                    .await;
                self.handoff(conn, opened).await
            }
            other => match self.service.handle(other).await {
                Reply::Answer(answer) => conn.answer(answer).await,
                // The work is the node's, and goes on whoever still listens.
                Reply::Background(outcome) => {
                    conn.answer(answer::Answer::Accepted(wire::Accepted {}))
                        .await?;
                    let answer = outcome.await;
                    conn.answer(answer).await
                }
                Reply::Joined(mut outcome) => {
                    conn.answer(answer::Answer::Accepted(wire::Accepted {}))
                        .await?;
                    loop {
                        let filled = tokio::select! {
                            answer = &mut outcome => return conn.answer(answer).await,
                            filled = conn.fill() => filled,
                        };
                        if matches!(filled, Ok(0) | Err(_)) {
                            tracing::debug!(kind, "the caller of a job left; it waits no longer");
                            return Ok(());
                        }
                        while conn.next_frame()?.is_some() {}
                    }
                }
                // A fetch serves its caller alone, who takes the files: it ends with the
                // connection. The caller may say on it that a start waits by now.
                Reply::Fetch {
                    mut outcome,
                    purpose,
                } => {
                    conn.answer(answer::Answer::Accepted(wire::Accepted {}))
                        .await?;
                    loop {
                        let filled = tokio::select! {
                            answer = &mut outcome => return conn.answer(answer).await,
                            filled = conn.fill() => filled,
                        };
                        if matches!(filled, Ok(0) | Err(_)) {
                            tracing::debug!(kind, "the caller of a fetch left; it ends");
                            return Ok(());
                        }
                        while let Some(frame) = conn.next_frame()? {
                            if let Decoded::Request(request::Request::FetchWaited(_)) =
                                decode_request(&frame)
                            {
                                purpose.send_replace(FetchPurpose::StartWaits);
                            }
                        }
                    }
                }
            },
        }
    }

    async fn watch(&self, conn: &mut Connection) -> Result<()> {
        let mut beat = tokio::time::interval(self.settings.beat);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = beat.tick() => {
                    conn.answer(answer::Answer::Beat(self.service.status())).await?;
                }
                filled = conn.fill() => match filled {
                    Ok(0) | Err(_) => return Ok(()),
                    Ok(_) => while conn.next_frame()?.is_some() {},
                },
            }
        }
    }

    async fn handoff(&self, mut conn: Connection, opened: Result<Opened>) -> Result<()> {
        let mut opened = match opened {
            Ok(opened) => opened,
            Err(error) => {
                let (reason, retryable) = error.refusal();
                return conn.refuse(reason, retryable).await;
            }
        };
        let written = match &opened.kind {
            OpenedKind::Memory { owner } => {
                conn.answer(answer::Answer::Opened(wire::Record {
                    json: owner.clone(),
                }))
                .await
            }
            OpenedKind::Rootfs => {
                let answer = answer::Answer::OpenedRootfs(wire::OpenedRootfs {
                    backing: opened.id,
                    pid: self.service.status().pid,
                    start_time: self.service.status().start_time,
                });
                match opened.descriptor.take() {
                    Some(descriptor) => conn.answer_with(answer, &descriptor).await,
                    None => Err(crate::error::RemoteError::refused(
                        "a root backing has no descriptor to hand over",
                        true,
                    )),
                }
            }
        };
        if let Err(error) = written {
            self.service
                .backings()
                .abandon(&opened.key, opened.id)
                .await;
            return Err(error);
        }
        let mut control_open = true;
        loop {
            if opened.ended.borrow().is_some() {
                return Ok(());
            }
            let event = tokio::select! {
                filled = conn.fill(), if control_open => Handoff::Read(filled),
                woken = opened.wakes.next() => Handoff::Woken(woken),
                changed = opened.ended.changed() => match changed {
                    Ok(()) => Handoff::Ended,
                    Err(_) => Handoff::Ended,
                },
            };
            match event {
                Handoff::Read(Ok(0)) | Handoff::Read(Err(_)) => control_open = false,
                Handoff::Read(Ok(_)) => {
                    while let Some(frame) = conn.next_frame()? {
                        self.backing_message(&opened, &frame);
                    }
                }
                Handoff::Woken(Some(count)) => {
                    if control_open && conn.wake(count).await.is_err() {
                        control_open = false;
                    }
                }
                Handoff::Woken(None) | Handoff::Ended => return Ok(()),
            }
        }
    }

    fn backing_message(&self, opened: &Opened, frame: &[u8]) {
        let Ok(message) = wire::BackingMessage::decode(frame) else {
            tracing::warn!(key = %opened.key, "an undecodable message on a backing's connection");
            return;
        };
        if ContractVersion::REMOTE
            .admit(message.version.map(ContractVersion::from))
            .is_err()
        {
            return;
        }
        match message.message {
            Some(backing_message::Message::ExpectedVmm(vmm)) => {
                let vmm = ExpectedVmm {
                    pid: vmm.pid,
                    start_time: vmm.start_time,
                    uid: vmm.uid,
                };
                if let Err(error) = self.service.backings().expect_vmm(&opened.served, vmm) {
                    tracing::warn!(key = %opened.key, %error, "the expected VMM was not taken");
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
#[path = "server.test.rs"]
mod tests;
