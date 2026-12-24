use super::*;
use crate::test_support::is_invalid;

#[test]
fn labels_and_filters_have_their_maxima() {
    let keys: Vec<String> = (0..129).map(|i| format!("k{i}")).collect();
    let labels = |n: usize| keys[..n].iter().map(|key| (key.as_str(), "v"));
    assert!(check_labels(labels(0)).is_ok());
    assert!(check_labels(labels(128)).is_ok());
    assert!(is_invalid(check_labels(labels(129))));
    let value = "v".repeat(LABEL_BYTES_MAX / 4 - 1);
    let full = [
        ("a", &*value),
        ("b", &*value),
        ("c", &*value),
        ("d", &*value),
    ];
    assert!(check_labels(full).is_ok());
    assert!(is_invalid(check_labels(
        full.into_iter().chain([("e", "")])
    )));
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
    let value = "v".repeat(ENV_VALUE_BYTES_MAX - 1);
    let full = [
        ("A", &*value),
        ("B", &*value),
        ("C", &*value),
        ("D", &*value),
    ];
    assert!(check_env(full).is_ok());
    assert!(is_invalid(check_env(full.into_iter().chain([("E", "")]))));
}

#[test]
fn an_environment_name_is_one_a_guest_takes() {
    for name in ["A", "_", "a1_B", &"N".repeat(256)] {
        assert!(check_env_name(name).is_ok(), "{name}");
    }
    let long = "N".repeat(257);
    for name in ["", "A=B", "1A", "É", "a b", "AGENTRUN_INTERNAL_X", &long] {
        let refused = check_env([(name, "secret-value")]).unwrap_err();
        assert!(is_invalid(Err::<(), _>(check_env_name(name).unwrap_err())));
        // The caller finds its variable, and no log finds its value.
        let text = refused.to_string();
        assert!(!text.contains("secret-value"), "{text}");
        assert!(
            text.contains(&format!("{:?}", &name[..name.len().min(64)])),
            "{text}"
        );
    }
    let long = "v".repeat(ENV_VALUE_BYTES_MAX + 1);
    assert!(is_invalid(check_env([("A", &*long)])));
    assert!(is_invalid(check_env([("A", "a\0b")])));
}

#[test]
fn a_narrowed_list_is_the_tenant_s_or_the_part_the_caller_names() {
    let tenant = ["assembled", "served"];
    assert_eq!(narrowed(&tenant, None, "root").unwrap(), tenant);
    assert_eq!(
        narrowed(&tenant, Some(&["served"]), "root").unwrap(),
        ["served"]
    );
    let refused = narrowed(&tenant[..1], Some(&["assembled", "served"]), "root").unwrap_err();
    assert!(refused.to_string().contains("root \"served\""), "{refused}");
    assert!(is_invalid(Err::<(), _>(refused)));
    assert!(is_invalid(narrowed(&tenant, Some(&[]), "root")));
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
