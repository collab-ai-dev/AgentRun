use serde_json::json;

use super::decode;
use super::models::{ConnectSandbox, NewSandbox, PauseSandbox, SandboxTimeout};

fn refused<T: super::validate::Validated + serde::de::DeserializeOwned>(text: &str) -> String {
    let error = decode::<T>(text.as_bytes()).err().unwrap();
    let answer = error.answer();
    assert_eq!(answer.status, 400, "{text}");
    answer.message
}

#[test]
fn a_request_refuses_unknown_fields_at_every_depth() {
    let message = refused::<NewSandbox>(r#"{"templateID": "base", "cpuCount": 2}"#);
    assert_eq!(
        message,
        "the field cpuCount is not served by this deployment, which is qualified with e2b==2.26.0"
    );
    let message =
        refused::<NewSandbox>(r#"{"templateID": "base", "autoResume": {"enabled": true, "x": 1}}"#);
    assert!(message.contains("the field autoResume.x is"), "{message}");
    let message = refused::<NewSandbox>(r#"{"templateID": "base", "network": {"allow": []}}"#);
    assert!(message.contains("the field network.allow is"), "{message}");
    let message = refused::<PauseSandbox>(r#"{"memory": false, "kind": "memory"}"#);
    assert!(message.contains("the field kind is"), "{message}");
    let long = format!(r#"{{"templateID": "base", "{}": 1}}"#, "é".repeat(5_000));
    assert!(refused::<NewSandbox>(&long).len() < 300);
}

/// The release is named by the gate that installs it and by each suite that runs against it.
#[test]
fn one_release_of_the_sdk_is_qualified_everywhere() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for (file, prefix) in [
        ("tests/e2b/conformance.py", "QUALIFIED = "),
        (
            "crates/control-plane/e2b/conformance/run.py",
            "QUALIFIED = ",
        ),
        ("scripts/verify.py", "E2B_SDK_VERSION = "),
    ] {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        let named: Vec<&str> = text
            .lines()
            .filter_map(|line| line.strip_prefix(prefix))
            .collect();
        assert_eq!(named, [format!("{:?}", crate::QUALIFIED_SDK)], "{file}");
    }
}

#[test]
fn a_request_breaks_no_bound() {
    for (text, at) in [
        (r#"{"templateID": "base", "timeout": 0}"#, "$.timeout"),
        (r#"{"templateID": "base", "timeout": 604801}"#, "$.timeout"),
        (r#"{"templateID": ""}"#, "$.templateID"),
        (r#"{"timeout": 5}"#, "templateID"),
        (r#"{"templateID": "base", "timeout": "5"}"#, "$.timeout"),
        (r#"{"templateID": "base", "timeout": 1.5}"#, "$.timeout"),
        (r#"{"templateID": "base", "mcp": null}"#, "$.mcp"),
        (
            r#"{"templateID": "base", "envVars": {"A": 1}}"#,
            "$.envVars.A",
        ),
    ] {
        let message = refused::<NewSandbox>(text);
        assert!(message.contains(at), "{text}: {message}");
    }
    let mounts: Vec<_> = (0..17)
        .map(|i| json!({"name": "s3://v", "path": format!("/m/{i}")}))
        .collect();
    let text = json!({"templateID": "base", "volumeMounts": mounts}).to_string();
    assert!(refused::<NewSandbox>(&text).contains("$.volumeMounts"));
    assert!(refused::<SandboxTimeout>(r#"{"timeout": 0}"#).contains("$.timeout"));
    assert!(refused::<ConnectSandbox>(r#"{}"#).contains("timeout"));
    assert!(refused::<ConnectSandbox>(r#"{"timeout": -1}"#).contains("$.timeout"));
}

#[test]
fn a_body_that_is_not_json_is_refused_without_the_parser_message() {
    let message = refused::<NewSandbox>("{not json");
    assert_eq!(message, "the body is not JSON (line 1, column 2)");
    let message = refused::<NewSandbox>("[]");
    assert!(message.contains("NewSandbox"), "{message}");
}

#[test]
fn a_well_formed_request_decodes() {
    let body: NewSandbox = decode(
        json!({
            "templateID": "base",
            "timeout": 300,
            "metadata": {"a": "b"},
            "network": {"allowOut": ["1.1.1.1"], "denyOut": ["0.0.0.0/0"]},
            "volumeMounts": [{"name": "s3://v", "path": "/mnt"}]
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    assert_eq!(body.template_id, "base");
    assert_eq!(body.timeout, Some(300));
    let connect: ConnectSandbox = decode(br#"{"timeout": 0}"#).unwrap();
    assert_eq!(connect.timeout, 0);
}
