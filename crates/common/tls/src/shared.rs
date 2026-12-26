//! The bounds of a hop between two processes of the platform that carries the requests of many
//! tenants: of its HTTP/2 connection, and of the heads of requests and answers. Both ends of such
//! a hop, and the ends that face the client and the guest, take them from here.

use agentrun_metrics::LabelSet;
use h2::Reason;
use http::HeaderMap;

/// Streams the calling process may cancel before the serving one accepted them; one more ends
/// the connection, and every other tenant's stream on it.
///
/// The HTTP/2 library's own bound is 20: it guards a listener that strangers reach against a peer
/// that opens and resets streams for ever. Here the peer is a process of the platform behind
/// mutual TLS, and twenty clients that give up while the serving process has no processor for a
/// moment are an ordinary event. The stream limit bounds what streams hold; a stream that was
/// reset no longer counts towards it, so this many small records are what it adds.
pub const MAX_PENDING_RESETS: usize = 4_096;

/// The window of one stream: what its sender may send before the reader took anything. It bounds
/// one stream to a window for each round trip, about 1 GiB/s at 0.5 ms.
pub const STREAM_WINDOW: u32 = 512 * 1024;

/// The window of the whole connection, the largest HTTP/2 has.
///
/// The receiver gives window back when the bytes are read, so the unread bytes of a stream that
/// stands still take from the window of every other stream. With the library's 1 MiB two uploads
/// nobody read stopped a connection, and with it the traffic of an eighth of a node's sandboxes.
/// This one is above the windows of all streams together: a stream stops only itself.
pub const CONNECTION_WINDOW: u32 = (1 << 31) - 1;

/// The streams one connection carries.
pub const MAX_STREAMS: u32 = 4_095;

/// What a sender keeps of one stream while the connection takes nothing.
pub const SEND_BUFFER: usize = 128 * 1024;

/// The largest head of a client's request, its request line included, and of a guest's answer.
pub const HEAD_BYTES: usize = 64 * 1024;

/// The most headers of a client's request and of a guest's answer.
pub const HEAD_HEADERS: usize = 256;

/// The most headers of a message on the hop: each process adds a few of its own.
pub const HOP_HEADERS: usize = HEAD_HEADERS + 8;

/// The largest head on the hop. HTTP/2 counts 32 bytes more for each header (RFC 9113, 6.5.2), and
/// the calling process adds the ticket (up to 8 KiB), the sealed metadata and the request ID.
pub const HOP_HEAD_BYTES: u32 = 96 * 1024;

const _: () = assert!(HOP_HEAD_BYTES as usize >= HEAD_BYTES + 32 * HOP_HEADERS + 16 * 1024);

/// The bytes of `headers` in an HTTP/1.1 head.
pub fn header_bytes(headers: &HeaderMap) -> usize {
    headers
        .iter()
        .map(|(name, value)| name.as_str().len() + value.len() + 4)
        .sum()
}

const _: () = assert!(MAX_STREAMS as u64 * STREAM_WINDOW as u64 <= CONNECTION_WINDOW as u64);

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
