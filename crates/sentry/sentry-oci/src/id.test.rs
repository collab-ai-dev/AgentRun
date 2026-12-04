use super::*;

#[test]
fn ids_of_the_allowed_bytes_pass() {
    for id in ["c1", "a.b", "A_b+c-d", "x", &"a".repeat(MAX_ID), "..."] {
        assert!(is_valid_id(id), "{id}");
    }
}

#[test]
fn bad_ids_are_usage_errors() {
    for id in [
        "",
        ".",
        "..",
        "a/b",
        "../x",
        "a b",
        "a\nb",
        "é",
        &"a".repeat(MAX_ID + 1),
    ] {
        let err = check_id(id).unwrap_err();
        assert!(!err.reaches_log());
        assert_eq!(err.to_string(), format!("invalid container id \"{id}\""));
    }
}
