use super::*;

fn listed(extra: &[&str]) -> String {
    let mut features: Vec<String> = BUILD_FEATURES
        .iter()
        .chain(REQUIRED_FEATURES.iter())
        .map(|f| format!("\"{f}\""))
        .collect();
    features.extend(extra.iter().map(|f| format!("\"{f}\"")));
    format!(
        "cloud-hypervisor v55.0.0-dirty\nEnabled features: [{}]\n",
        features.join(", ")
    )
}

#[test]
fn a_binary_with_every_required_feature_qualifies() {
    let version = BinaryVersion::parse(&listed(&[])).unwrap();
    assert_eq!(version.line, 55);
    assert_eq!(version.build, "55.0.0-dirty");
    version.check(false).unwrap();
    assert!(!version.desktop());
    assert!(
        version.check(true).is_err(),
        "a desktop node needs the desktop features"
    );
    let desktop = BinaryVersion::parse(&listed(&DESKTOP_FEATURES)).unwrap();
    desktop.check(true).unwrap();
    for missing in DESKTOP_FEATURES {
        let others: Vec<&str> = DESKTOP_FEATURES
            .into_iter()
            .filter(|feature| *feature != missing)
            .collect();
        let version = BinaryVersion::parse(&listed(&others)).unwrap();
        version.check(false).unwrap();
        let error = version.check(true).unwrap_err();
        assert!(error.to_string().contains(missing), "{error}");
    }
}

#[test]
fn a_missing_feature_or_another_line_is_refused() {
    let text = listed(&[]).replace("\"vm_ahead\", ", "");
    let error = BinaryVersion::parse(&text)
        .unwrap()
        .check(false)
        .unwrap_err();
    assert!(error.to_string().contains("vm_ahead"), "{error}");
    let old = listed(&[]).replace("v55.0.0", "v54.1.0");
    assert!(BinaryVersion::parse(&old).unwrap().check(false).is_err());
    assert!(BinaryVersion::parse("firecracker v1.0").is_none());
    assert!(BinaryVersion::parse("cloud-hypervisor vX").is_none());
}

#[test]
fn a_binary_that_cannot_leave_zero_pages_as_holes_is_refused() {
    let text = listed(&[]).replace(", \"memory_skip_zero\"", "");
    assert!(!text.contains("memory_skip_zero"));
    let version = BinaryVersion::parse(&text).unwrap();
    assert_eq!(version.missing(REQUIRED_FEATURES), vec!["memory_skip_zero"]);
    let error = version.check(false).unwrap_err();
    assert!(error.to_string().contains("memory_skip_zero"), "{error}");
}

#[test]
fn the_probe_lists_the_change_features() {
    assert_eq!(probe_features(false).len(), REQUIRED_FEATURES.len());
    assert_eq!(
        probe_features(true).len(),
        REQUIRED_FEATURES.len() + DESKTOP_FEATURES.len()
    );
    for feature in ["local_cow_update", "memory_skip_zero"] {
        assert!(
            probe_features(false).iter().any(|f| f == feature),
            "{feature}"
        );
    }
}
