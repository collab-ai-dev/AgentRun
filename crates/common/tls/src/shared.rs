//! The bounds of an HTTP/2 connection between two processes of the platform that carries the
//! requests of many tenants. Both ends of such a hop take them from here.

use agentrun_metrics::LabelSet;
use h2::Reason;

/// Streams the calling process may cancel before the serving one accepted them; one more ends
/// the connection, and every other tenant's stream on it.
///
/// The HTTP/2 library's own bound is 20: it guards a listener that strangers reach against a peer
/// that opens and resets streams for ever. Here the peer is a process of the platform behind
/// mutual TLS, and twenty clients that give up while the serving process has no processor for a
/// moment are an ordinary event. The stream limit bounds what streams hold; a stream that was
/// reset no longer counts towards it, so this many small records are what it adds.
pub const MAX_PENDING_RESETS: usize = 4_096;

/// Why a connection that several requests shared ended, as an end of it was told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum SharedEnd {
    /// One end closes the connection and has no complaint: it drains.
    NoError,
    /// One end counted too many resets, pings or small frames.
    EnhanceYourCalm,
    /// One end saw a frame that breaks the protocol, a flow control rule or a header table.
    Protocol,
    /// Another reason was given.
    Other,
    /// None was given: the connection broke.
    Broken,
}

impl SharedEnd {
    /// Why the HTTP/2 connection under a failed request, body, tunnel or server ended, if its end
    /// is what `error` tells; the end of one stream alone is none.
    ///
    /// A request that the peer had read sees a broken connection; the reason is in the error of the
    /// connection itself, at both ends, and in that of a request the peer had not read.
    pub fn of(error: &(dyn std::error::Error + 'static)) -> Option<Self> {
        let chain = || std::iter::successors(Some(error), |error| cause(*error));
        let Some(http2) = chain().find_map(|error| error.downcast_ref::<h2::Error>()) else {
            return chain()
                .any(|error| error.is::<std::io::Error>())
                .then_some(SharedEnd::Broken);
        };
        if http2.is_io() {
            return Some(SharedEnd::Broken);
        }
        if !http2.is_go_away() {
            return None;
        }
        Some(match http2.reason() {
            Some(Reason::NO_ERROR) => SharedEnd::NoError,
            Some(Reason::ENHANCE_YOUR_CALM) => SharedEnd::EnhanceYourCalm,
            Some(
                Reason::PROTOCOL_ERROR | Reason::FLOW_CONTROL_ERROR | Reason::COMPRESSION_ERROR,
            ) => SharedEnd::Protocol,
            _ => SharedEnd::Other,
        })
    }
}

/// The cause of `error`. An I/O error names the cause of the error it wraps, not that error.
fn cause<'a>(
    error: &'a (dyn std::error::Error + 'static),
) -> Option<&'a (dyn std::error::Error + 'static)> {
    match error
        .downcast_ref::<std::io::Error>()
        .map(|io| io.get_ref())
    {
        Some(Some(inner)) => Some(inner),
        _ => error.source(),
    }
}

#[cfg(test)]
#[path = "shared.test.rs"]
mod tests;
