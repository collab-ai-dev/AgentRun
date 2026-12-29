use super::*;

fn labels(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn a_rule_of_zero_is_refused_and_one_left_out_holds_nothing() {
    VersionRules::default().check().unwrap();
    let one = VersionRules {
        keep_last_count: Some(1),
        keep_last_secs: Some(1),
        max_bytes: Some(1),
    };
    one.check().unwrap();
    for zero in [
        VersionRules {
            keep_last_count: Some(0),
            ..one
        },
        VersionRules {
            keep_last_secs: Some(0),
            ..one
        },
        VersionRules {
            max_bytes: Some(0),
            ..one
        },
    ] {
        assert!(zero.check().is_err(), "{zero:?}");
    }
    // The space left out is the size of the disks.
    assert_eq!(VersionRules::default().space_bytes(8 << 30), 8 << 30);
    assert_eq!(one.space_bytes(8 << 30), 1);
    // A field that the contract does not name is no rule.
    assert!(serde_json::from_str::<VersionRules>(r#"{"keep_last":3}"#).is_err());
    assert_eq!(
        serde_json::to_string(&DiskVersionsSpec::default()).unwrap(),
        r#"{"rules":{}}"#
    );
}

#[test]
fn labels_are_counted_in_characters() {
    check_version_labels(&labels(&[])).unwrap();
    // 128 characters of three bytes each fit: a schema counts characters too.
    let wide = "版".repeat(128);
    check_version_labels(&labels(&[(&wide, &wide)])).unwrap();
    let long = "x".repeat(129);
    assert!(check_version_labels(&labels(&[("step", &long)])).is_err());
    assert!(check_version_labels(&labels(&[(&long, "1")])).is_err());
    assert!(check_version_labels(&labels(&[("", "1")])).is_err());
    assert!(check_version_labels(&labels(&[("step", "")])).is_err());
    let names: Vec<String> = (0..17).map(|i| format!("l{i}")).collect();
    let sixteen: Vec<(&str, &str)> = names[..16].iter().map(|n| (n.as_str(), "v")).collect();
    check_version_labels(&labels(&sixteen)).unwrap();
    let seventeen: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "v")).collect();
    assert!(check_version_labels(&labels(&seventeen)).is_err());
}

#[test]
fn an_end_time_is_whole_seconds_from_one_second_to_a_hundred_years() {
    assert_eq!(version_expiry_ms(5_000, 1).unwrap(), 6_000);
    assert_eq!(version_expiry_ms(5_001, 1).unwrap(), 7_000);
    assert_eq!(
        version_expiry_ms(0, VERSION_EXPIRES_MAX_SECS).unwrap(),
        VERSION_EXPIRES_MAX_SECS * 1_000
    );
    assert!(version_expiry_ms(0, 0).is_err());
    assert!(version_expiry_ms(0, VERSION_EXPIRES_MAX_SECS + 1).is_err());
}

#[test]
fn a_page_has_one_to_a_thousand_versions_and_a_cursor_one_spelling() {
    assert_eq!(version_page_limit(None).unwrap(), 100);
    assert_eq!(version_page_limit(Some(1)).unwrap(), 1);
    assert_eq!(version_page_limit(Some(1_000)).unwrap(), 1_000);
    assert!(version_page_limit(Some(0)).is_err());
    assert!(version_page_limit(Some(1_001)).is_err());
    assert_eq!(parse_version_cursor("0").unwrap(), 0);
    assert_eq!(parse_version_cursor("7").unwrap(), 7);
    assert_eq!(
        parse_version_cursor("18446744073709551615").unwrap(),
        u64::MAX
    );
    for other in [
        "",
        "+7",
        "07",
        " 7",
        "7 ",
        "-1",
        "0x7",
        "18446744073709551616",
        "seven",
    ] {
        assert!(parse_version_cursor(other).is_err(), "{other:?}");
    }
}

#[test]
fn a_disk_that_keeps_versions_has_whole_gib_up_to_what_the_engine_takes() {
    check_versioned_disk_bytes(1 << 30).unwrap();
    check_versioned_disk_bytes(256 << 30).unwrap();
    assert!(check_versioned_disk_bytes(0).is_err());
    assert!(check_versioned_disk_bytes((1 << 30) + 1).is_err());
    assert!(check_versioned_disk_bytes(257 << 30).is_err());
}
