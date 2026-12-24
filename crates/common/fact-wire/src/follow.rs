//! One fact stream from the consumer's side: the call, and the rules that every consumer keeps.
//!
//! - The first frame is the inventory of the node, the incarnation and the tag that the registry
//!   names; else the stream ends and nothing it said is used. A node leaves its own tag out of its
//!   roster, so one with a wrong tag would name sandboxes that nobody made.
//! - No roster comes before the first state report.
//! - A gap in the state is asked for once, on the same stream. Every report before a full one is
//!   ignored, and a stream that brings none within three beats ends: its beats arrive, and nothing
//!   it says is of use.
//! - A gap or another digest in the roster ends the stream: a whole roster comes on a new one only.
//!
//! The caller dials: it gives the channel, the token and the pause before it calls again.

use std::time::Duration;

use agentrun_identity::{NodeTag, Uuid};
use agentrun_scheduling::NodeKey;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_stream::wrappers::ReceiverStream;

use crate::FACT_PLANE;
use crate::consumer::{FactConsumer, FactEvent};
use crate::node::v1 as facts;
use crate::node::v1::node_facts_client::NodeFactsClient;
use crate::roster::RosterOutcome;

/// Frames waiting to go to one node.
const OUTBOUND_QUEUE: usize = 16;

/// The beats a stream may take to bring what it owes.
const BEATS: u32 = 3;

/// The pause before a node is dialled again: it doubles from the first to the longest while the
/// node takes no stream, 25% to either side, so that consumers that lost a node together do not
/// come back together.
#[derive(Clone, Copy, Debug)]
pub struct Redial {
    first: Duration,
    longest: Duration,
    failures: u32,
}

impl Redial {
    /// Pauses from `first` to `longest`.
    pub const fn new(first: Duration, longest: Duration) -> Self {
        Redial {
            first,
            longest,
            failures: 0,
        }
    }

    /// The pause after a stream that ended; `opened` when the node had taken it.
    pub fn pause(&mut self, opened: bool) -> Duration {
        self.failures = if opened { 0 } else { self.failures + 1 };
        let doubled = self.first * 2u32.saturating_pow(self.failures.saturating_sub(1).min(16));
        spread(doubled.min(self.longest), 0.25)
    }
}

/// `around`, moved by up to `part` of it to either side at random.
pub fn spread(around: Duration, part: f64) -> Duration {
    // The last byte of a UUIDv7 is random.
    let random = f64::from(Uuid::now_v7().as_bytes()[15]) / 255.0;
    around.mul_f64(1.0 - part + 2.0 * part * random)
}

/// What a consumer asks of a node.
#[derive(Clone, Copy, Debug)]
pub struct Ask<'a> {
    /// The incarnation dialled.
    pub node: &'a NodeKey,
    /// The tag the registry holds for it.
    pub tag: NodeTag,
    /// The consumer's name, which the node logs.
    pub consumer_id: &'a str,
    /// The sections of the state it wants.
    pub sections: &'a [facts::StateSection],
    /// The node's beat interval, until its inventory states one.
    pub beat: Duration,
    /// Whether three beats without a frame end the stream. A consumer to whom the silence of a
    /// held stream is evidence keeps it.
    pub ends_silent: bool,
}

/// Why a stream ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEnd {
    /// The node did not take the call, or the connection broke.
    Transport(String),
    /// The node ended the stream.
    Ended,
    /// A frame breaks the contract.
    Refused(String),
    /// The roster has a gap.
    RosterGap(&'static str),
    /// The roster's digest differs from the one the node declares.
    DigestMismatch,
    /// No full report came in time after a gap in the state.
    Behind,
    /// No frame came in time.
    Silent,
}

impl std::fmt::Display for StreamEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StreamEnd::Transport(why) => write!(f, "the call failed: {why}"),
            StreamEnd::Ended => f.write_str("the node ended the stream"),
            StreamEnd::Refused(why) => write!(f, "a frame is refused: {why}"),
            StreamEnd::RosterGap(why) => write!(f, "a roster gap: {why}"),
            StreamEnd::DigestMismatch => f.write_str("a roster digest mismatch"),
            StreamEnd::Behind => f.write_str("no full report after a gap"),
            StreamEnd::Silent => f.write_str("no frame for three beats"),
        }
    }
}

/// The way back to the node on an open stream.
#[derive(Clone, Debug)]
pub struct Outbound {
    frames: mpsc::Sender<facts::FactRequest>,
}

impl Outbound {
    fn send(&self, body: facts::fact_request::Body) -> bool {
        let frame = facts::FactRequest { body: Some(body) };
        self.frames.try_send(frame).is_ok()
    }

    /// Acknowledges every frame up to `sequence`: the node answers at once. Whether it is sent.
    pub fn ack(&self, sequence: u64) -> bool {
        self.send(facts::fact_request::Body::Ack(facts::FactAck {
            acked_sequence: sequence,
        }))
    }

    fn resync(&self) -> bool {
        self.send(facts::fact_request::Body::Resync(facts::StateResync {}))
    }
}

/// What takes the frames of a stream.
pub trait FactSink {
    /// The node took the call.
    fn opened(&mut self, outbound: Outbound) {
        let _ = outbound;
    }

    /// A frame passed the rules, and `consumer` holds what it made of the node.
    fn frame(&mut self, consumer: &FactConsumer, event: FactEvent, sequence: u64);
}

/// Subscribes to a node over `channel` with its own `token`, and hands every frame to `sink`
/// until the stream ends. Dropping the future ends the stream.
pub async fn follow<T>(channel: T, token: &str, ask: Ask<'_>, sink: &mut impl FactSink) -> StreamEnd
where
    T: tonic::client::GrpcService<tonic::body::Body>,
    T::Error: Into<tonic::codegen::StdError>,
    T::ResponseBody: tonic::codegen::Body<Data = tonic::codegen::Bytes> + Send + 'static,
    <T::ResponseBody as tonic::codegen::Body>::Error: Into<tonic::codegen::StdError> + Send,
{
    let (frames, queue) = mpsc::channel(OUTBOUND_QUEUE);
    let outbound = Outbound { frames };
    // The node sends nothing before it knows what to serve: this goes into the queue first.
    let subscribe = facts::fact_request::Body::Subscribe(facts::FactSubscribe {
        version: Some(FACT_PLANE),
        consumer_id: ask.consumer_id.to_owned(),
        roster_cursor: 0,
        sections: ask.sections.iter().map(|s| *s as i32).collect(),
    });
    let mut request = tonic::Request::new(ReceiverStream::new(queue));
    let Ok(bearer) = format!("Bearer {token}").parse() else {
        return StreamEnd::Transport("the token is no metadata value".to_owned());
    };
    request.metadata_mut().insert("authorization", bearer);
    if !outbound.send(subscribe) {
        return StreamEnd::Ended;
    }
    let mut frames = match NodeFactsClient::new(channel).subscribe(request).await {
        Ok(answer) => answer.into_inner(),
        Err(status) => return StreamEnd::Transport(status.to_string()),
    };
    sink.opened(outbound.clone());

    let mut consumer = FactConsumer::new(ask.node.clone(), true);
    let mut patience = ask.beat * BEATS;
    let mut heard = Instant::now();
    let mut behind: Option<Instant> = None;
    let mut reported = false;
    loop {
        let silent = ask
            .ends_silent
            .then(|| (heard + patience, StreamEnd::Silent));
        let late = behind.map(|since| (since + patience, StreamEnd::Behind));
        let next = match [silent, late]
            .into_iter()
            .flatten()
            .min_by_key(|(at, _)| *at)
        {
            Some((at, end)) => match tokio::time::timeout_at(at, frames.message()).await {
                Ok(next) => next,
                Err(_) => return end,
            },
            None => frames.message().await,
        };
        let fact = match next {
            Ok(Some(fact)) => fact,
            Ok(None) => return StreamEnd::Ended,
            Err(status) => return StreamEnd::Transport(status.to_string()),
        };
        heard = Instant::now();
        let event = match consumer.accept(&fact) {
            Ok(event) => event,
            Err(error) => return StreamEnd::Refused(error.to_string()),
        };
        match &event {
            FactEvent::Inventory { inventory, .. } => {
                if inventory.tag != ask.tag {
                    return StreamEnd::Refused(format!(
                        "the node says its tag is {}, and the registry says {}",
                        inventory.tag, ask.tag
                    ));
                }
                if inventory.beat_ms > 0 {
                    patience = Duration::from_millis(inventory.beat_ms) * BEATS;
                }
            }
            FactEvent::State(_) => {
                reported = true;
                behind = None;
            }
            FactEvent::Gap(_) => {
                if behind.is_none() {
                    behind = Some(heard);
                    if !outbound.resync() {
                        return StreamEnd::Ended;
                    }
                }
            }
            FactEvent::Roster(_) if !reported => {
                return StreamEnd::Refused("a roster before the first state report".to_owned());
            }
            FactEvent::Roster(RosterOutcome::Gap(why)) => return StreamEnd::RosterGap(why),
            FactEvent::Roster(RosterOutcome::DigestMismatch) => return StreamEnd::DigestMismatch,
            FactEvent::Roster(_) => {}
        }
        sink.frame(&consumer, event, fact.sequence);
    }
}

#[cfg(test)]
#[path = "follow.test.rs"]
mod tests;
