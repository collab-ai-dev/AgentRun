use super::*;
use crate::accessibility::{Application, ElementPath};
use crate::grant::{CertificatePin, DesktopGrant, DesktopPassword, GrantId};

const GRANT: &str = "0123456789abcdef0123456789abcdef";
const OTHER: &str = "ffffffffffffffffffffffffffffffff";

fn descriptor(grant: &str, state: &str, certificate: bool) -> String {
    let certificate = if certificate {
        format!("\"{}\"", "ab".repeat(32))
    } else {
        "null".to_string()
    };
    format!(
        r#"{{"grant_id":"{grant}","username":"u","state":"{state}","port":3389,"certificate_sha256":{certificate}}}"#
    )
}

fn open() -> HelperRequest {
    HelperRequest::Windows(DesktopRequest::Open {
        grant: DesktopGrant {
            sandbox_id: "sbx".to_string(),
            grant_id: GrantId::parse(GRANT).unwrap(),
            password: DesktopPassword::from_entropy([1; 32]),
        },
    })
}

#[test]
fn each_helper_has_its_path_and_name() {
    assert_eq!(Helper::Windows.path(), crate::bounds::WINDOWS_HELPER_PATH);
    assert_eq!(Helper::MacOs.path(), crate::bounds::MACOS_HELPER_PATH);
    assert_eq!(Helper::MacOs.name(), "agentrun-desktop-macos");
    assert_eq!(Helper::Windows.name(), "agentrun-desktop-windows");
    assert_eq!(open().helper(), Helper::Windows);
}

#[test]
fn exit_statuses_say_whether_to_retry() {
    assert_eq!(HelperExit::from_code(0), HelperExit::Answered);
    assert_eq!(HelperExit::from_code(75), HelperExit::Busy);
    assert_eq!(HelperExit::from_code(1), HelperExit::Refused);
    assert_eq!(HelperExit::from_code(9), HelperExit::Other(9));
    for code in [0, 1, 75, 9, -1] {
        assert_eq!(HelperExit::from_code(code).code(), code);
    }
    assert!(HelperExit::Busy.is_retryable());
    assert!(!HelperExit::Refused.is_retryable());
    assert!(!HelperExit::Other(2).is_retryable());
}

#[test]
fn a_request_round_trips_through_its_helper() {
    let request = open();
    let bytes = request.encode().unwrap();
    assert_eq!(
        HelperRequest::decode(Helper::Windows, &bytes).unwrap(),
        request
    );
    // The other helper reads only its own kind.
    assert!(HelperRequest::decode(Helper::MacOs, &bytes).is_err());

    let tree = HelperRequest::MacOs(AccessibilityRequest::Tree {
        application: None,
        depth: 3,
        elements: 10,
    });
    let bytes = tree.encode().unwrap();
    assert_eq!(HelperRequest::decode(Helper::MacOs, &bytes).unwrap(), tree);
    assert!(HelperRequest::decode(Helper::Windows, &bytes).is_err());
}

#[test]
fn a_request_over_8_kib_is_refused_before_it_is_parsed() {
    let value = "x".repeat(MAX_HELPER_REQUEST_BYTES);
    let request = HelperRequest::MacOs(AccessibilityRequest::SetValue {
        element: ElementPath {
            application: 1,
            indexes: vec![],
            role: "AXTextField".to_string(),
        },
        value,
    });
    assert!(request.encode().is_err());
    let json = format!(
        r#"{{"operation":"set_value","element":{{"application":1,"indexes":[],"role":"r"}},"value":"{}"}}"#,
        "x".repeat(MAX_HELPER_REQUEST_BYTES)
    );
    assert!(HelperRequest::decode(Helper::MacOs, json.as_bytes()).is_err());
    let bounded = format!(
        r#"{{"operation":"set_value","element":{{"application":1,"indexes":[],"role":"r"}},"value":"{}"}}"#,
        "x".repeat(MAX_HELPER_REQUEST_BYTES - 128)
    );
    assert!(bounded.len() <= MAX_HELPER_REQUEST_BYTES);
    assert!(HelperRequest::decode(Helper::MacOs, bounded.as_bytes()).is_ok());
}

#[test]
fn an_open_is_answered_with_its_ready_grant_and_certificate() {
    let request = open();
    let answer = request
        .decode_answer(descriptor(GRANT, "ready", true).as_bytes())
        .unwrap();
    let HelperAnswer::Descriptor(found) = &answer else {
        panic!("not a descriptor: {answer:?}");
    };
    assert_eq!(
        found.certificate_sha256,
        Some(CertificatePin::parse(&"ab".repeat(32)).unwrap())
    );
    assert_eq!(
        answer.encode().unwrap(),
        descriptor(GRANT, "ready", true).as_bytes()
    );

    for wrong in [
        descriptor(OTHER, "ready", true),
        descriptor(GRANT, "ready", false),
        descriptor(GRANT, "closed", true),
    ] {
        assert!(request.decode_answer(wrong.as_bytes()).is_err(), "{wrong}");
    }
}

#[test]
fn a_close_is_answered_closed_and_a_fork_with_any_state() {
    let close = HelperRequest::Windows(DesktopRequest::Close {
        grant_id: GrantId::parse(GRANT).unwrap(),
    });
    assert!(
        close
            .decode_answer(descriptor(GRANT, "closed", false).as_bytes())
            .is_ok()
    );
    assert!(
        close
            .decode_answer(descriptor(GRANT, "ready", true).as_bytes())
            .is_err()
    );
    let fork = HelperRequest::Windows(DesktopRequest::Fork {
        sandbox_id: "child".to_string(),
    });
    assert!(
        fork.decode_answer(descriptor(OTHER, "unclaimed", false).as_bytes())
            .is_ok()
    );
}

#[test]
fn an_accessibility_answer_must_fit_its_operation() {
    let press = HelperRequest::MacOs(AccessibilityRequest::Press {
        element: ElementPath {
            application: 1,
            indexes: vec![0],
            role: "AXButton".to_string(),
        },
    });
    assert!(press.decode_answer(br#"{"answer":"done"}"#).is_ok());
    assert!(
        press
            .decode_answer(br#"{"answer":"tree","application":{"pid":1,"name":null},"elements":[],"truncated":false}"#)
            .is_err()
    );
    let answer = HelperAnswer::Accessibility(AccessibilityAnswer::Tree {
        application: Application { pid: 1, name: None },
        elements: vec![],
        truncated: false,
    });
    assert!(answer.encode().is_ok());
}
