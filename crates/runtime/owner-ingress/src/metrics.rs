//! The network process's own families. The process registers them in its registry with
//! [`register`].

use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet, Registry};
use agentrun_telemetry::{EVENTS_TOTAL, EdgeEvent, EventSeries, LOG_EVENTS_DROPPED, RequestSeries};
use agentrun_tls::SharedEnd;

use crate::sdk_calls::{SDK_EDGES, SdkOutcome, SdkTime};

/// Why a session was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "reason")]
pub enum RefusalLabel {
    /// The route's lifecycle state takes no session.
    State,
    /// The control process holds the guest's data plane.
    Held,
    /// A connection bound.
    Limit,
    /// The ticket, the forwarded metadata or the request.
    Request,
    /// The node does not hold the sandbox, or has heard no full state.
    Route,
    /// The guest, its agent or a wake.
    Guest,
}

/// How a wait for a route on its way to running ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum WaitOutcome {
    /// The route moved on within the bound.
    Moved,
    /// The bound passed first.
    TimedOut,
}

/// How a wake of a paused sandbox ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum WakeLabel {
    /// The control process resumed it.
    Resumed,
    /// The control process refused the resume.
    Refused,
    /// No answer within the bound, or no control connection.
    Unanswered,
}

/// Which key of the node's file a request's forwarded metadata was sealed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "key")]
pub enum ForwardedKey {
    /// The first line, or the only one.
    First,
    /// The second line. While it grows a proxy still seals with the old key, so the old one stays.
    Second,
}

/// How a request for a desktop's screen ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum ScreenOutcome {
    /// A picture went out.
    Sent,
    /// The client has the picture: it was read and not encoded.
    Unchanged,
    /// The node read as many screens as it may.
    Busy,
    /// No framebuffer, or one that cannot be read.
    Failed,
}

/// How a pointer request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum PointerOutcome {
    /// Every action was done.
    Done,
    /// Nothing was done: another request of the sandbox ran, or the guest took none now.
    Busy,
    /// No device, or one that stopped in the middle.
    Failed,
}

/// How a request to a guest's desktop helper ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum HelperOutcome {
    /// The helper answered.
    Done,
    /// The guest refused it, or has no helper.
    Refused,
    /// Nothing was done, and it may be asked again.
    Busy,
    /// Nobody knows whether it was done.
    Unknown,
}

/// The edges of a screen's encode, in seconds.
pub const SCREEN_EDGES: [f64; 8] = [0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0];

/// What a guest was dialled for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "kind")]
pub enum DialKind {
    /// Its agent.
    Agent,
    /// One of its TCP ports, through the agent's forwarder.
    Forward,
}

/// How a dial of a guest ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum DialOutcome {
    /// The guest took the connection.
    Ok,
    /// No VMM listens on the guest's socket.
    NoSocket,
    /// The VMM gave no connection to the guest's port.
    Refused,
    /// The connection broke before the VMM answered.
    Closed,
    /// No answer within the bound.
    Timeout,
}

/// One dial.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub struct GuestDialed {
    /// What for.
    pub kind: DialKind,
    /// How it ended.
    pub outcome: DialOutcome,
}

/// What a guest's forwarder said of a port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum ForwardOutcome {
    /// The port took the connection.
    Ok,
    /// Nothing listens on the port.
    Refused,
    /// The port did not take the connection in time.
    Timeout,
    /// No way to the port.
    Unreachable,
    /// Another failure of the dial inside the guest.
    Unavailable,
    /// The guest forwards as many connections as it may.
    Exhausted,
    /// The forwarder did not understand the request.
    Invalid,
    /// It said nothing within the bound, or broke the connection.
    NoAnswer,
}

/// What a relayed stream is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "kind")]
pub enum RelayKind {
    /// The guest's agent.
    Agent,
    /// A TCP port of the guest.
    Port,
    /// An upgraded request to an HTTP server in the guest.
    Web,
}

/// Why a relayed stream ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "end")]
pub enum RelayEnded {
    /// Both sides closed it.
    Closed,
    /// The client said nothing for the bound, though it could.
    ClientSilent,
    /// The guest said nothing for the bound, though it could.
    GuestSilent,
    /// The client took nothing of what waited for it.
    ClientNotReading,
    /// The guest took nothing of what waited for it.
    GuestNotReading,
    /// No byte either way for the bound.
    Idle,
    /// The sandbox's run ended, or its VM did with a pause.
    RunEnded,
    /// The process stopped serving it.
    Stopped,
    /// Too many streams of the sandbox stood still.
    Stalled,
    /// A read or a write failed.
    Failed,
}

/// One relayed stream's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub struct Relayed {
    /// What it was of.
    pub kind: RelayKind,
    /// Why it ended.
    pub end: RelayEnded,
}

/// The edges of a dial of a guest, in seconds.
pub const DIAL_EDGES: [f64; 12] = [
    0.000_05, 0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.025, 0.1, 0.5, 1.0, 5.0,
];

/// The direction of relayed bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Direction {
    /// From the client to the guest.
    Up,
    /// From the guest to the client.
    Down,
}

/// The network process's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_net_")]
pub struct IngressMetrics {
    /// Sessions refused, by reason.
    pub session_refusals_total: Counter<RefusalLabel, { RefusalLabel::CARDINALITY }>,
    /// Requests of the public ingress whose forwarded metadata verified, by the key that sealed it.
    pub forwarded_total: Counter<ForwardedKey, { ForwardedKey::CARDINALITY }>,
    /// Requests that met a route on its way to running, by how the wait ended.
    pub session_route_waits_total: Counter<WaitOutcome, { WaitOutcome::CARDINALITY }>,
    /// Data-plane connections open.
    pub connections_open: Gauge,
    /// Times that the listener took no connection because all its places were taken.
    pub connection_waits_total: Counter,
    /// Sessions open.
    pub sessions_open: Gauge,
    /// Routes the process holds: the sandboxes the control process stated and has not removed.
    pub routes: Gauge,
    /// Routes the control process stated that this process could not read: their sandboxes take no
    /// session.
    pub routes_unreadable_total: Counter,
    /// 1 while the control process manages the process over the network channel; 0 otherwise.
    pub control_connected: Gauge,
    /// Wakes of paused sandboxes asked of the control process, by outcome.
    pub wakes_total: Counter<WakeLabel, { WakeLabel::CARDINALITY }>,
    /// Bytes relayed between clients and guests, by direction.
    pub relay_bytes_total: Counter<Direction, { Direction::CARDINALITY }>,
    /// Relayed streams that ended, by what they were of and why.
    pub relay_ends_total: Counter<Relayed, { Relayed::CARDINALITY }>,
    /// Dials of guests, by what for and how they ended.
    pub guest_dials_total: Counter<GuestDialed, { GuestDialed::CARDINALITY }>,
    /// The time of a dial until the guest's agent, or the port behind its forwarder, had it.
    #[metric(buckets = DIAL_EDGES)]
    pub guest_dial_seconds: Histogram<12, DialKind, { DialKind::CARDINALITY }>,
    /// What the guests' forwarders said of their ports.
    pub guest_forwards_total: Counter<ForwardOutcome, { ForwardOutcome::CARDINALITY }>,
    /// Data-plane connections that ended with an error, by the reason: each cut every stream of
    /// every sandbox on it.
    pub connection_errors_total: Counter<SharedEnd, { SharedEnd::CARDINALITY }>,
    /// Streams of shared connections ended because their guests took nothing for long, and those
    /// of too many others with them.
    pub stalled_streams_total: Counter,
    /// Exchanges with a guest that ended because no byte moved for their bound: the guest had no
    /// more to say, or the client did not read.
    pub silent_exchanges_total: Counter,
    /// Calls to the SDK daemon's port, by how they ended here.
    pub sdk_calls_total: Counter<SdkOutcome, { SdkOutcome::CARDINALITY }>,
    /// The time of the answered ones to the head of their answer: the way to the daemon, and the daemon's.
    #[metric(buckets = SDK_EDGES)]
    pub sdk_call_seconds: Histogram<14, SdkTime, { SdkTime::CARDINALITY }>,
    /// Calls on the way to an SDK daemon or under way in it.
    pub sdk_calls_open: Gauge,
    /// Calls to an SDK daemon that ended because their sandbox's run or the daemon did, or because their
    /// client took nothing.
    pub sdk_cuts_total: Counter,
    /// Drained closes of SDK routes acknowledged.
    pub sdk_closes_total: Counter,
    /// Requests for the screens of desktop guests, by how they ended.
    pub desktop_screens_total: Counter<ScreenOutcome, { ScreenOutcome::CARDINALITY }>,
    /// The time that a changed screen takes to become a picture.
    #[metric(buckets = SCREEN_EDGES)]
    pub desktop_screen_encode_seconds: Histogram<8>,
    /// Pointer requests of desktop guests, by how they ended.
    pub desktop_pointers_total: Counter<PointerOutcome, { PointerOutcome::CARDINALITY }>,
    /// Requests for the elements and keys of desktop guests, by how they ended.
    pub desktop_accessibility_total: Counter<HelperOutcome, { HelperOutcome::CARDINALITY }>,
    /// Network channel connections the process refused or ended for a broken rule.
    pub channel_refusals_total: Counter,
}

impl std::fmt::Debug for IngressMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IngressMetrics")
            .field("sessions_open", &self.sessions_open.value())
            .finish_non_exhaustive()
    }
}

/// The network process's metrics.
pub static METRICS: IngressMetrics = IngressMetrics::new();

/// The data-plane listener's closed set of edge events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "event")]
pub enum NetEvent {
    /// A request carried an ID that is not a UUID.
    InvalidRequestId,
}

impl EdgeEvent for NetEvent {
    const INVALID_REQUEST_ID: Self = NetEvent::InvalidRequestId;
}

/// `agentrun_events_total{event}` of the network process.
pub static EVENTS: EventSeries<NetEvent, { NetEvent::CARDINALITY }> =
    EventSeries::new(EVENTS_TOTAL);

/// The request series of the data-plane listener: every request it answers, by the status of
/// the answer (a guest's relayed one included), timed to the answer's head.
pub static REQUESTS: RequestSeries = RequestSeries::new();

/// Registers every family of the process in `registry`: owner ingress's own, the event and
/// request series of its listener, the count of dropped log events every process exports, and the
/// certificate's.
pub fn register(registry: &Registry) {
    registry.register_collection(&METRICS);
    registry.register(&EVENTS);
    registry.register_collection(&REQUESTS);
    registry.register(&LOG_EVENTS_DROPPED);
    agentrun_tls::register_metrics(registry);
}
