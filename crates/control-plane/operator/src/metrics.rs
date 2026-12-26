//! The operator's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_api::models::ErrorCode;
use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet};

use crate::api::ApiError;

/// A resource the operator reconciles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "resource")]
pub enum Kind {
    Sandbox,
    Batch,
}

/// How a reconcile ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum PassResult {
    /// The resource is as asked, and is looked at again at the slow rate.
    Settled,
    /// Something changes.
    Changing,
    /// Something was refused, by the API or by a rule of the operator.
    Refused,
    /// What the resource has could not be learned: nothing was made and nothing ended for it.
    Unknown,
    /// The resource is gone, or its sandbox is.
    Ended,
    /// A write to Kubernetes failed.
    Failed,
}

/// The labels of a reconcile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct PassLabels {
    pub resource: Kind,
    pub result: PassResult,
}

/// A route of the public API.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "route")]
pub enum Route {
    Create,
    List,
    Get,
    Pause,
    Resume,
    Kill,
}

/// What the public API answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "code")]
pub enum AnswerCode {
    Ok,
    InvalidRequest,
    Unauthenticated,
    Forbidden,
    /// `not_found` and `gone`.
    Absent,
    /// A conflict with the sandbox's state or with an earlier request.
    Conflict,
    SandboxNotReady,
    QuotaExceeded,
    RateLimited,
    CapacityUnavailable,
    OwnerUnavailable,
    /// The outcome of the call is not known to the API.
    Ambiguous,
    /// Any other code, and an answer without one.
    Other,
    /// No answer, or one that does not read.
    NoAnswer,
}

impl AnswerCode {
    /// The label of a call's result.
    pub fn of<T>(result: &Result<T, ApiError>) -> Self {
        let code = match result {
            Ok(_) => return AnswerCode::Ok,
            Err(ApiError::Transport(_) | ApiError::Incomplete { .. }) => {
                return AnswerCode::NoAnswer;
            }
            Err(ApiError::Refused { code, .. }) => *code,
        };
        match code {
            Some(ErrorCode::InvalidRequest | ErrorCode::UnsupportedCombination) => {
                AnswerCode::InvalidRequest
            }
            Some(ErrorCode::Unauthenticated) => AnswerCode::Unauthenticated,
            Some(ErrorCode::Forbidden) => AnswerCode::Forbidden,
            Some(ErrorCode::NotFound | ErrorCode::Gone) => AnswerCode::Absent,
            Some(
                ErrorCode::LifecycleConflict
                | ErrorCode::IdempotencyConflict
                | ErrorCode::OperationSuperseded
                | ErrorCode::ExplicitResumeRequired,
            ) => AnswerCode::Conflict,
            Some(ErrorCode::SandboxNotReady) => AnswerCode::SandboxNotReady,
            Some(ErrorCode::QuotaExceeded) => AnswerCode::QuotaExceeded,
            Some(ErrorCode::RateLimited) => AnswerCode::RateLimited,
            Some(ErrorCode::CapacityUnavailable) => AnswerCode::CapacityUnavailable,
            Some(ErrorCode::OwnerUnavailable | ErrorCode::Restoring) => {
                AnswerCode::OwnerUnavailable
            }
            Some(ErrorCode::CreateOutcomeAmbiguous | ErrorCode::OperationOutcomeAmbiguous) => {
                AnswerCode::Ambiguous
            }
            _ => AnswerCode::Other,
        }
    }
}

/// The labels of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct CallLabels {
    pub route: Route,
    pub code: AnswerCode,
}

/// The `Ready` condition of a resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "ready")]
pub enum ReadyLabel {
    True,
    False,
    Unknown,
    /// The resource has no condition yet.
    Unset,
}

/// The labels of the resources that are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct ResourceLabels {
    pub resource: Kind,
    pub ready: ReadyLabel,
}

/// The edges of a call's duration, in seconds: a read takes milliseconds, a create a guest's start.
const CALL_EDGES: [f64; 10] = [0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 10.0, 30.0, 120.0];

/// The operator's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_operator_")]
pub struct OperatorMetrics {
    /// Reconciles, by what they reconciled and how they ended.
    pub reconciles_total: Counter<PassLabels, { PassLabels::CARDINALITY }>,
    /// Calls to the public API, by route and answer.
    pub api_calls_total: Counter<CallLabels, { CallLabels::CARDINALITY }>,
    /// How long they took.
    #[metric(buckets = CALL_EDGES)]
    pub api_call_seconds: Histogram<10, Route, { Route::CARDINALITY }>,
    /// The resources in the operator's namespace, by their `Ready` condition.
    pub resources: Gauge<ResourceLabels, { ResourceLabels::CARDINALITY }>,
    /// Sandboxes ended because their resource holds more than it asks for.
    pub duplicates_removed_total: Counter,
    /// The token and the certificate authority, read again: 1 where the last reading was taken, 0
    /// where the files were refused and the old ones stay in use.
    pub secrets_current: Gauge,
}

impl std::fmt::Debug for OperatorMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OperatorMetrics")
    }
}

/// The process's operator families.
pub static METRICS: OperatorMetrics = OperatorMetrics::new();
