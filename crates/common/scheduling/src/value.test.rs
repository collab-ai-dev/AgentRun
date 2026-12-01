use super::*;

#[test]
fn domain_ids_are_label_names() {
    let longest = "a".repeat(MAX_DOMAIN_ID_LEN);
    for text in ["default", "eu-west-1", "a", "0", longest.as_str()] {
        assert_eq!(DomainId::parse(text).unwrap().as_str(), text);
    }
    let too_long = "a".repeat(MAX_DOMAIN_ID_LEN + 1);
    for text in ["", "-a", "a-", "A", "a_b", "a.b", "a b", too_long.as_str()] {
        assert!(DomainId::parse(text).is_err(), "{text:?}");
    }
    assert_eq!(DomainId::default_domain().as_str(), DomainId::DEFAULT);
    let parsed: DomainId = serde_json::from_str("\"eu-1\"").unwrap();
    assert_eq!(serde_json::to_string(&parsed).unwrap(), "\"eu-1\"");
    assert!(serde_json::from_str::<DomainId>("\"EU\"").is_err());
}

#[test]
fn instants_saturate() {
    assert_eq!(UnixMs(5).plus(3), UnixMs(8));
    assert_eq!(UnixMs(u64::MAX).plus(1), UnixMs(u64::MAX));
    assert_eq!(UnixMs(8).since(UnixMs(5)), 3);
    assert_eq!(UnixMs(5).since(UnixMs(8)), 0);
}

#[test]
fn warm_key_texts_are_printable_ascii_of_a_canonical_keys_length() {
    let text = "boot:art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3:none:2x1024:native.1:std:l0011223344556677";
    let key = WarmKeyText::parse(text).unwrap();
    assert_eq!(key.as_str(), text);
    assert_eq!(key.to_string(), text);
    let longest = "k".repeat(MAX_WARM_KEY_TEXT_LEN);
    assert!(WarmKeyText::parse(&longest).is_ok());
    let too_long = "k".repeat(MAX_WARM_KEY_TEXT_LEN + 1);
    for text in ["", "a b", "a\nb", "é", too_long.as_str()] {
        assert!(WarmKeyText::parse(text).is_err(), "{text:?}");
    }
    let json = serde_json::to_string(&key).unwrap();
    assert_eq!(serde_json::from_str::<WarmKeyText>(&json).unwrap(), key);
    assert!(serde_json::from_str::<WarmKeyText>("\"a b\"").is_err());
}

#[test]
fn node_keys_name_an_incarnation() {
    let node = agentrun_identity::NodeId::parse("node-1").unwrap();
    let first = agentrun_identity::InstanceId::parse("0190f5a87c3e7d4a9b2c1234567890ab").unwrap();
    let second = agentrun_identity::InstanceId::parse("0190f5a97c3e7d4a9b2c1234567890ab").unwrap();
    let before = NodeKey::new(node.clone(), first);
    let after = NodeKey::new(node, second);
    assert_ne!(before, after);
    assert!(before < after);
    assert_eq!(
        before.to_string(),
        "node-1@0190f5a87c3e7d4a9b2c1234567890ab"
    );
}
