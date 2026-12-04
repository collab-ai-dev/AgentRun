//! Helpers the unit tests share.

use agentrun_error::{ErrorExt, PublicCode, StatusCode};

use crate::error::Result;

/// The public code a refused result answers with.
pub(crate) fn code<T: std::fmt::Debug>(result: Result<T>) -> PublicCode {
    match result.unwrap_err().status_code() {
        StatusCode::Public(answer) => answer.code,
        StatusCode::Internal(code) => panic!("an internal code {code} where a public one was due"),
    }
}

/// Whether a result is refused as `invalid_request`.
pub(crate) fn is_invalid<T: std::fmt::Debug>(result: Result<T>) -> bool {
    code(result) == PublicCode::InvalidRequest
}

/// Whether a result is refused as `unsupported_combination`.
pub(crate) fn is_unsupported<T: std::fmt::Debug>(result: Result<T>) -> bool {
    code(result) == PublicCode::UnsupportedCombination
}
