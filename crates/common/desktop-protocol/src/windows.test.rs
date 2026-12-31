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
    let whole = diagnostics();
    let json = whole.encode().unwrap();
    assert_eq!(WindowsDiagnostics::decode(&json).unwrap(), whole);
    let refused = |change: &dyn Fn(&mut WindowsDiagnostics)| {
        let mut other = diagnostics();
        change(&mut other);
        let json = serde_json::to_vec(&other).unwrap();
        other.encode().is_err() && WindowsDiagnostics::decode(&json).is_err()
    };
    assert!(!refused(&|found| {
        found.sections[0].output = "ü".repeat(MAX_SECTION_OUTPUT_CHARS);
        found.sections[7].error = Some("ü".repeat(MAX_SECTION_ERROR_CHARS));
    }));
    assert!(refused(&|found| found.version = 2));
    assert!(refused(&|found| found.sections.swap(0, 1)));
    assert!(refused(&|found| found.sections.truncate(11)));
    assert!(refused(
        &|found| found.sections[0].output = "x".repeat(MAX_SECTION_OUTPUT_CHARS + 1)
    ));
    assert!(refused(&|found| {
        found.sections[7].error = Some("x".repeat(MAX_SECTION_ERROR_CHARS + 1));
    }));

    let text = String::from_utf8(json).unwrap();
    let missing_error = text.replacen(r#""error":null,"#, "", 1);
    assert!(WindowsDiagnostics::decode(missing_error.as_bytes()).is_err());
    let huge = format!("{}{text}", " ".repeat(MAX_HELPER_ANSWER_BYTES));
    assert!(WindowsDiagnostics::decode(huge.as_bytes()).is_err());
}

fn diagnostics() -> WindowsDiagnostics {
    let section = |name: &str| WindowsDiagnosticSection {
        name: name.to_string(),
        output: "ok".to_string(),
        error: None,
        truncated: false,
    };
    WindowsDiagnostics {
        version: WindowsDiagnostics::VERSION,
        collected_utc: "2026-12-01T00:00:00Z".to_string(),
        sections: WINDOWS_DIAGNOSTIC_SECTIONS.map(section).to_vec(),
    }
}

#[test]
fn the_probes_name_every_section_and_reach_powershell_as_one_block() {
    let input = String::from_utf8(WindowsDiagnostics::input()).unwrap();
    // It reads its input line by line: only the block's end and an empty line run it.
    assert!(input.starts_with("& {\n"), "{input}");
    assert!(input.ends_with("\n}\n\n"), "{input}");
    let mut rest = input.as_str();
    for name in WINDOWS_DIAGNOSTIC_SECTIONS {
        let at = rest.find(&format!("'{name}'")).expect(name);
        rest = &rest[at..];
    }
    assert_eq!(input.matches("\n    'Microsoft-Windows-").count(), 5);
    assert_eq!(input.matches("\nSection '").count(), 5);
    for bound in [MAX_SECTION_OUTPUT_CHARS, MAX_SECTION_ERROR_CHARS] {
        assert!(input.contains(&format!("Substring(0, {bound})")), "{bound}");
    }
    assert!(input.is_ascii());
}
