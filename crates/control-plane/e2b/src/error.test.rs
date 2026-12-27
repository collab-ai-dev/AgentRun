use std::time::Duration;

use agentrun_error::{
    BoxError, Condition, ErrorExt, InternalCode, OperationKind, PublicCode, StatusCode,
};
use agentrun_identity::SandboxId;
use snafu::IntoError;

use super::{E2bAnswer, FacadeError, NativeError};

fn native(error: NativeError, kind: OperationKind) -> E2bAnswer {
    FacadeError::native("op", kind, error).answer()
}

#[test]
fn a_native_refusal_answers_its_matrix_status_and_message() {
    let answer = native(
        NativeError::code(PublicCode::NotFound, "no such template"),
        OperationKind::Other,
    );
    assert_eq!(
        answer,
        E2bAnswer {
            status: 404,
            error_code: "not_found",
            message: "no such template".to_owned(),
            retry_after_secs: None,
            should_retry: false,
        }
    );
}

/// What a native answer says of a second try, the SDK is told, whatever the status makes it guess.
#[test]
fn a_native_answer_says_itself_whether_it_may_be_sent_again() {
    for kind in [OperationKind::Create, OperationKind::Other] {
        for code in PublicCode::ALL {
            let answers = code
                .conditions()
                .iter()
                .map(|condition| code.answer_when(*condition))
                .chain([code.answer()]);
            for answer in answers {
                let told = native(NativeError::refused(answer, "x"), kind);
                assert_eq!(told.should_retry, answer.retryable, "{code}");
            }
        }
    }
    // The outcome is not known: a second create could leave a second sandbox.
    for code in [
        PublicCode::CreateOutcomeAmbiguous,
        PublicCode::OperationOutcomeAmbiguous,
    ] {
        assert!(!native(NativeError::code(code, "x"), OperationKind::Create).should_retry);
    }
}

#[test]
fn retry_after_is_sent_on_429_and_503_only_and_rounds_up() {
    let answer = native(
        NativeError::code(PublicCode::RateLimited, "slow down")
            .with_retry_after(Duration::from_millis(2_100)),
        OperationKind::Other,
    );
    assert_eq!((answer.status, answer.retry_after_secs), (429, Some(3)));
    let answer = native(
        NativeError::code(PublicCode::OwnerUnavailable, "away"),
        OperationKind::Other,
    );
    assert_eq!((answer.status, answer.retry_after_secs), (503, Some(1)));
    let answer = native(
        NativeError::code(PublicCode::OwnerUnavailable, "away")
            .with_retry_after(Duration::from_millis(1)),
        OperationKind::Other,
    );
    assert_eq!(answer.retry_after_secs, Some(1));
    // A defect is not worth asking again.
    let answer = native(
        NativeError::code(PublicCode::Internal, "x").with_retry_after(Duration::from_secs(5)),
        OperationKind::Other,
    );
    assert_eq!((answer.status, answer.retry_after_secs), (500, None));
}

#[test]
fn a_failed_create_names_every_attempt_it_may_have_left() {
    let ids = vec![
        SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0001").unwrap(),
        SandboxId::parse("ar1-tenant01-0000000000000000000000002-node0002").unwrap(),
    ];
    let answer = native(
        NativeError::code(PublicCode::CreateOutcomeAmbiguous, "an attempt is unknown")
            .with_sandbox_ids(ids),
        OperationKind::Create,
    );
    assert_eq!(answer.status, 500);
    assert!(answer.message.starts_with("an attempt is unknown; "));
    assert!(
        answer
            .message
            .contains("ar1-tenant01-0000000000000000000000001-node0001")
    );
    assert!(
        answer
            .message
            .contains("ar1-tenant01-0000000000000000000000002-node0002")
    );
}

#[test]
fn an_error_of_the_model_answers_by_its_status_code() {
    // A fault of a host that is known to pass, on a create and elsewhere.
    let fault = || NativeError::failed(BoxError::new(StoreSnafu.build()));
    assert_eq!(native(fault(), OperationKind::Create).status, 503);
    assert_eq!(native(fault(), OperationKind::Other).status, 503);
    // An internal code that never reaches a client answers `internal`.
    let hidden = NativeError::failed(BoxError::new(NoWarmSnafu.build()));
    assert_eq!(native(hidden, OperationKind::Other).status, 500);
}

#[test]
fn native_error_accessors() {
    let error = NativeError::code(PublicCode::Gone, "ended");
    assert_eq!(error.answer(OperationKind::Other).code, PublicCode::Gone);
    assert_eq!(error.message(), "ended");
    assert!(error.sandbox_ids().is_empty());
    assert_eq!(error.retry_after(), None);
    let failed = NativeError::failed(BoxError::new(StoreSnafu.build()));
    assert_eq!(failed.message(), "the store refused the write");
    assert!(failed.with_sandbox_ids(Vec::new()).sandbox_ids().is_empty());
}

#[test]
fn each_facade_error_has_its_status_and_says_whether_it_may_be_sent_again() {
    let id = || SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0001").unwrap();
    let away = || NativeError::code(PublicCode::OwnerUnavailable, "away");
    let refused = || NativeError::code(PublicCode::LifecycleConflict, "the hook said no");
    let moving = || {
        NativeError::code_when(
            PublicCode::LifecycleConflict,
            Condition::TransientState,
            "it moves",
        )
        .with_retry_after(Duration::from_secs(2))
    };
    let archive = |retryable, retry_after| {
        super::ArchiveFailedSnafu {
            id: "x",
            message: "m",
            retryable,
            retry_after,
        }
        .build()
    };
    let not_served = super::NotServedSnafu {
        method: "GET",
        path: "/sandboxes",
    };
    let transition = super::StillTransitioningSnafu {
        id: "x",
        what: "pausing",
        waited_secs: 50u64,
    };
    let limited = super::RateLimitedSnafu {
        retry_after_secs: 7u64,
    };
    #[rustfmt::skip]
    let rows: Vec<(FacadeError, u16, Option<u64>, bool)> = vec![
        (super::InvalidSnafu { reason: "x" }.build(), 400, None, false),
        (super::FieldNotServedSnafu { field: "mcp" }.build(), 400, None, false),
        (super::UnknownFieldSnafu { field: "x" }.build(), 400, None, false),
        (super::NoEnvdSnafu { template: "t/a@1" }.build(), 400, None, false),
        (super::NoReleaseSnafu { template: "t/a@1" }.build(), 400, None, false),
        (super::RunsNoEnvdSnafu { id: "x" }.build(), 400, None, false),
        (super::TooLargeSnafu { limit: 65_536usize }.build(), 413, None, false),
        (super::UnauthenticatedSnafu { reason: "none" }.build(), 401, None, false),
        (super::SandboxNotFoundSnafu { id: "x" }.build(), 404, None, false),
        (super::SandboxPausedSnafu { id: "x" }.build(), 404, None, false),
        (not_served.build(), 501, None, false),
        (limited.build(), 429, Some(7), true),
        (transition.build(), 503, Some(15), true),
        (super::UnknownReleaseSnafu { id: "x" }.build(), 503, Some(1), true),
        (super::NoDaemonFiguresSnafu { id: "x" }.build(), 503, Some(1), true),
        (super::LeftBehindSnafu { id: id() }.into_error(away()), 500, None, false),
        (super::PauseRefusedSnafu { id: id() }.into_error(refused()), 503, Some(1), false),
        (super::PauseRefusedSnafu { id: id() }.into_error(moving()), 503, Some(2), true),
        (archive(true, Some(Duration::from_secs(4))), 503, Some(4), true),
        (archive(false, None), 500, None, false),
    ];
    for (error, status, retry, should_retry) in rows {
        let answer = error.answer();
        assert_eq!(answer.status, status, "{error}");
        assert_eq!(answer.retry_after_secs, retry, "{error}");
        assert_eq!(answer.should_retry, should_retry, "{error}");
        assert_eq!(answer.message, error.to_string());
    }
    let not_served = super::NotServedSnafu {
        method: "POST",
        path: "/sandboxes/x/resume",
    }
    .build();
    assert_eq!(
        not_served.answer().message,
        "POST /sandboxes/x/resume is not served by this deployment"
    );
}

#[test]
fn facade_errors_carry_public_codes() {
    let code = |error: FacadeError| match error.status_code() {
        StatusCode::Public(answer) => answer.code,
        StatusCode::Internal(code) => panic!("internal code {code:?}"),
    };
    assert_eq!(
        code(super::SandboxNotFoundSnafu { id: "x" }.build()),
        PublicCode::NotFound
    );
    assert_eq!(
        code(super::UnauthenticatedSnafu { reason: "r" }.build()),
        PublicCode::Unauthenticated
    );
    assert_eq!(
        code(
            super::RateLimitedSnafu {
                retry_after_secs: 1u64
            }
            .build()
        ),
        PublicCode::RateLimited
    );
    let wrapped = FacadeError::native(
        "op",
        OperationKind::Other,
        NativeError::code(PublicCode::Forbidden, "revoked"),
    );
    assert_eq!(code(wrapped), PublicCode::Forbidden);
    let error = super::RateLimitedSnafu {
        retry_after_secs: 3u64,
    }
    .build();
    assert_eq!(error.retry_after(), Some(Duration::from_secs(3)));
}

/// Programs read the word: it stays as it is, and is none that an SDK gives a meaning of its own.
#[test]
fn every_error_says_its_cause_in_one_word() {
    for kind in [OperationKind::Create, OperationKind::Other] {
        for code in PublicCode::ALL {
            let word = native(NativeError::code(*code, "x"), kind).error_code;
            let expected = match code {
                PublicCode::CapacityUnavailable => "sandbox_capacity_unavailable",
                PublicCode::Internal => "internal_server_error",
                code => code.as_str(),
            };
            assert_eq!(word, expected);
        }
    }
    let errors = [
        (
            super::InvalidSnafu { reason: "r" }.build(),
            "invalid_request",
        ),
        (
            super::FieldNotServedSnafu { field: "mcp" }.build(),
            "field_not_served",
        ),
        (
            super::NoEnvdSnafu { template: "t" }.build(),
            "template_without_envd",
        ),
        (
            super::RunsNoEnvdSnafu { id: "x" }.build(),
            "sandbox_without_envd",
        ),
        (
            super::UnauthenticatedSnafu { reason: "r" }.build(),
            "unauthenticated",
        ),
        (super::SandboxNotFoundSnafu { id: "x" }.build(), "not_found"),
        (
            super::SandboxPausedSnafu { id: "x" }.build(),
            "sandbox_paused",
        ),
        (
            super::RateLimitedSnafu {
                retry_after_secs: 1u64,
            }
            .build(),
            "rate_limited",
        ),
        (
            super::KeysTakenSnafu { running: 1usize }.build(),
            "rate_limited",
        ),
        (
            super::KeyMismatchSnafu { key: "k" }.build(),
            "idempotency_request_mismatch",
        ),
        (
            super::KeyInProgressSnafu {
                key: "k",
                waited_secs: 50u64,
            }
            .build(),
            "idempotency_in_progress",
        ),
        (
            super::KeyOutcomeUnknownSnafu {
                key: "k",
                message: "m",
            }
            .build(),
            "idempotency_outcome_unknown",
        ),
    ];
    for (error, word) in errors {
        assert_eq!(error.answer().error_code, word, "{error}");
        assert_ne!(word, "sandbox_snapshot_guest_agent_unresponsive");
    }
}

#[test]
fn debug_prints_the_virtual_stack() {
    let error = FacadeError::native(
        "kill",
        OperationKind::Other,
        NativeError::code(PublicCode::Gone, "ended"),
    );
    let text = format!("{error:?}");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines[0].starts_with("0: kill failed, at "), "{text}");
    assert!(lines[1].starts_with("1: ended, at "), "{text}");
}

/// A host fault with a known outcome, as a node reports it.
#[agentrun_error::stack_trace_debug]
#[derive(snafu::Snafu)]
enum InternalFault {
    #[snafu(display("the store refused the write"))]
    Store {
        #[snafu(implicit)]
        location: snafu::Location,
    },
}

impl ErrorExt for InternalFault {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(InternalCode::StoreFailed)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// An internal code that never reaches a client.
#[agentrun_error::stack_trace_debug]
#[derive(snafu::Snafu)]
enum NeverPublic {
    #[snafu(display("no warm stock"))]
    NoWarm {
        #[snafu(implicit)]
        location: snafu::Location,
    },
}

impl ErrorExt for NeverPublic {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(InternalCode::NoWarm)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
