//! The worker's management connection: frames with descriptors, paired by order, under the
//! network channel's discipline at its serving end (`agentrun_node_channel::net::session`).
//!
//! A message that carries a descriptor says so by its kind, and its sender attaches exactly one
//! descriptor to the first byte of exactly the frames of those kinds; a receive can also take
//! bytes of earlier frames, so the reader pairs by order: the n-th descriptor received belongs
//! to the n-th frame of a descriptor-carrying kind. A reader takes at most 4 descriptors in one
//! receive and holds at most 16 unclaimed; more means the peer broke the rule, and the
//! connection ends.

use std::collections::VecDeque;
use std::io::{self, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::time::Duration;

use agentrun_node_channel::net::session::{Delivery, MAX_ORDERED, ServerSession};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{ContractVersion, FRAME_HEADER_BYTES, encode_frame, frame_length};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
use snafu::{ResultExt, ensure};
use tokio::io::{AsyncWriteExt, Interest};
use tokio::net::UnixStream;
use tokio::task::JoinSet;

use crate::error::{ChannelFrameSnafu, ChannelIoSnafu, ChannelRuleSnafu, Result};
use crate::worker::{Binder, Opened, Reply, Worker};

/// The most descriptors one receive takes.
pub const DESCRIPTORS_PER_RECEIVE: usize = 4;

/// The most descriptors held unclaimed.
pub const MAX_UNCLAIMED: usize = 16;

/// The bytes one receive takes.
const RECEIVE_BYTES: usize = 64 * 1024;

/// Reads frames and the descriptors that come with them.
#[derive(Debug, Default)]
pub struct FrameReader {
    buffer: Vec<u8>,
    descriptors: VecDeque<OwnedFd>,
}

#[cfg(not(target_vendor = "apple"))]
const RECEIVE_FLAGS: RecvFlags = RecvFlags::CMSG_CLOEXEC;
#[cfg(target_vendor = "apple")]
const RECEIVE_FLAGS: RecvFlags = RecvFlags::empty();

impl FrameReader {
    /// The descriptors received and not yet claimed.
    pub fn unclaimed(&self) -> usize {
        self.descriptors.len()
    }

    /// The next frame's delivery under `session`: a descriptor-carrying frame takes the next
    /// descriptor received.
    pub async fn read(
        &mut self,
        stream: &UnixStream,
        session: &mut ServerSession<OwnedFd>,
    ) -> Result<Delivery> {
        loop {
            if let Some(frame) = self.next_frame()? {
                let descriptors = &mut self.descriptors;
                return session
                    .receive(&frame, || descriptors.pop_front())
                    .context(ChannelFrameSnafu);
            }
            stream.readable().await.context(ChannelIoSnafu {
                what: "wait for a frame",
            })?;
            let received = stream.try_io(Interest::READABLE, || self.receive(stream));
            match received {
                Ok(0) => {
                    return Err(io::Error::from(io::ErrorKind::UnexpectedEof)).context(
                        ChannelIoSnafu {
                            what: "read a frame",
                        },
                    );
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => {
                    return Err(error).context(ChannelIoSnafu {
                        what: "read a frame",
                    });
                }
            }
            ensure!(
                self.descriptors.len() <= MAX_UNCLAIMED,
                ChannelRuleSnafu {
                    reason: format!("more than {MAX_UNCLAIMED} descriptors unclaimed"),
                }
            );
        }
    }

    fn receive(&mut self, stream: &UnixStream) -> io::Result<usize> {
        let mut bytes = vec![0u8; RECEIVE_BYTES];
        let mut space =
            [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(DESCRIPTORS_PER_RECEIVE))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let received = recvmsg(
            stream,
            &mut [IoSliceMut::new(&mut bytes)],
            &mut control,
            RECEIVE_FLAGS,
        )?;
        for message in control.drain() {
            if let RecvAncillaryMessage::ScmRights(descriptors) = message {
                for descriptor in descriptors {
                    #[cfg(target_vendor = "apple")]
                    rustix::io::fcntl_setfd(&descriptor, rustix::io::FdFlags::CLOEXEC)?;
                    self.descriptors.push_back(descriptor);
                }
            }
        }
        // Descriptors pair with their frames by order: behind one that is lost, each frame would
        // take its neighbour's.
        if received.flags.contains(rustix::net::ReturnFlags::CTRUNC) {
            return Err(io::Error::other(
                "a descriptor was lost: the process has too many open, or one message had too many",
            ));
        }
        self.buffer.extend_from_slice(&bytes[..received.bytes]);
        Ok(received.bytes)
    }

    /// The message bytes of the next whole frame buffered, taken out of the buffer.
    fn next_frame(&mut self) -> Result<Option<Vec<u8>>> {
        let Some(header) = self.buffer.first_chunk::<FRAME_HEADER_BYTES>() else {
            return Ok(None);
        };
        let length = frame_length(*header).context(ChannelFrameSnafu)?;
        if self.buffer.len() < FRAME_HEADER_BYTES + length {
            return Ok(None);
        }
        let frame = self.buffer[FRAME_HEADER_BYTES..FRAME_HEADER_BYTES + length].to_vec();
        self.buffer.drain(..FRAME_HEADER_BYTES + length);
        Ok(Some(frame))
    }
}

/// Writes one message from the worker.
pub async fn write_message(
    stream: &mut UnixStream,
    message: wire::from_net::Message,
) -> Result<()> {
    write_envelope(
        stream,
        &wire::FromNet {
            version: Some(ContractVersion::NET.into()),
            message: Some(message),
        },
    )
    .await
}

async fn write_envelope(stream: &mut UnixStream, envelope: &wire::FromNet) -> Result<()> {
    let frame = encode_frame(envelope).context(ChannelFrameSnafu)?;
    stream.write_all(&frame).await.context(ChannelIoSnafu {
        what: "write a frame",
    })
}

/// How often a worker says that it serves its management connection. It is said by the loop that
/// applies the messages, so a worker that is stuck in one is not heard.
pub const BEAT_EVERY: Duration = Duration::from_secs(1);

/// Serves one management connection: checks its peer, then applies each message and answers. From
/// its first state on it beats, at once and then every [`BEAT_EVERY`].
///
/// Nothing here waits for an admission to open or to end: the loop goes on, and the flows with it.
/// What changes an admission is applied in the order it came, so it waits behind an admission that
/// opens; a question is answered as it is read.
pub async fn serve_management<B: Binder>(
    mut stream: UnixStream,
    worker: &mut Worker<B>,
    control_uid: Option<u32>,
    now_ms: impl Fn() -> i64,
) -> Result<()> {
    if let Some(expected) = control_uid {
        let uid = stream
            .peer_cred()
            .context(ChannelIoSnafu {
                what: "read the peer's credentials",
            })?
            .uid();
        if uid != expected {
            let refused = wire::from_net::Message::Refused(wire::Refused {
                reason: format!("peer uid {uid} is not the control account"),
            });
            let _ = write_message(&mut stream, refused).await;
            return ChannelRuleSnafu {
                reason: format!("peer uid {uid} is not {expected}"),
            }
            .fail();
        }
    }
    let mut opening = None;
    let served = manage(&mut stream, worker, &mut opening, now_ms).await;
    // An admission that opens as the connection ends is served all the same: the next connection
    // finds it.
    if let Some(opening) = opening {
        worker.opened(opening.await);
    }
    served
}

/// The loop of [`serve_management`]; `opening` is the admission that is being bound, if any.
async fn manage<B: Binder>(
    stream: &mut UnixStream,
    worker: &mut Worker<B>,
    opening: &mut Option<BoxFuture<'static, Opened>>,
    now_ms: impl Fn() -> i64,
) -> Result<()> {
    let mut reader = FrameReader::default();
    let mut session = ServerSession::new();
    let mut beats: Option<tokio::time::Interval> = None;
    // A state stands for all that came before it: it waits its turn, and nothing is read meanwhile.
    let mut state = None;
    // The admissions retired whose end this connection waits to hear of.
    let mut ends: JoinSet<wire::AdmissionKey> = JoinSet::new();
    loop {
        while opening.is_none() {
            let replies = if let Some(next) = session.next_ordered() {
                worker.apply(next.message, next.descriptor, now_ms())
            } else if let Some(state) = state.take() {
                worker.apply(wire::to_net::Message::State(state), None, now_ms())
            } else {
                break;
            };
            for reply in replies {
                match reply {
                    Reply::Now(answer) => write_message(stream, answer).await?,
                    Reply::Gone(ending) => {
                        ends.spawn(ending.over());
                    }
                    Reply::Opens(admission) => *opening = Some(admission.over().boxed()),
                }
            }
        }
        // The control process waits rather than the worker, where more came than is applied.
        let reads = state.is_none() && session.queued() < MAX_ORDERED;
        // A read gives its turn away only while it waits for bytes: nothing it took is lost.
        let read = tokio::select! {
            read = reader.read(stream, &mut session), if reads => read?,
            () = due(&mut beats) => {
                let beat = wire::from_net::Message::Beat(wire::Beat {
                    status: Some(worker.status()),
                    activity: Vec::new(),
                });
                write_message(stream, beat).await?;
                continue;
            }
            Some(Ok(key)) = ends.join_next(), if !ends.is_empty() => {
                let retired = wire::from_net::Message::Retired(wire::Retired { key: Some(key) });
                write_message(stream, retired).await?;
                continue;
            }
            opened = opened(opening) => {
                *opening = None;
                write_message(stream, worker.opened(opened)).await?;
                continue;
            }
        };
        let asked = match read {
            Delivery::Inspect => {
                let inspect = wire::to_net::Message::Inspect(wire::Inspect {});
                answer_at_once(stream, worker.apply(inspect, None, now_ms())).await?;
                return Ok(());
            }
            Delivery::State(stated) => {
                beats.get_or_insert_with(|| {
                    let mut beats = tokio::time::interval(BEAT_EVERY);
                    beats.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    beats
                });
                state = Some(stated);
                continue;
            }
            Delivery::Queued => continue,
            Delivery::Immediate(message) => *message,
            Delivery::End(end) => {
                if let Some(refusal) = end.refusal() {
                    let _ = write_envelope(stream, &refusal).await;
                }
                return ChannelRuleSnafu {
                    reason: format!("the connection ended: {end:?}"),
                }
                .fail();
            }
        };
        answer_at_once(stream, worker.apply(asked, None, now_ms())).await?;
    }
}

/// Writes the answers of a question, which nothing goes on for.
async fn answer_at_once(stream: &mut UnixStream, replies: Vec<Reply>) -> Result<()> {
    for reply in replies {
        if let Reply::Now(answer) = reply {
            write_message(stream, answer).await?;
        }
    }
    Ok(())
}

/// The next beat, once the connection has had its first state.
async fn due(beats: &mut Option<tokio::time::Interval>) {
    match beats {
        Some(beats) => drop(beats.tick().await),
        None => std::future::pending().await,
    }
}

/// The outcome of the admission that opens, where one does.
async fn opened(opening: &mut Option<BoxFuture<'static, Opened>>) -> Opened {
    match opening {
        Some(opening) => opening.await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
#[path = "channel.test.rs"]
mod tests;
