//! The command line's error.

use std::any::Any;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};

/// Why a command failed.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum CliError {
    /// A call of the API or of the data plane failed.
    #[snafu(display("{source}"))]
    Sdk {
        source: agentrun_sdk::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A policy document is not valid.
    #[snafu(display("the policy document is not valid: {source}"))]
    Policy {
        source: agentrun_network_policy::PolicyError,
        #[snafu(implicit)]
        location: Location,
    },

    /// A local file could not be read.
    #[snafu(display("cannot read {path}"))]
    ReadFile {
        path: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A local file could not be written.
    #[snafu(display("cannot write {path}"))]
    WriteFile {
        path: String,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// A local file is not the JSON the command needs.
    #[snafu(display("{path} is not a valid {what}"))]
    ParseFile {
        path: String,
        what: &'static str,
        #[snafu(source)]
        error: serde_json::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The options do not make a request.
    #[snafu(display("{message}"))]
    Usage {
        message: String,
        #[snafu(implicit)]
        location: Location,
    },

    /// The tunnel's loopback port could not be opened.
    #[snafu(display("cannot listen on {address}"))]
    Tunnel {
        address: std::net::SocketAddr,
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The terminal could not be set up.
    #[snafu(display("cannot set up the terminal"))]
    Terminal {
        #[snafu(source)]
        error: std::io::Error,
        #[snafu(implicit)]
        location: Location,
    },

    /// The logs could not be set up.
    #[snafu(display("cannot set up the logs"))]
    Logs {
        source: agentrun_telemetry::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for CliError {
    fn status_code(&self) -> StatusCode {
        match self {
            CliError::Sdk { source, .. } => source.status_code(),
            CliError::Policy { source, .. } => source.status_code(),
            CliError::Logs { source, .. } => source.status_code(),
            CliError::Usage { .. } | CliError::ParseFile { .. } => {
                StatusCode::Public(PublicCode::InvalidRequest.answer())
            }
            CliError::ReadFile { .. }
            | CliError::WriteFile { .. }
            | CliError::Tunnel { .. }
            | CliError::Terminal { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn retry_after(&self) -> Option<std::time::Duration> {
        match self {
            CliError::Sdk { source, .. } => source.retry_after(),
            _ => None,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl From<agentrun_sdk::Error> for CliError {
    #[track_caller]
    fn from(source: agentrun_sdk::Error) -> Self {
        snafu::IntoError::into_error(SdkSnafu, source)
    }
}

/// The exit status of a failed command: 2 for options the server or the client refused as
/// invalid, 75 (temporary failure) for a failure worth trying again, 1 otherwise.
pub fn exit_status(error: &CliError) -> u8 {
    let invalid = matches!(
        error.status_code(),
        StatusCode::Public(answer)
            if matches!(answer.code, PublicCode::InvalidRequest | PublicCode::UnsupportedCombination)
    );
    if invalid {
        return 2;
    }
    if error.is_retryable() {
        return 75;
    }
    1
}

/// The error as JSON, for `--output json`: the report, and the server's answer where it gave
/// one.
pub fn error_json(error: &CliError) -> serde_json::Value {
    let mut value = serde_json::json!({
        "message": report(error),
        "retryable": error.is_retryable(),
    });
    if let CliError::Sdk { source, .. } = error
        && let Some(body) = source.body()
    {
        value["code"] = serde_json::Value::String(body.code.as_str().to_string());
        value["status"] = serde_json::json!(source.status());
        value["request_id"] = serde_json::Value::String(body.request_id.clone());
        if let Some(ids) = &body.sandbox_ids {
            value["sandbox_ids"] = serde_json::json!(ids);
        }
        if let Some(at) = body.replicated_at_ms {
            value["replicated_at_ms"] = serde_json::json!(at);
        }
    }
    serde_json::json!({"error": value})
}

/// The error as the command line reports it: the message of each layer, and the server's code
/// and request ID where it answered.
pub fn report(error: &CliError) -> String {
    let mut text = format!("error: {error}");
    let mut cause = std::error::Error::source(error);
    while let Some(inner) = cause {
        let line = inner.to_string();
        if !text.contains(&line) {
            text.push_str(&format!(": {line}"));
        }
        cause = inner.source();
    }
    if let CliError::Sdk { source, .. } = error {
        if let Some(id) = source.request_id() {
            text.push_str(&format!(" (request {id})"));
        }
        if let agentrun_sdk::Error::CreateAmbiguous { remaining, .. } = source
            && !remaining.is_empty()
        {
            text.push_str(&format!(
                "\nthese attempts may exist and were not deleted: {}",
                remaining.join(", ")
            ));
        }
    }
    text
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
