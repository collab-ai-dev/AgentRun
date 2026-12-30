use agentrun_error::OperationKind;
use agentrun_identity::Uuid;

use super::*;

fn sandbox(tag: &str) -> SandboxId {
    SandboxId::parse(&format!("ar1-tenant01-0123456789abcdefghijklmno-{tag}")).unwrap()
}

#[test]
fn a_version_of_another_sandbox_is_not_there() {
    let (own, other) = (sandbox("nodeaaaa"), sandbox("nodebbbb"));
    let version = DiskVersionId::new(own, Uuid::from_bytes(3u128.to_be_bytes()));
    assert_eq!(version_of(own, &version.to_string()).unwrap(), version);
    for text in [version.to_string().to_uppercase(), "dv1".to_owned()] {
        let error = version_of(own, &text).unwrap_err();
        assert_eq!(
            error.public_code(OperationKind::Other),
            PublicCode::NotFound
        );
    }
    let error = version_of(other, &version.to_string()).unwrap_err();
    assert_eq!(
        error.public_code(OperationKind::Other),
        PublicCode::NotFound
    );
}

#[test]
fn labels_are_counted_in_characters() {
    let labels = |name: String, value: String| std::collections::HashMap::from([(name, value)]);
    // 128 characters of three bytes each are within the limit.
    check_labels(Some(&labels("名".repeat(128), "值".repeat(128)))).unwrap();
    let error = check_labels(Some(&labels("a".repeat(129), "v".to_owned()))).unwrap_err();
    assert_eq!(
        error.public_code(OperationKind::Other),
        PublicCode::InvalidRequest
    );
    check_labels(None).unwrap();
}

#[test]
fn the_last_page_of_a_node_has_a_null_cursor() {
    let page: internal::DiskVersionPage = serde_json::from_value(serde_json::json!({
        "versions": [], "rules": {"keep_last_count": 3}, "versions_bytes": 0, "layers": 0,
    }))
    .unwrap();
    let public = serde_json::to_value(page_of(&page).unwrap()).unwrap();
    assert_eq!(public["next_cursor"], serde_json::Value::Null);
    assert_eq!(public["rules"]["keep_last_count"], 3);
}

#[test]
fn a_take_has_longer_than_any_other_call_of_a_node() {
    assert_eq!(TAKE, Duration::from_secs(240));
    assert!(TAKE > nodes::VM_WORK);
}
