use agentrun_error::{ErrorExt, HttpStatus};
use snafu::IntoError;

use super::*;

fn body(code: &str, retryable: bool) -> Box<ErrorBody> {
    Box::new(
        serde_json::from_value(serde_json::json!({
            "code": code,
            "message": "the message",
            "retryable": retryable,
            "request_id": "0190a5b2c3d47e8f9a0b1c2d3e4f5a6b",
        }))
        .unwrap(),
    )
}

#[test]
fn an_api_error_keeps_its_code_status_and_retryability() {
    let error = ApiSnafu {
        status: 503u16,
        body: body("capacity_unavailable", true),
        retry_after: Some(Duration::from_secs(2)),
    }
    .build();
    assert_eq!(error.to_string(), "503 capacity_unavailable: the message");
    assert_eq!(error.public_code(), Some(PublicCode::CapacityUnavailable));
    assert_eq!(error.status(), Some(503));
    assert_eq!(error.request_id(), Some("0190a5b2c3d47e8f9a0b1c2d3e4f5a6b"));
    assert!(error.is_retryable());
    assert_eq!(error.retry_after(), Some(Duration::from_secs(2)));
    assert_eq!(error.http_status(), HttpStatus(503));
}

#[test]
fn the_body_s_retryability_wins_over_the_code_s_default() {
    // `lifecycle_conflict` is retryable where the state is transient.
    let error = ApiSnafu {
        status: 409u16,
        body: body("lifecycle_conflict", true),
        retry_after: None,
    }
    .build();
    assert!(error.is_retryable());
    let error = ApiSnafu {
        status: 409u16,
        body: body("lifecycle_conflict", false),
        retry_after: None,
    }
    .build();
    assert!(!error.is_retryable());
    assert_eq!(error.http_status(), HttpStatus::CONFLICT);
}

#[test]
fn a_data_plane_code_maps_to_its_nearest_public_code() {
    let error = ApiSnafu {
        status: 401u16,
        body: body("capability_expired", false),
        retry_after: None,
    }
    .build();
    assert_eq!(
        error.code(),
        Some(BodyCode::DataPlane(DataPlaneCode::CapabilityExpired))
    );
    assert_eq!(error.public_code(), None);
    let StatusCode::Public(answer) = error.status_code() else {
        panic!("a public answer");
    };
    assert_eq!(answer.code, PublicCode::Unauthenticated);
    assert_eq!(answer.status, HttpStatus::UNAUTHORIZED);
    for code in DataPlaneCode::ALL {
        let public = data_plane_public(*code);
        assert_eq!(
            public.answer().retryable,
            code.retryable(),
            "{code:?} maps to {public:?}"
        );
    }
}

#[test]
fn an_ambiguous_create_names_its_attempts() {
    let error = CreateAmbiguousSnafu {
        body: body("create_outcome_ambiguous", false),
        deleted: vec!["a".to_string()],
        remaining: vec!["b".to_string()],
    }
    .build();
    assert_eq!(
        error.public_code(),
        Some(PublicCode::CreateOutcomeAmbiguous)
    );
    assert_eq!(error.status(), Some(500));
    assert!(!error.is_retryable());
    assert!(error.to_string().contains("deleted [\"a\"]"), "{error}");
}

#[test]
fn failures_of_the_path_are_retryable_and_local_refusals_are_not() {
    let timeout = TimeoutSnafu {
        timeout: Duration::from_secs(1),
    }
    .build();
    assert!(timeout.is_retryable());
    assert_eq!(timeout.http_status(), HttpStatus::SERVICE_UNAVAILABLE);
    let closed = ConnectionClosedSnafu {
        reason: "gone".to_string(),
    }
    .build();
    assert!(closed.is_retryable());
    let invalid = InvalidArgumentSnafu {
        what: "limit",
        reason: "too big".to_string(),
    }
    .build();
    assert!(!invalid.is_retryable());
    assert_eq!(invalid.http_status(), HttpStatus::BAD_REQUEST);
    assert_eq!(invalid.to_string(), "invalid limit: too big");
    let decode =
        DecodeSnafu { what: "Sandbox" }.into_error(serde_json::from_str::<u8>("x").unwrap_err());
    assert!(!decode.is_retryable());
    assert_eq!(decode.http_status(), HttpStatus::INTERNAL_SERVER_ERROR);
    assert!(decode.body().is_none() && decode.status().is_none());
}

#[test]
fn an_unexpected_answer_is_retryable_only_for_a_gateway_s_unavailability() {
    for (status, retryable) in [
        (502u16, true),
        (503, true),
        (504, true),
        (500, false),
        (418, false),
    ] {
        let error = UnexpectedAnswerSnafu {
            status,
            text: "html".to_string(),
        }
        .build();
        assert_eq!(error.is_retryable(), retryable, "{status}");
        assert_eq!(error.status(), Some(status));
    }
}

#[test]
fn an_agent_refusal_maps_by_its_code_and_keeps_its_retryability() {
    let refusal = |code, retryable| {
        AgentSnafu {
            refusal: AgentError {
                code,
                message: "m".to_string(),
                retryable,
            },
        }
        .build()
    };
    let error = refusal(AgentErrorCode::ResourceExhausted, true);
    assert!(error.is_retryable());
    assert!(error.is_agent(AgentErrorCode::ResourceExhausted));
    assert!(!error.is_agent(AgentErrorCode::NotFound));
    assert_eq!(
        error.to_string(),
        "the agent refused: resource_exhausted: m"
    );
    let error = refusal(AgentErrorCode::Indeterminate, false);
    let StatusCode::Public(answer) = error.status_code() else {
        panic!("a public answer");
    };
    assert_eq!(answer.code, PublicCode::OperationOutcomeAmbiguous);
    assert!(!error.is_retryable());
    let error = refusal(AgentErrorCode::NotFound, false);
    assert_eq!(error.http_status(), HttpStatus::NOT_FOUND);
}

#[test]
fn debug_prints_the_virtual_stack() {
    let error = InvalidArgumentSnafu {
        what: "x",
        reason: "y".to_string(),
    }
    .build();
    let text = format!("{error:?}");
    assert!(text.starts_with("0: invalid x: y, at "), "{text}");
    assert!(text.contains("error.test.rs"), "{text}");
}
