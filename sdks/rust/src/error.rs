//! The SDK's error: a public error answer with its typed body, or a failure of the client itself.

use std::any::Any;
use std::time::Duration;

use agentrun_desktop_protocol::HelperExit;
use agentrun_error::{
    BodyCode, DataPlaneCode, ErrorBody, ErrorExt, HttpStatus, PublicAnswer, PublicCode, StatusCode,
    stack_trace_debug,
};
use agentrun_guest_wire::{AgentError, AgentErrorCode};
use snafu::{Location, Snafu};

use crate::data_plane::StreamCursor;

/// The SDK's result.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why a call failed.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum Error {
    /// The server answered an error body: a public code, or on a data-plane route a data-plane
    /// code.
    #[snafu(display("{status} {}: {}", body.code.as_str(), body.message))]
    Api {
        status: u16,
        body: Box<ErrorBody>,
        retry_after: Option<Duration>,
        #[snafu(implicit)]
        location: Location,
    },

    /// A create whose outcome is unknown; the SDK deleted the attempts it was asked to.
    #[snafu(display(
        "the create's outcome is ambiguous ({}): deleted {deleted:?}, left {remaining:?}",
        body.message
    ))]
    CreateAmbiguous {
        body: Box<ErrorBody>,
        deleted: Vec<String>,
        remaining: Vec<String>,
        #[snafu(implicit)]
        location: Location,
    },

    /// The server answered a status the route does not declare, without an error body.
    #[snafu(display("the server answered {status}: {text}"))]
    UnexpectedAnswer {
        status: u16,
        text: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The request did not reach the server, or its answer did not come back.
    #[snafu(display("cannot exchange a request with {endpoint}"))]
    Transport {
        endpoint: String,
        #[snafu(source)]
        error: hyper_util::client::legacy::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A connection to the data plane failed.
    #[snafu(display("the connection to {endpoint} failed"))]
    Connect {
        endpoint: String,
        #[snafu(source)]
        error: hyper::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The data-plane connector could not open a connection.
    #[snafu(display("cannot connect to {endpoint}: {reason}"))]
    Dial {
        endpoint: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The answer's body could not be read.
    #[snafu(display("cannot read the answer's body"))]
    ReadBody {
        #[snafu(source)]
        error: Box<dyn std::error::Error + Send + Sync>,
        #[snafu(implicit)]
        location: Location,
    },

    /// No answer came within the call's bound.
    #[snafu(display("no answer within {timeout:?}"))]
    Timeout {
        timeout: Duration,
        #[snafu(implicit)]
        location: Location,
    },

    /// The answer is not the model the route declares.
    #[snafu(display("cannot decode the answer as {what}"))]
    Decode {
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The request could not be encoded.
    #[snafu(display("cannot encode the request"))]
    Encode {
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// An argument the client checks before it sends anything.
    #[snafu(display("invalid {what}: {reason}"))]
    InvalidArgument {
        what: &'static str,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The endpoint is not an `http` or `https` URL.
    #[snafu(display("invalid endpoint {endpoint:?}: {reason}"))]
    InvalidEndpoint {
        endpoint: String,
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The TLS configuration could not be built.
    #[snafu(display("cannot configure TLS: {reason}"))]
    Tls {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The guest agent refused a request.
    #[snafu(display("the agent refused: {}: {}", agent_code(refusal.code), refusal.message))]
    Agent {
        refusal: AgentError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A frame of the guest wire does not decode or encode.
    #[snafu(display("a guest wire frame is invalid"))]
    Wire {
        source: agentrun_guest_wire::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The agent connection ended before the answer.
    #[snafu(display("the agent connection closed: {reason}"))]
    ConnectionClosed {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The agent answered none of the connections that were made to it.
    #[snafu(display(
        "the agent answered none of {attempts} connections, the last because: {last}"
    ))]
    ConnectTimedOut {
        attempts: u32,
        /// Why the last of them failed.
        last: Box<Error>,
        #[snafu(implicit)]
        location: Location,
    },

    /// The agent did not answer a request in time. It may have done what was asked: a repeat under
    /// this key does nothing twice.
    #[snafu(display(
        "the agent did not answer in time, and may have done what was asked: repeat it under its \
         key {key}"
    ))]
    RequestTimedOut {
        key: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The process reads its input no more, or it ended. Its events go on.
    #[snafu(display("the process reads no more input, after {sent} bytes were sent to it"))]
    InputEnded {
        sent: u64,
        #[snafu(implicit)]
        location: Location,
    },

    /// The agent did not take input that the process still waits for.
    #[snafu(display("the process's input was refused: {reason}"))]
    InputRefused {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The process runs, and this client does not follow it: attach to it to do so.
    #[snafu(display("this client does not follow the process: {reason}"))]
    Detached {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The process ended, and the agent no longer had all of its output.
    #[snafu(display(
        "the output of execution {execution_id} has holes: {stdout} bytes of its standard output \
         and {stderr} of its standard error are gone"
    ))]
    OutputLost {
        execution_id: u64,
        stdout: u64,
        stderr: u64,
        #[snafu(implicit)]
        location: Location,
    },

    /// The sandbox was paused while the client followed a process, which goes on once the sandbox
    /// is resumed.
    #[snafu(display("the sandbox is paused, and its process with it"))]
    SandboxPaused {
        /// The process, where its start was answered.
        execution: Option<u64>,
        /// How far its output was read: attach with it after a resume.
        cursor: StreamCursor,
        #[snafu(implicit)]
        location: Location,
    },

    /// The agent sent something the wire does not allow here.
    #[snafu(display("the agent broke the protocol: {reason}"))]
    Protocol {
        reason: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A desktop helper refused a request, or never ran (`exit` is `None`).
    #[snafu(display("{helper} refused: {message}"))]
    Helper {
        /// The helper's name.
        helper: &'static str,
        exit: Option<HelperExit>,
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// A desktop request or a helper's answer breaks the desktop protocol.
    #[snafu(display("a desktop request or its answer is invalid"))]
    Desktop {
        source: agentrun_desktop_protocol::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// Reading or writing a data-plane stream or a local file failed.
    #[snafu(display("I/O failed: {what}"))]
    Io {
        what: &'static str,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

pub(crate) fn agent_code(code: AgentErrorCode) -> &'static str {
    match code {
        AgentErrorCode::InvalidRequest => "invalid_request",
        AgentErrorCode::NotFound => "not_found",
        AgentErrorCode::Conflict => "conflict",
        AgentErrorCode::PermissionDenied => "permission_denied",
        AgentErrorCode::ResourceExhausted => "resource_exhausted",
        AgentErrorCode::Unsupported => "unsupported",
        AgentErrorCode::Indeterminate => "indeterminate",
        AgentErrorCode::Internal => "internal",
    }
}

impl Error {
    /// The error body the server answered, if it answered one.
    pub fn body(&self) -> Option<&ErrorBody> {
        match self {
            Error::Api { body, .. } | Error::CreateAmbiguous { body, .. } => Some(body),
            _ => None,
        }
    }

    /// The closed code of the server's error body, if it answered one.
    pub fn code(&self) -> Option<BodyCode> {
        self.body().map(|body| body.code)
    }

    /// The public code of the server's error body, if it answered one with a public code.
    pub fn public_code(&self) -> Option<PublicCode> {
        match self.code()? {
            BodyCode::Public(code) => Some(code),
            BodyCode::DataPlane(_) => None,
        }
    }

    /// The HTTP status the server answered, where it answered one.
    pub fn status(&self) -> Option<u16> {
        match self {
            Error::Api { status, .. } | Error::UnexpectedAnswer { status, .. } => Some(*status),
            Error::CreateAmbiguous { .. } => Some(500),
            _ => None,
        }
    }

    /// The request ID of the server's error body.
    pub fn request_id(&self) -> Option<&str> {
        self.body().map(|body| body.request_id.as_str())
    }

    /// Whether the guest agent refused with `code`.
    pub fn is_agent(&self, code: AgentErrorCode) -> bool {
        matches!(self, Error::Agent { refusal, .. } if refusal.code == code)
    }
}

/// The public answer that stands for a data-plane code.
pub(crate) fn data_plane_public(code: DataPlaneCode) -> PublicCode {
    match code {
        DataPlaneCode::InvalidIngressRequest => PublicCode::InvalidRequest,
        DataPlaneCode::InvalidCapability
        | DataPlaneCode::CapabilityExpired
        | DataPlaneCode::UnsupportedCapabilityVersion => PublicCode::Unauthenticated,
        DataPlaneCode::CapabilityScopeDenied | DataPlaneCode::SdkPortNeedsSdkOrigin => {
            PublicCode::Forbidden
        }
        DataPlaneCode::NotFound => PublicCode::NotFound,
        DataPlaneCode::ExplicitResumeRequired => PublicCode::ExplicitResumeRequired,
        DataPlaneCode::OwnerUnresolved => PublicCode::LifecycleConflict,
        DataPlaneCode::Unsupported => PublicCode::UnsupportedCombination,
        DataPlaneCode::GuestRefused => PublicCode::LifecycleConflict,
        DataPlaneCode::Gone => PublicCode::Gone,
        DataPlaneCode::ConnectionLimit => PublicCode::RateLimited,
        DataPlaneCode::OwnerUnavailable | DataPlaneCode::RouteClosed => {
            PublicCode::OwnerUnavailable
        }
        DataPlaneCode::Restoring => PublicCode::Restoring,
        DataPlaneCode::OutcomeUnknown => PublicCode::OperationOutcomeAmbiguous,
    }
}

fn agent_public(error: &AgentError) -> PublicAnswer {
    let code = match error.code {
        AgentErrorCode::InvalidRequest => PublicCode::InvalidRequest,
        AgentErrorCode::NotFound => PublicCode::NotFound,
        AgentErrorCode::Conflict => PublicCode::LifecycleConflict,
        AgentErrorCode::PermissionDenied => PublicCode::Forbidden,
        AgentErrorCode::ResourceExhausted => PublicCode::CapacityUnavailable,
        AgentErrorCode::Unsupported => PublicCode::UnsupportedCombination,
        AgentErrorCode::Indeterminate => PublicCode::OperationOutcomeAmbiguous,
        AgentErrorCode::Internal => PublicCode::Internal,
    };
    PublicAnswer {
        retryable: error.retryable,
        ..code.answer()
    }
}

/// A failure of the path to the server: retryable, as a dependency's passing fault is.
fn passing_fault() -> StatusCode {
    StatusCode::Public(PublicAnswer::DEPENDENCY_AWAY)
}

impl ErrorExt for Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Error::Api { status, body, .. } => {
                let code = match body.code {
                    BodyCode::Public(code) => code,
                    BodyCode::DataPlane(code) => data_plane_public(code),
                };
                StatusCode::Public(PublicAnswer {
                    code,
                    status: HttpStatus(*status),
                    retryable: body.retryable,
                })
            }
            Error::CreateAmbiguous { .. } => {
                StatusCode::Public(PublicCode::CreateOutcomeAmbiguous.answer())
            }
            Error::UnexpectedAnswer { status, .. } => StatusCode::Public(PublicAnswer {
                code: PublicCode::Internal,
                status: HttpStatus(*status),
                retryable: matches!(status, 502..=504),
            }),
            Error::Transport { .. }
            | Error::Connect { .. }
            | Error::Dial { .. }
            | Error::ReadBody { .. }
            | Error::Timeout { .. }
            | Error::ConnectionClosed { .. }
            | Error::ConnectTimedOut { .. }
            | Error::Io { .. } => passing_fault(),
            Error::RequestTimedOut { .. } => {
                StatusCode::Public(PublicCode::OperationOutcomeAmbiguous.answer())
            }
            Error::InputEnded { .. }
            | Error::InputRefused { .. }
            | Error::Detached { .. }
            | Error::OutputLost { .. }
            | Error::SandboxPaused { .. } => {
                StatusCode::Public(PublicCode::LifecycleConflict.answer())
            }
            Error::Decode { .. } | Error::Encode { .. } | Error::Tls { .. } => {
                StatusCode::Public(PublicCode::Internal.answer())
            }
            Error::Protocol { .. } => StatusCode::Public(PublicCode::Internal.answer()),
            Error::InvalidArgument { .. } | Error::InvalidEndpoint { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            Error::Agent { refusal, .. } => StatusCode::Public(agent_public(refusal)),
            Error::Wire { source, .. } => source.status_code(),
            Error::Desktop { source, .. } => source.status_code(),
            Error::Helper { exit, .. } => match exit {
                Some(exit) if exit.is_retryable() => passing_fault(),
                Some(_) => StatusCode::Public(PublicCode::LifecycleConflict.answer()),
                None => StatusCode::Public(PublicCode::UnsupportedCombination.answer()),
            },
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            Error::Api { retry_after, .. } => *retry_after,
            _ => None,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
