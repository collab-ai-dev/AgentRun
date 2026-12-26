use super::*;

fn api_error(status: u16, code: &str, retryable: bool) -> CliError {
    let body = serde_json::json!({
        "code": code, "message": "the server's words", "retryable": retryable,
        "request_id": "0190a5b2c3d47e8f9a0b1c2d3e4f5a6b", "sandbox_ids": ["ar1-x"],
        "replicated_at_ms": 1_700_000_000_000_u64
    });
    let body: agentrun_sdk::ErrorBody = serde_json::from_value(body).unwrap();
    agentrun_sdk::Error::Api {
        status,
        body: Box::new(body),
        retry_after: None,
        location: snafu::location!(),
    }
    .into()
}

#[test]
fn an_api_error_reports_its_code_and_request() {
    let error = api_error(404, "not_found", false);
    let text = report(&error);
    assert_eq!(
        text,
        "error: 404 not_found: the server's words (request 0190a5b2c3d47e8f9a0b1c2d3e4f5a6b)"
    );
    assert_eq!(exit_status(&error), 1);
    let value = error_json(&error);
    assert_eq!(value["error"]["code"], "not_found");
    assert_eq!(value["error"]["status"], 404);
    assert_eq!(value["error"]["retryable"], false);
    assert_eq!(
        value["error"]["request_id"],
        "0190a5b2c3d47e8f9a0b1c2d3e4f5a6b"
    );
    assert_eq!(value["error"]["sandbox_ids"], serde_json::json!(["ar1-x"]));
    assert_eq!(value["error"]["replicated_at_ms"], 1_700_000_000_000_u64);
}

#[test]
fn exit_statuses_tell_invalid_from_passing_from_final() {
    assert_eq!(exit_status(&api_error(400, "invalid_request", false)), 2);
    assert_eq!(
        exit_status(&api_error(400, "unsupported_combination", false)),
        2
    );
    assert_eq!(
        exit_status(&api_error(503, "capacity_unavailable", true)),
        75
    );
    assert_eq!(exit_status(&api_error(409, "lifecycle_conflict", false)), 1);
    let usage = UsageSnafu {
        message: "no endpoint",
    }
    .build();
    assert_eq!(exit_status(&usage), 2);
    assert_eq!(report(&usage), "error: no endpoint");
    let policy = agentrun_network_policy::PolicyDocument::from_json(b"{}").unwrap_err();
    let error: CliError = snafu::IntoError::into_error(PolicySnafu, policy);
    assert_eq!(exit_status(&error), 2);
    assert!(report(&error).starts_with("error: the policy document is not valid"));
}

#[test]
fn a_local_failure_reports_its_cause() {
    let error = snafu::IntoError::into_error(
        ReadFileSnafu {
            path: "token.txt".to_string(),
        },
        std::io::Error::new(std::io::ErrorKind::NotFound, "no such file"),
    );
    assert_eq!(report(&error), "error: cannot read token.txt: no such file");
    assert_eq!(exit_status(&error), 1);
    let value = error_json(&error);
    assert!(value["error"].get("code").is_none());
    let debug = format!("{error:?}");
    assert!(
        debug.starts_with("0: cannot read token.txt, at "),
        "{debug}"
    );
}

#[test]
fn an_ambiguous_create_names_what_it_left() {
    let body: agentrun_sdk::ErrorBody = serde_json::from_value(serde_json::json!({
        "code": "create_outcome_ambiguous", "message": "unknown", "retryable": false,
        "request_id": "r"
    }))
    .unwrap();
    let error: CliError = agentrun_sdk::Error::CreateAmbiguous {
        body: Box::new(body),
        deleted: vec!["a".to_string()],
        remaining: vec!["b".to_string()],
        location: snafu::location!(),
    }
    .into();
    let text = report(&error);
    assert!(
        text.ends_with("these attempts may exist and were not deleted: b"),
        "{text}"
    );
}
