use super::{check_label_name, snake_case};

#[test]
fn snake_case_splits_words_and_acronyms() {
    assert_eq!(snake_case("StatusClass"), "status_class");
    assert_eq!(snake_case("Outcome"), "outcome");
    assert_eq!(snake_case("HTTPError"), "http_error");
    assert_eq!(snake_case("RingThenPool"), "ring_then_pool");
    assert_eq!(snake_case("Ring2Pool"), "ring2_pool");
    assert_eq!(snake_case("already_snake"), "already_snake");
    assert_eq!(snake_case("r#Type"), "type");
}

#[test]
fn label_names_follow_the_rule() {
    assert!(check_label_name("status_class").is_ok());
    assert!(check_label_name("_private").is_ok());
    assert!(check_label_name("le2").is_ok());
    assert!(check_label_name("").is_err());
    assert!(check_label_name("Status").is_err());
    assert!(check_label_name("2xx").is_err());
    assert!(check_label_name("status-class").is_err());
    assert!(check_label_name("__name").is_err());
}
