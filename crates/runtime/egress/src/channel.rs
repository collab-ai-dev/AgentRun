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

use agentrun_node_channel::net::session::{Delivery, ServerSession};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{ContractVersion, FRAME_HEADER_BYTES, encode_frame, frame_length};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
use snafu::{ResultExt, ensure};
use tokio::io::{AsyncWriteExt, Interest};
use tokio::net::UnixStream;
use tokio::task::JoinSet;

use crate::error::{ChannelFrameSnafu, ChannelIoSnafu, ChannelRuleSnafu, Result};
use crate::worker::{Binder, Reply, Worker};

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
    let mut reader = FrameReader::default();
    let mut session = ServerSession::new();
    let mut beats: Option<tokio::time::Interval> = None;
    // The admissions retired whose end this connection waits to hear of.
    let mut ends: JoinSet<wire::AdmissionKey> = JoinSet::new();
    loop {
        let due = async {
            match beats.as_mut() {
                Some(beats) => {
                    beats.tick().await;
                }
                None => std::future::pending().await,
            }
        };
        // A read gives its turn away only while it waits for bytes: nothing it took is lost.
        let read = tokio::select! {
            read = reader.read(&stream, &mut session) => read?,
            () = due => {
                let beat = wire::from_net::Message::Beat(wire::Beat {
                    status: Some(worker.status()),
                    activity: Vec::new(),
                });
                write_message(&mut stream, beat).await?;
                continue;
            }
            Some(Ok(key)) = ends.join_next(), if !ends.is_empty() => {
                let retired = wire::from_net::Message::Retired(wire::Retired { key: Some(key) });
                write_message(&mut stream, retired).await?;
                continue;
            }
        };
        let applied = match read {
            Delivery::Inspect => {
                let inspect = wire::to_net::Message::Inspect(wire::Inspect {});
                for reply in worker.apply(inspect, None, now_ms()) {
                    if let Reply::Now(answer) = reply {
                        write_message(&mut stream, answer).await?;
                    }
                }
                return Ok(());
            }
            Delivery::State(state) => {
                beats.get_or_insert_with(|| {
                    let mut beats = tokio::time::interval(BEAT_EVERY);
                    beats.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    beats
                });
                worker.apply(wire::to_net::Message::State(state), None, now_ms())
            }
            Delivery::Immediate(message) => worker.apply(*message, None, now_ms()),
            Delivery::Queued => {
                let mut answers = Vec::new();
                while let Some(ordered) = session.next_ordered() {
                    answers.extend(worker.apply(ordered.message, ordered.descriptor, now_ms()));
                }
                answers
            }
            Delivery::End(end) => {
                if let Some(refusal) = end.refusal() {
                    let _ = write_envelope(&mut stream, &refusal).await;
                }
                return ChannelRuleSnafu {
                    reason: format!("the connection ended: {end:?}"),
                }
                .fail();
            }
        };
        for reply in applied {
            match reply {
                Reply::Now(answer) => write_message(&mut stream, answer).await?,
                Reply::Gone(ending) => {
                    ends.spawn(ending.over());
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "channel.test.rs"]
mod tests;
