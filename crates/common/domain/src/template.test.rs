use super::*;
use crate::test_support::is_invalid;

#[test]
fn three_spellings_parse_to_three_pins() {
    let latest = TemplatePin::parse("t0a1b2c3/python").unwrap();
    assert!(matches!(latest, TemplatePin::Latest(_)));
    assert_eq!(latest.owner().unwrap().as_str(), "t0a1b2c3");
    assert_eq!(latest.version(), None);
    assert!(latest.is_registered());

    let version = TemplatePin::parse("t0a1b2c3/python@12").unwrap();
    assert!(matches!(version, TemplatePin::Version(_)));
    assert_eq!(version.version(), Some(12));
    assert_eq!(version.name().unwrap().name(), "python");

    let local = TemplatePin::parse("python-3.12").unwrap();
    assert!(matches!(local, TemplatePin::Local(_)));
    assert!(!local.is_registered());
    assert_eq!(local.name(), None);
    assert_eq!(local.owner(), None);
}

#[test]
fn display_is_the_parsed_text() {
    for text in ["t0a1b2c3/python", "t0a1b2c3/python@1", "python", "a"] {
        assert_eq!(TemplatePin::parse(text).unwrap().to_string(), text);
    }
}

#[test]
fn a_version_is_a_u32_from_one() {
    assert!(TemplatePin::parse("t0a1b2c3/python@4294967295").is_ok());
    assert!(is_invalid(TemplatePin::parse("t0a1b2c3/python@4294967296")));
    assert!(is_invalid(TemplatePin::parse("t0a1b2c3/python@0")));
    assert!(is_invalid(TemplatePin::parse("t0a1b2c3/python@01")));
    assert!(is_invalid(TemplatePin::parse("t0a1b2c3/python@")));
}

#[test]
fn a_bare_name_has_no_version_and_one_grammar() {
    assert!(is_invalid(TemplatePin::parse("python@3")));
    assert!(is_invalid(TemplatePin::parse("Python")));
    assert!(is_invalid(TemplatePin::parse(".hidden")));
    assert!(is_invalid(TemplatePin::parse("-x")));
    assert!(TemplatePin::parse("9.x_y-z").is_ok());
    assert!(TemplatePin::parse(&"a".repeat(128)).is_ok());
    assert!(is_invalid(TemplatePin::parse(&"a".repeat(129))));
    assert!(is_invalid(TemplatePin::parse("")));
}

#[test]
fn a_registered_reference_checks_its_owner_and_name() {
    assert!(is_invalid(TemplatePin::parse("acme/python")));
    assert!(is_invalid(TemplatePin::parse("t0a1b2c3/")));
    assert!(is_invalid(TemplatePin::parse("t0a1b2c3/Python")));
    assert!(TemplatePin::parse(&format!("t0a1b2c3/{}", "a".repeat(128))).is_ok());
    assert!(is_invalid(TemplatePin::parse(&format!(
        "t0a1b2c3/{}",
        "a".repeat(129)
    ))));
    assert!(is_invalid(TemplatePin::parse("t0a1b2c3/a/b")));
}

#[test]
fn a_reference_is_at_most_256_bytes() {
    assert!(is_invalid(TemplatePin::parse(&"a".repeat(257))));
}

#[test]
fn a_warm_profile_refuses_a_bare_name() {
    let pin = TemplatePin::parse("python").unwrap();
    assert!(is_invalid(pin.registered()));
    assert!(is_invalid(RegisteredPin::parse("python")));
    let registered = RegisteredPin::parse("t0a1b2c3/python@2").unwrap();
    assert_eq!(registered.version(), Some(2));
    assert_eq!(registered.name().to_string(), "t0a1b2c3/python");
    assert_eq!(
        TemplatePin::from(registered).to_string(),
        "t0a1b2c3/python@2"
    );
}

#[test]
fn serde_goes_through_the_parser() {
    let pin: TemplatePin = serde_json::from_str("\"t0a1b2c3/python@3\"").unwrap();
    assert_eq!(
        serde_json::to_string(&pin).unwrap(),
        "\"t0a1b2c3/python@3\""
    );
    assert!(serde_json::from_str::<TemplatePin>("\"python@3\"").is_err());
    assert!(serde_json::from_str::<RegisteredPin>("\"python\"").is_err());
    let local: LocalTemplateName = serde_json::from_str("\"base\"").unwrap();
    assert_eq!(local.as_str(), "base");
}

#[test]
fn a_version_is_read_by_its_owner_and_by_whom_it_is_shared_with() {
    let grants = ["tenant02".to_owned()];
    let reads = |reader, published| template_readable(reader, "tenant01", published, &grants);
    assert!(reads("tenant01", false) && reads("tenant02", false));
    assert!(!reads("tenant03", false) && !reads("", false));
    assert!(reads("tenant03", true));
}
