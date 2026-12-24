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

#[test]
fn a_drawn_tag_and_tenant_id_are_uniform_below_36_to_the_8() {
    const SPAN: u64 = 2_821_109_907_456;
    let drawn = |words: &[u64]| {
        let mut words = words.iter().copied();
        TenantId::draw(|| words.next().ok_or("the source ended")).map(|id| id.unwrap().to_string())
    };
    // A value out of range is drawn again, never folded into the range.
    assert_eq!(drawn(&[SPAN, (1 << 42) - 1, 0]).as_deref(), Ok("00000000"));
    assert_eq!(drawn(&[SPAN - 1]).as_deref(), Ok("zzzzzzzz"));
    // Only 42 bits count, whatever stands above them.
    assert_eq!(drawn(&[(0b101 << 42) | 35]).as_deref(), Ok("0000000z"));
    assert_eq!(drawn(&[SPAN]), Err("the source ended"));
    // A source that gives nothing in range ends the draw.
    let mut asked = 0;
    let broken = NodeTag::draw(|| {
        asked += 1;
        Ok::<_, ()>(u64::MAX)
    });
    assert_eq!((broken, asked), (Ok(None), DRAWS_MAX));
    // A random source gives another tag each time.
    let random = || {
        let bytes = *uuid::Uuid::new_v4().as_bytes();
        Ok::<_, ()>(u64::from_be_bytes(bytes[..8].try_into().unwrap()) >> 22)
    };
    let tags: std::collections::BTreeSet<_> = (0..64)
        .map(|_| NodeTag::draw(random).unwrap().unwrap())
        .collect();
    assert_eq!(tags.len(), 64);
}
