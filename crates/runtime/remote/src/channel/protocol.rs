//! The remote channel's rules over its messages: the mixed-version rule, which kinds carry a
//! descriptor, and how a request decodes.
//!
//! - A request of another major is refused, not retryable; one with no version is refused the
//!   same way.
//! - A member this build does not know (a later minor's) answers `Unsupported`.
//! - An undecodable frame is refused, not retryable.

use agentrun_node_channel::ContractVersion;
use agentrun_node_channel::remote::v1::{self as wire, answer, request};
use prost::Message;

/// What a request frame decoded to.
#[derive(Debug)]
pub enum Decoded {
    /// A request of this major, of a kind this build knows.
    Request(request::Request),
    /// A refusal to answer: the frame is of another major or does not decode.
    Refuse(String),
    /// A request of this major of a kind this build does not know.
    Unsupported(String),
}

/// Decodes one request frame by the mixed-version rule.
pub fn decode_request(frame: &[u8]) -> Decoded {
    let request = match wire::Request::decode(frame) {
        Ok(request) => request,
        Err(error) => return Decoded::Refuse(format!("an undecodable request: {error}")),
    };
    if let Err(error) = ContractVersion::REMOTE.admit(request.version.map(ContractVersion::from)) {
        return Decoded::Refuse(error.to_string());
    }
    match request.request {
        Some(request) => Decoded::Request(request),
        None => Decoded::Unsupported(
            "a request of a later minor that this remote process does not know".into(),
        ),
    }
}

/// An answer in its envelope, at this build's version.
pub fn envelope(answer: answer::Answer) -> wire::Answer {
    wire::Answer {
        version: Some(ContractVersion::REMOTE.into()),
        answer: Some(answer),
    }
}

/// A request in its envelope, at this build's version.
pub fn request_envelope(request: request::Request) -> wire::Request {
    wire::Request {
        version: Some(ContractVersion::REMOTE.into()),
        request: Some(request),
    }
}

/// Whether frames of `answer`'s kind carry one descriptor: an opened root backing carries its
/// presented block device, opened by the remote process, so the control process never opens a
/// served device's path itself.
pub fn answer_carries_descriptor(answer: &answer::Answer) -> bool {
    matches!(answer, answer::Answer::OpenedRootfs(_))
}

/// Whether frames of `request`'s kind carry one descriptor: none in this major.
pub fn request_carries_descriptor(_request: &request::Request) -> bool {
    false
}

/// A request's kind, for logs.
pub fn request_kind(request: &request::Request) -> &'static str {
    use request::Request as R;
    match request {
        R::Hello(_) => "hello",
        R::Watch(_) => "watch",
        R::OpenMemory(_) => "open_memory",
        R::OpenRootfs(_) => "open_rootfs",
        R::Close(_) => "close",
        R::List(_) => "list",
        R::Fill(_) => "fill",
        R::CancelFill(_) => "cancel_fill",
        R::Publish(_) => "publish",
        R::CancelPublication(_) => "cancel_publication",
        R::AcknowledgePublication(_) => "acknowledge_publication",
        R::Store(_) => "store",
        R::FetchFiles(_) => "fetch_files",
        R::FetchWaited(_) => "fetch_waited",
        R::FetchDocument(_) => "fetch_document",
        R::AbortUploads(_) => "abort_uploads",
        R::HeldManifests(_) => "held_manifests",
        R::FlushMemory(_) => "flush_memory",
        R::Flatten(_) => "flatten",
        R::CancelFlatten(_) => "cancel_flatten",
        R::ReadRoot(_) => "read_root",
        R::Forget(_) => "forget",
        R::ImportPeer(_) => "import_peer",
        R::CancelPeerImport(_) => "cancel_peer_import",
        R::SeedPeers(_) => "seed_peers",
        R::ReleaseStock(_) => "release_stock",
        R::FetchPeerDocument(_) => "fetch_peer_document",
        R::FetchPeerObjects(_) => "fetch_peer_objects",
        R::VerifyObjects(_) => "verify_objects",
    }
}

/// An answer's kind, for logs and tests.
pub fn answer_kind(answer: &answer::Answer) -> &'static str {
    use answer::Answer as A;
    match answer {
        A::Hello(_) => "hello",
        A::Beat(_) => "beat",
        A::Opened(_) => "opened",
        A::OpenedRootfs(_) => "opened_rootfs",
        A::Closed(_) => "closed",
        A::Accepted(_) => "accepted",
        A::Filled(_) => "filled",
        A::Published(_) => "published",
        A::Listed(_) => "listed",
        A::Stored(_) => "stored",
        A::Fetched(_) => "fetched",
        A::Document(_) => "document",
        A::Refused(_) => "refused",
        A::Unsupported(_) => "unsupported",
        A::HeldAt(_) => "held_at",
        A::Flushed(_) => "flushed",
        A::Flattened(_) => "flattened",
        A::Forgotten(_) => "forgotten",
        A::PeerImported(_) => "peer_imported",
        A::StockReleased(_) => "stock_released",
        A::PeerFetched(_) => "peer_fetched",
        A::Verified(_) => "verified",
    }
}

#[cfg(test)]
#[path = "protocol.test.rs"]
mod tests;
