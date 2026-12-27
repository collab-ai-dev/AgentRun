use super::*;

fn name(text: &str) -> DomainName {
    DomainName::parse(text).unwrap()
}

fn pattern(text: &str) -> DomainPattern {
    DomainPattern::parse(text).unwrap()
}

#[test]
fn a_name_is_lowercased_and_loses_one_terminal_dot() {
    assert_eq!(name("API.Example.com.").as_str(), "api.example.com");
    assert_eq!(name("example.com").as_str(), "example.com");
    assert_eq!(name("a-b.c0m").as_str(), "a-b.c0m");
}

#[test]
fn empty_labels_are_refused() {
    for text in [
        "",
        ".",
        "a..b",
        "example.com..",
        ".example.com",
        "*.",
        "*..a",
    ] {
        assert!(DomainPattern::parse(text).is_err(), "{text:?}");
    }
}

#[test]
fn a_label_is_letters_digits_and_interior_hyphens() {
    for text in [
        "-a.com", "a-.com", "a_b.com", "a b.com", "a/b.com", "a@b.com", "a:80",
    ] {
        assert!(DomainName::parse(text).is_err(), "{text:?}");
    }
    assert!(DomainName::parse("a--b.com").is_ok());
    assert!(DomainName::parse("123.com").is_ok());
}

/// Such a rule would match nothing: a flow to an address proves no name.
#[test]
fn an_address_is_no_name() {
    for text in [
        "203.0.113.10",
        "203.0.113.10.",
        "*.10.0.0.1",
        "::1",
        "\u{ff11}0.0.0.1",
    ] {
        let refused = DomainPattern::parse(text).unwrap_err().to_string();
        assert!(refused.contains("an IP address is no name"), "{refused}");
    }
    for text in ["1password.com", "0.pool.ntp.org", "1.2.3", "1.2.3.4.5"] {
        assert!(DomainName::parse(text).is_ok(), "{text:?}");
    }
}

#[test]
fn a_wildcard_is_only_a_whole_leading_label() {
    for text in ["*", "a.*.com", "**.a.com", "*a.com", "*.*.a.com", "a.*"] {
        assert!(DomainPattern::parse(text).is_err(), "{text:?}");
    }
    let suffix = pattern("*.Example.COM.");
    assert_eq!(suffix.kind(), DomainKind::Subdomains);
    assert_eq!(suffix.name().as_str(), "example.com");
    assert_eq!(suffix.to_string(), "*.example.com");
    // A wildcard is never a name a flow proves.
    assert!(DomainName::parse("*.example.com").is_err());
}

#[test]
fn unicode_names_map_to_punycode_without_transitional_processing() {
    assert_eq!(name("Bücher.example").as_str(), "xn--bcher-kva.example");
    // Nontransitional: the sharp s is kept, not mapped to "ss".
    assert_eq!(name("faß.de").as_str(), "xn--fa-hia.de");
    // Full-width letters and the ideographic full stop map to ASCII.
    assert_eq!(name("ｅｘａｍｐｌｅ。com").as_str(), "example.com");
    assert_eq!(
        pattern("*.bücher.example").to_string(),
        "*.xn--bcher-kva.example"
    );
}

#[test]
fn a_punycode_label_is_validated_and_kept() {
    assert_eq!(
        name("XN--BCHER-KVA.example").as_str(),
        "xn--bcher-kva.example"
    );
    assert!(DomainName::parse("xn--ab-.example").is_err());
}

#[test]
fn length_is_checked_after_mapping() {
    let label = "a".repeat(63);
    assert!(DomainName::parse(&format!("{label}.com")).is_ok());
    assert!(DomainName::parse(&format!("a{label}.com")).is_err());

    // 4 labels of 63 bytes and 3 dots: 255 bytes.
    let long = [label.as_str(); 4].join(".");
    assert!(DomainName::parse(&long).is_err());
    let fits = format!("{}.{}", [label.as_str(); 3].join("."), "a".repeat(61));
    assert_eq!(fits.len(), MAX_NAME_LEN);
    assert!(DomainName::parse(&fits).is_ok());
    assert!(DomainName::parse(&format!("{fits}.")).is_ok());
    assert!(DomainName::parse(&format!("{fits}a")).is_err());
}

#[test]
fn an_exact_pattern_matches_that_name_only() {
    let exact = pattern("example.com");
    assert!(exact.matches(&name("example.com")));
    assert!(exact.matches(&name("EXAMPLE.com.")));
    assert!(!exact.matches(&name("www.example.com")));
    assert!(!exact.matches(&name("example.org")));
}

#[test]
fn a_suffix_pattern_matches_every_deeper_name_and_not_the_apex() {
    let suffix = pattern("*.example.com");
    assert!(suffix.matches(&name("a.example.com")));
    assert!(suffix.matches(&name("a.b.example.com")));
    assert!(!suffix.matches(&name("example.com")));
    assert!(!suffix.matches(&name("badexample.com")));
    assert!(!suffix.matches(&name("a.example.org")));
    assert!(!suffix.matches(&name("com")));
}

#[test]
fn parents_are_listed_nearest_first() {
    let deep = name("a.b.example.com");
    let parents: Vec<_> = deep.parents().collect();
    assert_eq!(parents, ["b.example.com", "example.com", "com"]);
    assert_eq!(name("com").parents().count(), 0);
}

#[test]
fn a_sorted_pattern_list_matches_like_each_pattern() {
    let mut patterns: Vec<_> = ["b.org", "*.example.com", "a.org", "*.net", "example.com"]
        .into_iter()
        .map(pattern)
        .collect();
    patterns.sort();
    assert_eq!(patterns[0].to_string(), "a.org");
    assert_eq!(patterns[2].to_string(), "example.com");
    assert_eq!(patterns[3].to_string(), "*.example.com");
    for text in [
        "a.org",
        "b.org",
        "c.org",
        "example.com",
        "x.example.com",
        "x.y.example.com",
        "net",
        "a.net",
        "example.net",
        "org",
    ] {
        let candidate = name(text);
        let one_by_one = patterns.iter().any(|pattern| pattern.matches(&candidate));
        assert_eq!(matches_any(&patterns, &candidate), one_by_one, "{text}");
    }
    assert!(!matches_any(&[], &name("example.com")));
}

#[test]
fn patterns_order_exact_before_suffixes_then_by_name() {
    assert!(pattern("z.com") < pattern("*.a.com"));
    assert!(pattern("a.com") < pattern("b.com"));
    assert!(pattern("*.a.com") < pattern("*.b.com"));
}

#[test]
fn patterns_round_trip_through_serde() {
    let parsed: DomainPattern = serde_json::from_str("\"*.Example.com.\"").unwrap();
    assert_eq!(serde_json::to_string(&parsed).unwrap(), "\"*.example.com\"");
    assert!(serde_json::from_str::<DomainPattern>("\"a..b\"").is_err());
}
