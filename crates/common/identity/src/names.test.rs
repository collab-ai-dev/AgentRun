use super::*;
use crate::error::Refusal;

fn refusal<T: std::fmt::Debug>(r: Result<T>) -> Refusal {
    r.unwrap_err().refusal().unwrap()
}

#[test]
fn a_tenant_id_is_eight_base36_characters() {
    assert_eq!(TenantId::parse("t0a1b2c3").unwrap().as_str(), "t0a1b2c3");
    assert_eq!(refusal(TenantId::parse("t0a1b2c")), Refusal::InvalidLength);
    assert_eq!(
        refusal(TenantId::parse("T0A1B2C3")),
        Refusal::InvalidCharacter
    );
    assert_eq!(TenantId::from_value(0).unwrap().as_str(), "00000000");
    assert_eq!(
        TenantId::from_value(36u64.pow(8) - 1).unwrap().as_str(),
        "zzzzzzzz"
    );
    assert!(TenantId::from_value(36u64.pow(8)).is_none());
}

#[test]
fn labels_start_and_end_alphanumeric() {
    assert!(NodeId::parse("node-1").is_ok());
    assert_eq!(refusal(NodeId::parse("-node")), Refusal::InvalidFormat);
    assert_eq!(refusal(NodeId::parse("node-")), Refusal::InvalidFormat);
    assert_eq!(refusal(NodeId::parse("")), Refusal::InvalidLength);
    assert_eq!(
        refusal(TenantName::parse(&"a".repeat(64))),
        Refusal::InvalidLength
    );
    assert_eq!(
        refusal(TenantName::parse("Acme")),
        Refusal::InvalidCharacter
    );
}

#[test]
fn template_names_and_versions() {
    let name = TemplateName::parse("t0a1b2c3/python.3-12_x").unwrap();
    assert_eq!(name.tenant().as_str(), "t0a1b2c3");
    assert_eq!(name.name(), "python.3-12_x");
    let version = TemplateVersion::parse("t0a1b2c3/python@12").unwrap();
    assert_eq!(version.version(), 12);
    assert_eq!(version.to_string(), "t0a1b2c3/python@12");
    assert_eq!(
        refusal(TemplateVersion::parse("t0a1b2c3/python@0")),
        Refusal::OutOfRange
    );
    assert_eq!(
        refusal(TemplateVersion::parse("t0a1b2c3/python@01")),
        Refusal::InvalidFormat
    );
    assert_eq!(
        refusal(TemplateName::parse("t0a1b2c3/.hidden")),
        Refusal::InvalidFormat
    );
    assert_eq!(
        refusal(TemplateName::parse("t0a1b2c3/a/b")),
        Refusal::InvalidCharacter
    );
}

#[test]
fn tools_release_characters() {
    assert!(ToolsRelease::parse("2026.11.3-rc_1").is_ok());
    assert_eq!(
        refusal(ToolsRelease::parse(".x")),
        Refusal::InvalidCharacter
    );
}

#[test]
fn backend_ids_round_trip() {
    let id = BackendId::parse("fc-00ff00ff00ff00ff-12").unwrap();
    assert_eq!(id.kind(), BackendKind::Firecracker);
    assert_eq!(id.start(), 0x00ff_00ff_00ff_00ff);
    assert_eq!(id.sequence(), 12);
    assert_eq!(id.to_string(), "fc-00ff00ff00ff00ff-12");
    assert_eq!(
        BackendId::new(BackendKind::CloudHypervisor, 1, 1)
            .unwrap()
            .to_string(),
        "ch-0000000000000001-1"
    );
    assert_eq!(
        refusal(BackendId::parse("fc-00ff00ff00ff00ff-0")),
        Refusal::OutOfRange
    );
    assert_eq!(
        refusal(BackendId::parse("qe-00ff00ff00ff00ff-1")),
        Refusal::InvalidFormat
    );
    assert_eq!(
        refusal(BackendId::parse("fc-00FF00FF00FF00FF-1")),
        Refusal::InvalidCharacter
    );
}

#[test]
fn u64_text_has_no_sign_and_no_leading_zero() {
    assert_eq!(parse_u64_text("n", "0").unwrap(), 0);
    assert_eq!(
        parse_u64_text("n", "18446744073709551615").unwrap(),
        u64::MAX
    );
    assert_eq!(
        refusal(parse_u64_text("n", "18446744073709551616")),
        Refusal::OutOfRange
    );
    assert_eq!(
        refusal(parse_u64_text("n", "+1")),
        Refusal::InvalidCharacter
    );
    assert_eq!(refusal(parse_u64_text("n", "007")), Refusal::InvalidFormat);
}
