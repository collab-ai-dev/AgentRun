//! The public ingress's errors: the answers it gives a client itself, each with its data-plane
//! code; a control-plane read that failed; and what refuses a start.

use std::any::Any;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_error::{
    BodyCode, DataPlaneCode, ErrorBody, ErrorExt, HttpStatus, InternalCode, PublicAnswer,
    PublicCode, StatusCode, stack_trace_debug,
};
use agentrun_identity::RequestId;
use agentrun_internal_api::models::InternalErrorCode;
use agentrun_telemetry::REQUEST_ID_HEADER;
use agentrun_ticket::{KeyError, TicketError};
use bytes::Bytes;
use http::header::{CONTENT_TYPE, RETRY_AFTER};
use http::{HeaderValue, Method, Response};
use http_body_util::Full;
use snafu::{Location, Snafu};

use crate::admission::AdmissionBound;
use crate::api::AnswerClass;
use crate::sdk::Refused;

/// The wait an answer names when nothing says better.
pub(crate) const SHORTEST_WAIT: Duration = Duration::from_secs(1);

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

    #[snafu(display("signed file URLs are not served; use files.read and files.write"))]
    SignedUrl {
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

    #[snafu(display("{}", match bound {
        AdmissionBound::Replica => "the ingress replica's connection limit is reached",
        AdmissionBound::Tenant => "the tenant's share of the ingress replica's connections is used",
        AdmissionBound::Sandbox => "the sandbox's connection limit on this ingress replica is reached",
    }))]
    ConnectionLimit {
        bound: AdmissionBound,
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

    #[snafu(display("the sandbox is being restored; it is reachable once its restore ends"))]
    Restoring {
        retry_after: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the sandbox's owner cannot be reached now: {reason}"))]
    OwnerUnavailable {
        reason: &'static str,
        retry_after: Duration,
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
        OwnerUnavailableSnafu {
            reason,
            retry_after: SHORTEST_WAIT,
        }
        .build()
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
            RequestError::NoTicket { .. } | RequestError::SignedUrl { .. } => {
                DataPlaneCode::InvalidCapability
            }
            RequestError::Ticket { source, .. } => source.data_plane_code(),
            RequestError::SdkPort { .. } => DataPlaneCode::SdkPortNeedsSdkOrigin,
            RequestError::ConnectionLimit { .. } => DataPlaneCode::ConnectionLimit,
            RequestError::NotFound { .. } => DataPlaneCode::NotFound,
            RequestError::OwnerUnresolved { .. } => DataPlaneCode::OwnerUnresolved,
            RequestError::Gone { .. } => DataPlaneCode::Gone,
            RequestError::Restoring { .. } => DataPlaneCode::Restoring,
            RequestError::OwnerUnavailable { .. } => DataPlaneCode::OwnerUnavailable,
            RequestError::OutcomeUnknown { .. } => DataPlaneCode::OutcomeUnknown,
        }
    }

    /// How long the client waits before it asks again, in whole seconds, at least one; none for
    /// an answer that is not retryable.
    fn retry_after_secs(&self) -> Option<u64> {
        let wait = match self {
            RequestError::Restoring { retry_after, .. }
            | RequestError::OwnerUnavailable { retry_after, .. } => *retry_after,
            _ if self.retryable() => SHORTEST_WAIT,
            _ => return None,
        };
        let whole = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
        Some(whole.max(SHORTEST_WAIT.as_secs()))
    }

    /// The refusal, to be said in the words of the SDK origin.
    pub(crate) fn refused(&self) -> Refused {
        Refused {
            code: self.data_plane_code(),
            message: self.to_string(),
            retryable: self.retryable(),
            retry_after: self.retry_after_secs().map(HeaderValue::from),
            port_closed: false,
        }
    }

    /// The error body and headers of this answer: a `Retry-After` on every retryable one.
    pub fn answer(&self, request_id: RequestId) -> Response<Full<Bytes>> {
        let code = self.data_plane_code();
        let retry_after_secs = self.retry_after_secs();
        let body = ErrorBody {
            code: BodyCode::DataPlane(code),
            message: self.to_string(),
            retryable: self.retryable(),
            request_id: request_id.to_string(),
            sandbox_ids: None,
            retry_after_ms: retry_after_secs.map(|s| s * 1000),
            replicated_at_ms: None,
            reason: None,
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
            DataPlaneCode::GuestRefused => PublicCode::LifecycleConflict.answer(),
            DataPlaneCode::Gone => PublicCode::Gone.answer(),
            DataPlaneCode::ConnectionLimit => PublicCode::RateLimited.answer(),
            DataPlaneCode::OwnerUnavailable | DataPlaneCode::RouteClosed => {
                PublicCode::OwnerUnavailable.answer()
            }
            DataPlaneCode::Restoring => PublicCode::Restoring.answer(),
            DataPlaneCode::OutcomeUnknown => PublicAnswer {
                retryable: self.retryable(),
                ..PublicCode::OperationOutcomeAmbiguous.answer()
            },
        };
        StatusCode::Public(public)
    }

    fn retry_after(&self) -> Option<Duration> {
        self.retry_after_secs().map(Duration::from_secs)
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
        code: InternalErrorCode,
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
    pub fn refused(code: InternalErrorCode, status: u16, retry_after: Option<Duration>) -> Self {
        RefusedSnafu {
            code,
            status,
            retry_after,
        }
        .build()
    }

    /// What the error speaks of.
    pub fn class(&self) -> AnswerClass {
        match self {
            ApiError::Refused { code, .. } => AnswerClass::of(*code),
            ApiError::Unavailable { .. } => AnswerClass::Unanswered,
        }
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
            ApiError::Refused { code, .. } => {
                let code = code.to_string();
                match (code.parse::<InternalCode>(), code.parse::<PublicCode>()) {
                    (Ok(code), _) => StatusCode::Internal(code),
                    (Err(_), Ok(code)) => StatusCode::Public(code.answer()),
                    (Err(_), Err(_)) => StatusCode::Public(PublicCode::Internal.answer()),
                }
            }
            ApiError::Unavailable { .. } => StatusCode::Public(PublicAnswer::DEPENDENCY_AWAY),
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

    #[snafu(display("{key} changes with a restart only"))]
    NeedsRestart {
        key: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the process may open {hard} descriptors and needs {need}: raise its limit (LimitNOFILE), or lower max_client_connections or max_connections"
    ))]
    Descriptors {
        need: u64,
        hard: u64,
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
            | IngressError::InvalidConfig { .. }
            | IngressError::NeedsRestart { .. }
            | IngressError::Descriptors { .. } => {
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
