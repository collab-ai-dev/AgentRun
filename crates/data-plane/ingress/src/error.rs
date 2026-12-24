//! The public ingress's errors: the answers it gives a client itself, each with its data-plane
//! code; a control-plane read that failed; and what refuses a start.

use std::any::Any;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_error::{
    BodyCode, Condition, DataPlaneCode, ErrorBody, ErrorExt, HttpStatus, InternalCode,
    PublicAnswer, PublicCode, StatusCode, stack_trace_debug,
};
use agentrun_identity::RequestId;
use agentrun_telemetry::REQUEST_ID_HEADER;
use agentrun_ticket::{KeyError, TicketError};
use bytes::Bytes;
use http::header::{CONTENT_TYPE, RETRY_AFTER};
use http::{HeaderValue, Method, Response};
use http_body_util::Full;
use snafu::{Location, Snafu};

/// A request the ingress answers itself, with one of the data-plane codes.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum RequestError {
    #[snafu(display("the request is malformed: {reason}"))]
    Malformed {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("no ticket was presented"))]
    NoTicket {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the ticket is refused"))]
    Ticket {
        source: TicketError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("port {port} is the SDK daemon's; it is served on the SDK origin only"))]
    SdkPort {
        port: u16,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the ingress replica's connection limit is reached"))]
    ConnectionLimit {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("no such sandbox"))]
    NotFound {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the sandbox is archived; resume it to reach it"))]
    OwnerUnresolved {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the sandbox is deleted"))]
    Gone {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the sandbox's owner cannot be reached now: {reason}"))]
    OwnerUnavailable {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the request went to the sandbox's owner and may have run: {reason}"))]
    OutcomeUnknown {
        reason: &'static str,
        /// Whether the request's method has no effect by contract, so that it may be sent again.
        safe_method: bool,
        #[snafu(implicit)]
        location: Location,
    },
}

impl RequestError {
    /// A malformed request.
    pub fn malformed(reason: &'static str) -> Self {
        MalformedSnafu { reason }.build()
    }

    /// An owner that cannot be reached now.
    pub fn owner_unavailable(reason: &'static str) -> Self {
        OwnerUnavailableSnafu { reason }.build()
    }

    /// A request with `method` that went to an owner, and got no answer.
    pub fn outcome_unknown(reason: &'static str, method: &Method) -> Self {
        OutcomeUnknownSnafu {
            reason,
            safe_method: method.is_safe(),
        }
        .build()
    }

    /// Whether the client may send the same request again.
    pub fn retryable(&self) -> bool {
        let safe_method = matches!(
            self,
            RequestError::OutcomeUnknown {
                safe_method: true,
                ..
            }
        );
        self.data_plane_code().retryable_for(safe_method)
    }

    /// The data-plane code the client is answered.
    pub fn data_plane_code(&self) -> DataPlaneCode {
        match self {
            RequestError::Malformed { .. } => DataPlaneCode::InvalidIngressRequest,
            RequestError::NoTicket { .. } => DataPlaneCode::InvalidCapability,
            RequestError::Ticket { source, .. } => source.data_plane_code(),
            RequestError::SdkPort { .. } => DataPlaneCode::SdkPortNeedsSdkOrigin,
            RequestError::ConnectionLimit { .. } => DataPlaneCode::ConnectionLimit,
            RequestError::NotFound { .. } => DataPlaneCode::NotFound,
            RequestError::OwnerUnresolved { .. } => DataPlaneCode::OwnerUnresolved,
            RequestError::Gone { .. } => DataPlaneCode::Gone,
            RequestError::OwnerUnavailable { .. } => DataPlaneCode::OwnerUnavailable,
            RequestError::OutcomeUnknown { .. } => DataPlaneCode::OutcomeUnknown,
        }
    }

    /// The error body and headers of this answer: `Retry-After: 1` on every retryable one.
    pub fn answer(&self, request_id: RequestId) -> Response<Full<Bytes>> {
        let code = self.data_plane_code();
        let retryable = self.retryable();
        let retry_after_secs = if retryable {
            Some(code.fixed_retry_after_secs().unwrap_or(1))
        } else {
            None
        };
        let body = ErrorBody {
            code: BodyCode::DataPlane(code),
            message: self.to_string(),
            retryable,
            request_id: request_id.to_string(),
            sandbox_ids: None,
            retry_after_ms: retry_after_secs.map(|s| u64::from(s) * 1000),
        };
        let bytes = serde_json::to_vec(&body).unwrap_or_default();
        let mut response = Response::new(Full::new(Bytes::from(bytes)));
        *response.status_mut() =
            http::StatusCode::from_u16(code.status().0).unwrap_or(http::StatusCode::BAD_REQUEST);
        let headers = response.headers_mut();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        if let Some(secs) = retry_after_secs {
            headers.insert(RETRY_AFTER, HeaderValue::from(secs));
        }
        if let Ok(value) = HeaderValue::from_str(&request_id.to_string()) {
            headers.insert(REQUEST_ID_HEADER, value);
        }
        response
    }
}

impl ErrorExt for RequestError {
    fn status_code(&self) -> StatusCode {
        let public = match self.data_plane_code() {
            DataPlaneCode::InvalidIngressRequest => PublicCode::InvalidRequest.answer(),
            DataPlaneCode::InvalidCapability
            | DataPlaneCode::CapabilityExpired
            | DataPlaneCode::UnsupportedCapabilityVersion => PublicCode::Unauthenticated.answer(),
            DataPlaneCode::CapabilityScopeDenied | DataPlaneCode::SdkPortNeedsSdkOrigin => {
                PublicCode::Forbidden.answer()
            }
            DataPlaneCode::NotFound => PublicCode::NotFound.answer(),
            DataPlaneCode::ExplicitResumeRequired | DataPlaneCode::OwnerUnresolved => {
                PublicCode::ExplicitResumeRequired.answer()
            }
            DataPlaneCode::Unsupported => PublicCode::UnsupportedCombination.answer(),
            DataPlaneCode::Gone => PublicCode::Gone.answer(),
            DataPlaneCode::ConnectionLimit => PublicCode::RateLimited.answer(),
            DataPlaneCode::OwnerUnavailable | DataPlaneCode::RouteClosed => {
                PublicCode::OwnerUnavailable.answer()
            }
            DataPlaneCode::OutcomeUnknown => PublicAnswer {
                retryable: self.retryable(),
                ..PublicCode::OperationOutcomeAmbiguous.answer()
            },
        };
        StatusCode::Public(public)
    }

    fn retry_after(&self) -> Option<Duration> {
        self.retryable().then_some(Duration::from_secs(1))
    }

    fn http_status(&self) -> HttpStatus {
        self.data_plane_code().status()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A read of the control plane that got no usable answer.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum ApiError {
    #[snafu(display("the API server answered {status} {code}"))]
    Refused {
        code: String,
        status: u16,
        retry_after: Option<Duration>,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("no API server answered: {reason}"))]
    Unavailable {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ApiError {
    /// A refusal with an internal code.
    pub fn refused(code: &str, status: u16, retry_after: Option<Duration>) -> Self {
        RefusedSnafu {
            code,
            status,
            retry_after,
        }
        .build()
    }

    /// A read that got no answer.
    pub fn unavailable(reason: impl Into<String>) -> Self {
        UnavailableSnafu {
            reason: reason.into(),
        }
        .build()
    }
}

impl ErrorExt for ApiError {
    fn status_code(&self) -> StatusCode {
        match self {
            ApiError::Refused { code, .. } => match code.parse::<InternalCode>() {
                Ok(code) => StatusCode::Internal(code),
                Err(_) => match code.parse::<PublicCode>() {
                    Ok(code) => StatusCode::Public(code.answer()),
                    Err(_) => StatusCode::Public(PublicCode::Internal.answer()),
                },
            },
            ApiError::Unavailable { .. } => {
                StatusCode::Public(PublicCode::Internal.answer_when(Condition::RetryableDependency))
            }
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            ApiError::Refused { retry_after, .. } => *retry_after,
            ApiError::Unavailable { .. } => None,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// What refuses a start of the public ingress.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum IngressError {
    #[snafu(display("cannot read the configuration {}", path.display()))]
    ReadConfig {
        path: PathBuf,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the configuration {} does not parse", path.display()))]
    ParseConfig {
        path: PathBuf,
        #[snafu(source)]
        error: toml::de::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the configuration is refused: {reason}"))]
    InvalidConfig {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a ticket key or the forwarding key is refused"))]
    Key {
        source: KeyError,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a secret or the transport identity does not load"))]
    Transport {
        source: agentrun_tls::Error,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot listen on {address}"))]
    Bind {
        address: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for IngressError {
    fn status_code(&self) -> StatusCode {
        match self {
            IngressError::Key { source, .. } => source.status_code(),
            IngressError::Transport { source, .. } => source.status_code(),
            IngressError::ReadConfig { .. }
            | IngressError::ParseConfig { .. }
            | IngressError::InvalidConfig { .. } => {
                StatusCode::Internal(InternalCode::InvalidRequest)
            }
            IngressError::Bind { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
