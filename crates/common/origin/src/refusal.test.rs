use super::*;

#[test]
fn a_refusal_is_told_by_its_code_and_else_by_its_status() {
    let of = |status, code| Refusal::of(status, code);
    for code in [
        "ExpiredToken",
        "InvalidAccessKeyId",
        "SignatureDoesNotMatch",
    ] {
        assert_eq!(of(403, Some(code)), Some(Refusal::Credential), "{code}");
    }
    assert_eq!(of(403, Some("AccessDenied")), Some(Refusal::Object));
    assert_eq!(of(401, Some("AccessDenied")), Some(Refusal::Object));
    assert_eq!(of(403, Some("RequestTimeTooSkewed")), Some(Refusal::Clock));
    assert_eq!(of(401, None), Some(Refusal::Credential));
    assert_eq!(of(403, None), Some(Refusal::Unknown));
    assert_eq!(of(403, Some("SomethingElse")), Some(Refusal::Unknown));
    for status in [200, 400, 404, 503] {
        assert_eq!(of(status, Some("ExpiredToken")), None, "{status}");
    }
}
