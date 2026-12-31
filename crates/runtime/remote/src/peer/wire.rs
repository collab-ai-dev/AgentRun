//! The peer transport's messages (`agentrun.peer.v1`), as protobuf types written by hand over
//! the schema's field numbers: the wire crates generate no code for this package. Every message
//! carries `version` (major 1, any minor) and a 16-byte `request_id`.

use agentrun_fact_wire::common::v1::ContractVersion;

/// How a read was answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum ReadStatus {
    Unspecified = 0,
    Served = 1,
    /// `retryable` says whether the provider failed to read an object it holds.
    Refused = 2,
    /// Not served now; ask later, hold nothing against the provider.
    Busy = 3,
    /// The provider does not hold what the read names; ask it for the rest.
    NotHeld = 4,
}

/// The priority a range read states.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum RangePriority {
    Unspecified = 0,
    Foreground = 1,
    Background = 2,
}

/// The two ends of a read as the transport and cluster membership bind them.
#[derive(Clone, PartialEq, prost::Message)]
pub struct Ends {
    /// 64 lowercase hex: the consumer's Ed25519 public key.
    #[prost(string, tag = "1")]
    pub consumer_endpoint: String,
    /// `node_id/instance_uid`.
    #[prost(string, tag = "2")]
    pub consumer_node_instance: String,
    #[prost(string, tag = "3")]
    pub provider_endpoint: String,
    #[prost(string, tag = "4")]
    pub provider_node_instance: String,
}

/// `POST /artifact-range/1`.
#[derive(Clone, PartialEq, prost::Message)]
pub struct RangeRead {
    #[prost(message, optional, tag = "1")]
    pub version: Option<ContractVersion>,
    #[prost(bytes = "vec", tag = "2")]
    pub request_id: Vec<u8>,
    #[prost(string, tag = "3")]
    pub artifact_id: String,
    #[prost(bytes = "vec", tag = "4")]
    pub manifest_digest: Vec<u8>,
    #[prost(string, tag = "5")]
    pub blob: String,
    /// The object's name, by its content or as its writer assigned it.
    #[prost(string, tag = "6")]
    pub object: String,
    #[prost(uint64, tag = "7")]
    pub object_size: u64,
    #[prost(uint64, tag = "8")]
    pub first_chunk: u64,
    #[prost(uint64, tag = "9")]
    pub chunk_count: u64,
    #[prost(uint64, tag = "10")]
    pub offset: u64,
    #[prost(uint64, tag = "11")]
    pub length: u64,
    /// The authorized reader.
    #[prost(string, tag = "12")]
    pub tenant_id: String,
    #[prost(message, optional, tag = "13")]
    pub ends: Option<Ends>,
    #[prost(uint64, tag = "14")]
    pub max_returned_bytes: u64,
    /// A duration from receipt.
    #[prost(uint64, tag = "15")]
    pub deadline_ms: u64,
    #[prost(enumeration = "RangePriority", tag = "16")]
    pub priority: i32,
}

/// The header of a range read's answer.
#[derive(Clone, PartialEq, prost::Message)]
pub struct RangeAnswer {
    #[prost(message, optional, tag = "1")]
    pub version: Option<ContractVersion>,
    #[prost(bytes = "vec", tag = "2")]
    pub request_id: Vec<u8>,
    #[prost(enumeration = "ReadStatus", tag = "3")]
    pub status: i32,
    /// Of the bytes that follow; 0 on a refusal.
    #[prost(uint64, tag = "4")]
    pub offset: u64,
    /// The raw byte count that follows; 0 on a refusal.
    #[prost(uint64, tag = "5")]
    pub length: u64,
    /// A refusal only, for logs.
    #[prost(string, tag = "6")]
    pub reason: String,
    #[prost(bool, tag = "7")]
    pub retryable: bool,
    #[prost(uint32, tag = "8")]
    pub granted_reads: u32,
}

/// `POST /artifact-root/1`.
#[derive(Clone, PartialEq, prost::Message)]
pub struct RootRead {
    #[prost(message, optional, tag = "1")]
    pub version: Option<ContractVersion>,
    #[prost(bytes = "vec", tag = "2")]
    pub request_id: Vec<u8>,
    #[prost(string, tag = "3")]
    pub artifact_id: String,
    #[prost(bytes = "vec", tag = "4")]
    pub manifest_digest: Vec<u8>,
    #[prost(bytes = "vec", tag = "5")]
    pub root_digest: Vec<u8>,
    /// The authorized reader, not necessarily the owner.
    #[prost(string, tag = "6")]
    pub tenant_id: String,
    #[prost(message, optional, tag = "7")]
    pub ends: Option<Ends>,
    /// 16 UUID bytes, or empty.
    #[prost(bytes = "vec", tag = "8")]
    pub operation_id: Vec<u8>,
    /// 1 to 16 MiB: a ceiling, never an exact size.
    #[prost(uint64, tag = "9")]
    pub maximum_bytes: u64,
}

/// The header of a root read's answer.
#[derive(Clone, PartialEq, prost::Message)]
pub struct RootAnswer {
    #[prost(message, optional, tag = "1")]
    pub version: Option<ContractVersion>,
    #[prost(bytes = "vec", tag = "2")]
    pub request_id: Vec<u8>,
    #[prost(enumeration = "ReadStatus", tag = "3")]
    pub status: i32,
    #[prost(bytes = "vec", tag = "4")]
    pub root_digest: Vec<u8>,
    /// At most the ceiling; 0 on a refusal.
    #[prost(uint64, tag = "5")]
    pub body_bytes: u64,
    #[prost(bool, tag = "6")]
    pub retryable: bool,
}

/// `POST /artifact-document/1`.
#[derive(Clone, PartialEq, prost::Message)]
pub struct DocumentRead {
    #[prost(message, optional, tag = "1")]
    pub version: Option<ContractVersion>,
    #[prost(bytes = "vec", tag = "2")]
    pub request_id: Vec<u8>,
    /// SHA-256 of the canonical document.
    #[prost(bytes = "vec", tag = "3")]
    pub digest: Vec<u8>,
    #[prost(message, optional, tag = "4")]
    pub ends: Option<Ends>,
    /// 1 to 16 MiB.
    #[prost(uint64, tag = "5")]
    pub maximum_bytes: u64,
}

/// The header of a document read's answer.
#[derive(Clone, PartialEq, prost::Message)]
pub struct DocumentAnswer {
    #[prost(message, optional, tag = "1")]
    pub version: Option<ContractVersion>,
    #[prost(bytes = "vec", tag = "2")]
    pub request_id: Vec<u8>,
    #[prost(enumeration = "ReadStatus", tag = "3")]
    pub status: i32,
    #[prost(bytes = "vec", tag = "4")]
    pub digest: Vec<u8>,
    #[prost(uint64, tag = "5")]
    pub body_bytes: u64,
    #[prost(bool, tag = "6")]
    pub retryable: bool,
}

/// The major of the peer transport this build speaks.
pub const MAJOR: u32 = 1;

/// The version this build states.
pub fn version() -> Option<ContractVersion> {
    Some(ContractVersion {
        major: MAJOR,
        minor: 0,
    })
}

/// Whether `version` is of this build's major.
pub fn admits(version: Option<&ContractVersion>) -> bool {
    version.is_some_and(|v| v.major == MAJOR)
}

#[cfg(test)]
#[path = "wire.test.rs"]
mod tests;
