//! The headers both hops must read alike. Every name with the prefix `x-agentrun-` belongs to the
//! platform: the public ingress takes it from what a client sends, owner ingress from what a
//! guest answers.

/// The owner's mark on an answer that says it does not hold the sandbox.
pub const NOT_HERE_HEADER: &str = "x-agentrun-owner-not-here";

/// The owner's mark on an answer that is its own and not the guest's: its data-plane code, or
/// [`PORT_CLOSED`]. The public ingress says such an answer in the words of its caller's origin.
pub const REFUSED_HEADER: &str = "x-agentrun-refused";

/// The value of [`REFUSED_HEADER`] where the guest runs and nothing listens on the port.
pub const PORT_CLOSED: &str = "port_closed";

/// How many seconds without a byte either way the caller of a port stream lets it live. It is for
/// a caller that knows by other means whether its peer is there, such as the desktop gateway, whose
/// browser answers pings; the node's own bound holds without it, and its most in any case.
pub const STREAM_IDLE_HEADER: &str = "x-agentrun-stream-idle-secs";

/// The seconds that [`STREAM_IDLE_HEADER`] may name.
pub const STREAM_IDLE_SECS: std::ops::RangeInclusive<u64> = 60..=86_400;

/// The status of a guest that answered an upgrade over HTTP/2 without switching. There a `2xx`
/// opens the tunnel, so the owner sends such an answer with another status and names its own here.
pub const NOT_SWITCHED_HEADER: &str = "x-agentrun-not-switched";

/// The headers that tell a server where a request came from. Whatever a client writes into them
/// is its own claim, and many frameworks believe one or another: each hop removes them all, and
/// the owner writes those it knows the truth of.
pub const ORIGIN_CLAIMS: [&str; 11] = [
    "forwarded",
    "x-forwarded-for",
    "x-forwarded-proto",
    "x-forwarded-host",
    "x-forwarded-port",
    "x-forwarded-server",
    "x-real-ip",
    "x-client-ip",
    "true-client-ip",
    "cf-connecting-ip",
    "fastly-client-ip",
];
