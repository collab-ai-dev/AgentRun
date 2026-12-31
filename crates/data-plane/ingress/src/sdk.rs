//! The words of the SDK origin. The SDK raises by the `code` of an error's body, which it knows as
//! a Connect code or as a number, and by two texts of the proxy its daemon usually stands behind;
//! a native code there is unknown to it, or, as `not_found`, means a missing file. So every answer
//! on this origin that is not the guest's is said in its words, with the native code beside.

use std::time::Duration;

use agentrun_error::{DataPlaneCode, ErrorBody};
use agentrun_identity::RequestId;
use agentrun_relay::{PORT_CLOSED, REFUSED_HEADER};
use agentrun_telemetry::REQUEST_ID_HEADER;
use agentrun_ticket::SDK_DAEMON_PORT;
use bytes::Bytes;
use http::header::{CONTENT_TYPE, RETRY_AFTER};
use http::{HeaderMap, HeaderValue, Response, StatusCode};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Body;
use serde_json::{Value, json};

/// The native code of an answer in the SDK's words.
pub(crate) const CODE_HEADER: &str = "x-agentrun-code";

/// What the SDK reads as a sandbox that does not run.
const NOT_FOUND: &str = "The sandbox was not found";

/// What the SDK reads as a sandbox that runs with nothing listening there.
const NOT_OPEN: &str = "The sandbox is running but port is not open";

/// The most of an owner's refusal that is read, and how long it may take.
const REFUSAL_BYTES: usize = 16 * 1024;
const REFUSAL_WITHIN: Duration = Duration::from_secs(5);

/// The status an answer has outside the SDK origin, among its extensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeStatus(pub(crate) StatusCode);

/// A refusal as either hop knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refused {
    pub(crate) code: DataPlaneCode,
    pub(crate) message: String,
    pub(crate) retryable: bool,
    pub(crate) retry_after: Option<HeaderValue>,
    /// The guest runs and nothing listens on the port.
    pub(crate) port_closed: bool,
}

impl Refused {
    /// The status, code and message the SDK understands.
    fn words(&self, port: Option<u16>) -> (u16, Value, String) {
        use DataPlaneCode as C;
        let said = &self.message;
        let connect = |status: u16, code: &str| (status, json!(code), said.clone());
        match self.code {
            // Whether its health is asked for or a file: the sandbox does not run.
            C::NotFound | C::Gone | C::OwnerUnresolved | C::ExplicitResumeRequired => {
                (502, json!(502), format!("{NOT_FOUND}: {said}"))
            }
            // The daemon's own port opens again a moment later: the sandbox runs, and its health
            // must not say that it does not.
            C::OwnerUnavailable if self.port_closed && port != Some(SDK_DAEMON_PORT) => {
                (502, json!(502), NOT_OPEN.to_owned())
            }
            C::OwnerUnavailable | C::RouteClosed | C::Restoring => connect(503, "unavailable"),
            C::OutcomeUnknown => connect(504, "unavailable"),
            C::ConnectionLimit => connect(429, "resource_exhausted"),
            C::InvalidCapability | C::CapabilityExpired | C::UnsupportedCapabilityVersion => (
                401,
                json!("unauthenticated"),
                format!("{said}; connect to the sandbox for a new token"),
            ),
            C::CapabilityScopeDenied | C::SdkPortNeedsSdkOrigin => {
                connect(403, "permission_denied")
            }
            C::InvalidIngressRequest => connect(400, "invalid_argument"),
            C::Unsupported | C::GuestRefused => connect(409, "failed_precondition"),
        }
    }

    /// The answer on the SDK origin to a request for `port`, where it named one.
    pub(crate) fn answer(self, port: Option<u16>, request_id: RequestId) -> Response<Full<Bytes>> {
        let (status, code, message) = self.words(port);
        let body = json!({
            "code": code,
            "message": message,
            "agentrun_code": self.code.as_str(),
            "retryable": self.retryable,
            "request_id": request_id.to_string(),
        });
        let mut response = Response::new(Full::new(Bytes::from(body.to_string())));
        *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
        if let Ok(native) = StatusCode::from_u16(self.code.status().0) {
            response.extensions_mut().insert(NativeStatus(native));
        }
        let headers = response.headers_mut();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(CODE_HEADER, HeaderValue::from_static(self.code.as_str()));
        if let Some(wait) = self.retry_after {
            headers.insert(RETRY_AFTER, wait);
        }
        if let Ok(id) = HeaderValue::from_str(&request_id.to_string()) {
            headers.insert(REQUEST_ID_HEADER, id);
        }
        response
    }
}

/// Whether an owner's answer is its own refusal and not the guest's.
pub(crate) fn is_refusal(headers: &HeaderMap) -> bool {
    headers.contains_key(REFUSED_HEADER)
}

/// Reads an owner's own refusal. One that does not come whole is an owner that cannot be reached.
pub(crate) async fn read<B: Body<Data = Bytes>>(response: Response<B>) -> Refused
where
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let (parts, body) = response.into_parts();
    let body = std::pin::pin!(Limited::new(body, REFUSAL_BYTES));
    let read = tokio::time::timeout(REFUSAL_WITHIN, body.collect()).await;
    let body = read
        .ok()
        .and_then(Result::ok)
        .and_then(|body| serde_json::from_slice::<ErrorBody>(&body.to_bytes()).ok());
    // Some codes of the two planes share their text, and only the text is on the wire.
    let read = body.and_then(|body| {
        let code = body.code.as_str().parse::<DataPlaneCode>().ok()?;
        Some((code, body.message, body.retryable))
    });
    let (code, message, retryable) = read.unwrap_or_else(|| {
        (
            DataPlaneCode::OwnerUnavailable,
            "the sandbox's owner refused the request".to_owned(),
            true,
        )
    });
    Refused {
        code,
        message,
        retryable,
        retry_after: parts.headers.get(RETRY_AFTER).cloned(),
        port_closed: parts
            .headers
            .get(REFUSED_HEADER)
            .is_some_and(|mark| mark.as_bytes() == PORT_CLOSED.as_bytes()),
    }
}

#[cfg(test)]
#[path = "sdk.test.rs"]
mod tests;
