//! The error body every public error answers.

use serde::{Deserialize, Serialize};

use crate::data_plane::DataPlaneCode;
use crate::public::PublicCode;

/// The closed code of an error body: a public code, or on a data-plane route a data-plane code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BodyCode {
    Public(PublicCode),
    DataPlane(DataPlaneCode),
}

impl BodyCode {
    /// The code's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            BodyCode::Public(code) => code.as_str(),
            BodyCode::DataPlane(code) => code.as_str(),
        }
    }
}

impl Serialize for BodyCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BodyCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        if let Ok(code) = text.parse::<PublicCode>() {
            return Ok(BodyCode::Public(code));
        }
        text.parse::<DataPlaneCode>()
            .map(BodyCode::DataPlane)
            .map_err(|_| serde::de::Error::custom(format!("unknown error code {text:?}")))
    }
}

/// The body of every public error, on a cell's API servers and on a standalone node alike.
///
/// A client ignores fields it does not know, so this response body accepts unknown fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    /// The closed code.
    pub code: BodyCode,
    /// Human text; never a dependency's raw message, which is logged instead.
    pub message: String,
    /// Whether the same request may succeed later.
    pub retryable: bool,
    /// The request's ID, as UUID text.
    pub request_id: String,
    /// Only on a failed create: every attempt it dispatched. A delete of each is safe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox_ids: Option<Vec<String>>,
    /// Present where `Retry-After` is sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    /// Only where the owner of a protected sandbox does not answer: when its last replica was
    /// committed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replicated_at_ms: Option<u64>,
    /// Only on `owner_unavailable` of a guest port: what the guest's agent said of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl ErrorBody {
    /// The `Retry-After` header value in whole seconds, at least 1, for a retryable answer.
    pub fn retry_after_header_secs(&self) -> Option<u64> {
        if !self.retryable {
            return None;
        }
        self.retry_after_ms.map(|ms| ms.div_ceil(1000).max(1))
    }
}
