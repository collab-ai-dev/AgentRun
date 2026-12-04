use super::*;
use crate::test_support::is_invalid;

#[test]
fn labels_and_filters_have_their_maxima() {
    assert!(check_labels(0).is_ok());
    assert!(check_labels(128).is_ok());
    assert!(is_invalid(check_labels(129)));
    assert!(check_label_filters(16).is_ok());
    assert!(is_invalid(check_label_filters(17)));
    assert!(check_toolkit_mounts(8).is_ok());
    assert!(is_invalid(check_toolkit_mounts(9)));
}

#[test]
fn an_environment_has_at_most_128_names() {
    let names: Vec<String> = (0..129).map(|i| format!("N{i}")).collect();
    let env = |n: usize| names[..n].iter().map(|name| (name.as_str(), "v"));
    assert!(check_env(env(0)).is_ok());
    assert!(check_env(env(128)).is_ok());
    assert!(is_invalid(check_env(env(129))));
}

#[test]
fn an_environment_has_at_most_131072_bytes() {
    let value = "v".repeat(ENV_BYTES_MAX - 1);
    assert!(check_env([("A", value.as_str())]).is_ok());
    let over = "v".repeat(ENV_BYTES_MAX);
    assert!(is_invalid(check_env([("A", over.as_str())])));
    let half = "v".repeat(ENV_BYTES_MAX / 2 - 1);
    assert!(check_env([("A", half.as_str()), ("B", half.as_str())]).is_ok());
    assert!(is_invalid(check_env([
        ("AA", half.as_str()),
        ("B", half.as_str())
    ])));
}

#[test]
fn a_ttl_is_one_second_to_a_week() {
    assert_eq!(TtlSecs::new(1).unwrap().secs(), 1);
    assert!(TtlSecs::new(604_800).is_ok());
    assert!(is_invalid(TtlSecs::new(0)));
    assert!(is_invalid(TtlSecs::new(604_801)));
    assert!(serde_json::from_str::<TtlSecs>("604801").is_err());
    assert_eq!(serde_json::from_str::<TtlSecs>("60").unwrap().secs(), 60);
}

#[test]
fn a_page_is_one_to_1000_items_and_100_by_default() {
    assert_eq!(PageLimit::new(1).unwrap().get(), 1);
    assert_eq!(PageLimit::new(1_000).unwrap().get(), 1_000);
    assert!(is_invalid(PageLimit::new(0)));
    assert!(is_invalid(PageLimit::new(1_001)));
    assert_eq!(PageLimit::or_default(None).unwrap().get(), 100);
    assert_eq!(PageLimit::or_default(Some(7)).unwrap().get(), 7);
    assert!(is_invalid(PageLimit::or_default(Some(0))));
    assert_eq!(PageLimit::default(), PageLimit::DEFAULT);
    assert!(serde_json::from_str::<PageLimit>("0").is_err());
}
