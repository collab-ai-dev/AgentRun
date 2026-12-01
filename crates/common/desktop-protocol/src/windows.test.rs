use super::*;

const GRANT: &str = "0123456789abcdef0123456789abcdef";

fn pin() -> String {
    "ab".repeat(32)
}

#[test]
fn every_desktop_request_round_trips() {
    let password = format!("Aa1!{}", "01".repeat(32));
    for json in [
        format!(
            r#"{{"operation":"open","grant":{{"sandbox_id":"sbx","grant_id":"{GRANT}","password":"{password}"}}}}"#
        ),
        format!(r#"{{"operation":"inspect","grant_id":"{GRANT}"}}"#),
        format!(r#"{{"operation":"close","grant_id":"{GRANT}"}}"#),
        r#"{"operation":"fork","sandbox_id":"child"}"#.to_string(),
    ] {
        let request: DesktopRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&request).unwrap(), json);
    }
}

#[test]
fn a_request_names_its_grant() {
    let inspect: DesktopRequest = serde_json::from_str(&format!(
        r#"{{"operation":"inspect","grant_id":"{GRANT}"}}"#
    ))
    .unwrap();
    assert_eq!(inspect.grant_id().unwrap().as_str(), GRANT);
    let fork = DesktopRequest::Fork {
        sandbox_id: "child".to_string(),
    };
    assert!(fork.grant_id().is_none());
}

#[test]
fn desktop_requests_refuse_unknown_operations_and_fields() {
    for json in [
        r#"{"operation":"reboot"}"#.to_string(),
        format!(r#"{{"operation":"close","grant_id":"{GRANT}","force":true}}"#),
        r#"{"operation":"close","grant_id":"not-a-grant"}"#.to_string(),
        r#"{"operation":"fork"}"#.to_string(),
        r#"{"grant_id":"x"}"#.to_string(),
    ] {
        assert!(
            serde_json::from_str::<DesktopRequest>(&json).is_err(),
            "{json}"
        );
    }
}

#[test]
fn a_descriptor_round_trips_with_and_without_a_certificate() {
    let ready = format!(
        r#"{{"grant_id":"{GRANT}","username":"agentrun-desktop","state":"ready","port":3389,"certificate_sha256":"{}"}}"#,
        pin()
    );
    let descriptor: CertificateDescriptor = serde_json::from_str(&ready).unwrap();
    assert_eq!(descriptor.state, DesktopState::Ready);
    assert_eq!(descriptor.port.get(), 3389);
    assert_eq!(serde_json::to_string(&descriptor).unwrap(), ready);

    let closed = format!(
        r#"{{"grant_id":"{GRANT}","username":"u","state":"closed","port":3389,"certificate_sha256":null}}"#
    );
    let descriptor: CertificateDescriptor = serde_json::from_str(&closed).unwrap();
    assert!(descriptor.certificate_sha256.is_none());
    assert_eq!(serde_json::to_string(&descriptor).unwrap(), closed);
}

#[test]
fn a_descriptor_refuses_what_its_schema_refuses() {
    for json in [
        // The certificate is required, even when null.
        format!(r#"{{"grant_id":"{GRANT}","username":"u","state":"ready","port":3389}}"#),
        format!(
            r#"{{"grant_id":"{GRANT}","username":"u","state":"ready","port":0,"certificate_sha256":null}}"#
        ),
        format!(
            r#"{{"grant_id":"{GRANT}","username":"u","state":"ready","port":65536,"certificate_sha256":null}}"#
        ),
        format!(
            r#"{{"grant_id":"{GRANT}","username":"u","state":"opening","port":3389,"certificate_sha256":null}}"#
        ),
        format!(
            r#"{{"grant_id":"{GRANT}","username":"u","state":"ready","port":3389,"certificate_sha256":"AB"}}"#
        ),
        format!(
            r#"{{"grant_id":"{GRANT}","username":"u","state":"ready","port":3389,"certificate_sha256":null,"x":1}}"#
        ),
    ] {
        assert!(
            serde_json::from_str::<CertificateDescriptor>(&json).is_err(),
            "{json}"
        );
    }
}

#[test]
fn diagnostics_round_trip_within_the_answer_bound() {
    let json = r#"{"version":1,"collected_utc":"2026-12-01T00:00:00Z","sections":[{"name":"terminal_service","output":"ok","error":null,"truncated":false},{"name":"login","output":"","error":"access denied","truncated":true}]}"#;
    let diagnostics = WindowsDiagnostics::decode(json.as_bytes()).unwrap();
    assert_eq!(diagnostics.sections.len(), 2);
    assert_eq!(diagnostics.encode().unwrap(), json.as_bytes());

    let missing_error = r#"{"version":1,"collected_utc":"t","sections":[{"name":"n","output":"","truncated":false}]}"#;
    assert!(WindowsDiagnostics::decode(missing_error.as_bytes()).is_err());

    let huge = format!(
        r#"{{"version":1,"collected_utc":"t","sections":[{{"name":"n","output":"{}","error":null,"truncated":false}}]}}"#,
        "x".repeat(MAX_HELPER_ANSWER_BYTES)
    );
    assert!(WindowsDiagnostics::decode(huge.as_bytes()).is_err());
}
