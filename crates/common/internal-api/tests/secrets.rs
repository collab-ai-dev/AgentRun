//! What a model prints of itself: never a value that the contract marks as secret.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_internal_api::models::{NodeToolkitSource, TemplateStart};
use serde_json::json;

const MARKER: &str = "marker-0123456789";

#[test]
fn a_key_and_an_environment_are_printed_by_no_model() {
    let source: NodeToolkitSource = serde_json::from_value(json!({
        "url": "s3://bucket/toolkit", "access_key_id": "id", "secret_access_key": MARKER
    }))
    .unwrap();
    let start = TemplateStart {
        env: [("KEY".to_owned(), MARKER.to_owned())].into(),
        ..TemplateStart::default()
    };
    for text in [
        format!("{source:?} {source:#?}"),
        format!("{start:?} {start:#?}"),
    ] {
        assert!(!text.contains(MARKER), "{text}");
        assert!(text.contains("(secret)"), "{text}");
    }
    // What is not there is not hidden either, and the rest reads as before.
    let source = format!("{source:?}");
    assert!(source.contains("session_token: None"), "{source}");
    assert!(source.contains("s3://bucket/toolkit"), "{source}");
}
