use super::*;

fn reference(policy_id: &str, version: &str) -> PolicyReference {
    PolicyReference::new(
        PolicyId::parse(policy_id).unwrap(),
        PolicyVersion::parse(version).unwrap(),
    )
}

#[test]
fn policy_ids_are_lowercase_names() {
    let longest = format!("a{}", "b".repeat(63));
    for text in ["a", "net-1_x", "z9", longest.as_str()] {
        assert_eq!(PolicyId::parse(text).unwrap().as_str(), text);
    }
    let too_long = format!("a{}", "b".repeat(64));
    for text in [
        "",
        "A",
        "1a",
        "-a",
        "_a",
        "a.b",
        "aB",
        "a b",
        "é",
        too_long.as_str(),
    ] {
        assert!(PolicyId::parse(text).is_err(), "{text:?}");
    }
}

#[test]
fn versions_are_exact_labels() {
    let longest = format!("v{}", "1".repeat(63));
    for text in ["1", "v1.2.3", "A_b-c", "2026.12.01", longest.as_str()] {
        assert_eq!(PolicyVersion::parse(text).unwrap().as_str(), text);
    }
    let too_long = format!("v{}", "1".repeat(64));
    for text in ["", ".1", "-1", "_1", "v 1", "v/1", "v1*", too_long.as_str()] {
        assert!(PolicyVersion::parse(text).is_err(), "{text:?}");
    }
}

#[test]
fn a_selection_names_at_most_16_references() {
    let restrictions: Vec<_> = (0..10)
        .map(|index| reference("r", &index.to_string()))
        .collect();
    let grants: Vec<_> = (0..6)
        .map(|index| reference("g", &index.to_string()))
        .collect();
    assert!(Selection::new(restrictions.clone(), Some(grants.clone()), None).is_ok());
    let mut more = grants;
    more.push(reference("g", "6"));
    assert!(matches!(
        Selection::new(restrictions, Some(more), None),
        Err(PolicyError::TooManyReferences { count: 17, .. })
    ));
}

#[test]
fn a_list_names_a_reference_once() {
    let twice = vec![reference("a", "1"), reference("a", "1")];
    assert!(matches!(
        Selection::new(twice.clone(), None, None),
        Err(PolicyError::DuplicateReference {
            list: "restrictions",
            ..
        })
    ));
    assert!(matches!(
        Selection::new(vec![], Some(twice), None),
        Err(PolicyError::DuplicateReference { list: "grants", .. })
    ));
    // Another version of the same policy is another reference.
    assert!(Selection::new(vec![reference("a", "1"), reference("a", "2")], None, None).is_ok());
}

#[test]
fn absent_and_empty_grants_differ() {
    let absent = Selection::from_json(br#"{"restrictions": []}"#).unwrap();
    assert!(absent.is_empty());
    assert_eq!(absent.grants(), None);
    assert_eq!(absent, Selection::empty());

    let empty = Selection::from_json(br#"{"restrictions": [], "grants": []}"#).unwrap();
    assert!(!empty.is_empty());
    assert_eq!(empty.grants(), Some(&[][..]));
}

#[test]
fn a_selection_parses_its_references_and_inline_content() {
    let selection = Selection::from_json(
        br#"{"restrictions": [{"policy_id": "base", "version": "3"}],
             "grants": [{"policy_id": "web", "version": "v1.2"}],
             "inline": {"allow": {"mode": "unrestricted"}, "deny": []}}"#,
    )
    .unwrap();
    assert_eq!(selection.restrictions(), [reference("base", "3")]);
    assert_eq!(selection.grants().unwrap(), [reference("web", "v1.2")]);
    assert!(selection.inline().is_some());
    assert_eq!(selection.references().count(), 2);

    let json = serde_json::to_vec(&selection).unwrap();
    assert_eq!(Selection::from_json(&json).unwrap(), selection);
}

#[test]
fn a_malformed_selection_is_refused() {
    for json in [
        r#"{}"#,
        r#"{"restrictions": [], "extra": 1}"#,
        r#"{"restrictions": [], "grants": null}"#,
        r#"{"restrictions": [{"policy_id": "base"}]}"#,
        r#"{"restrictions": [{"policy_id": "base", "version": "1", "digest": "x"}]}"#,
        r#"{"restrictions": [{"policy_id": "Base", "version": "1"}]}"#,
        r#"{"restrictions": [], "inline": {"allow": {"mode": "rules", "rules": []}, "deny": []}}"#,
        r#"{"restrictions": [{"policy_id": "a", "version": "1"}, {"policy_id": "a", "version": "1"}]}"#,
    ] {
        assert!(Selection::from_json(json.as_bytes()).is_err(), "{json}");
    }
}
