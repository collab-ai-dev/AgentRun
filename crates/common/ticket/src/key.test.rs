use super::*;

use crate::issuer::TicketIssuer;

fn key(kid: &str, seed: u8) -> IssuerKey {
    TicketIssuer::new(KeyId::parse(kid).unwrap(), &[seed; 32]).issuer_key()
}

#[test]
fn a_key_id_is_1_to_128_characters_of_its_alphabet() {
    for text in ["k1", "a", "K.e_y-9", &"x".repeat(KID_MAX_LEN)] {
        assert_eq!(KeyId::parse(text).unwrap().as_str(), text);
    }
    for text in [
        "",
        "k 1",
        "k/1",
        "k:1",
        "k+1",
        "ké",
        "k\n",
        &"x".repeat(KID_MAX_LEN + 1),
        &"x".repeat(300),
    ] {
        assert!(KeyId::parse(text).is_err(), "{text:?}");
    }
}

#[test]
fn a_key_id_compares_and_hashes_as_its_text() {
    let a = KeyId::parse("k1").unwrap();
    let mut map = AHashMap::new();
    map.insert(a, 7);
    assert_eq!(map.get("k1"), Some(&7));
    assert_eq!(map.get("k2"), None);
    assert_eq!(a, "k1".parse::<KeyId>().unwrap());
    assert_eq!(format!("{a} {a:?}"), "k1 KeyId(k1)");
}

#[test]
fn a_public_key_is_32_bytes_of_unpadded_base64url() {
    let k = key("k1", 1);
    let text = k.public_key_text();
    assert_eq!(text.len(), 43);
    assert_eq!(IssuerKey::parse("k1", &text).unwrap(), k);
    assert_eq!(
        IssuerKey::from_file_text("k1", &format!("  {text}\n")).unwrap(),
        k
    );
    assert!(IssuerKey::parse("k1", &format!("{text}=")).is_err());
    assert!(IssuerKey::parse("k1", &format!(" {text}")).is_err());
    assert!(IssuerKey::parse("k1", &text[..42]).is_err());
    assert!(IssuerKey::parse("k 1", &text).is_err());
}

#[test]
fn a_key_of_small_order_is_refused() {
    // The identity point (y = 1) and the point of order two (y = -1).
    let identity: [u8; 32] = std::array::from_fn(|i| u8::from(i == 0));
    let kid = KeyId::parse("weak").unwrap();
    assert!(matches!(
        IssuerKey::new(kid, &identity),
        Err(KeyError::InvalidPublicKey { .. })
    ));
    let mut minus_one = [0xffu8; 32];
    minus_one[0] = 0xec;
    minus_one[31] = 0x7f;
    assert!(IssuerKey::new(kid, &minus_one).is_err());
}

#[test]
fn a_key_set_finds_keys_by_their_id() {
    let set = KeySet::new([key("k1", 1), key("k2", 2)]).unwrap();
    assert_eq!(set.len(), 2);
    assert!(!set.is_empty());
    assert_eq!(set.get("k2"), Some(&key("k2", 2)));
    assert_eq!(set.find("k1").map(|(i, _)| i), Some(0));
    assert_eq!(set.at(1).map(|k| k.kid().as_str()), Some("k2"));
    assert!(set.get("k3").is_none());
    assert!(set.lists(&key("k1", 1)));
    assert!(!set.lists(&key("k1", 2)), "the same ID with another key");
    assert_eq!(set.iter().count(), 2);
}

#[test]
fn a_key_set_refuses_no_keys_and_a_repeated_id() {
    assert!(matches!(
        KeySet::new(Vec::new()),
        Err(KeyError::NoKeys { .. })
    ));
    assert!(matches!(
        KeySet::new([key("k1", 1), key("k1", 2)]),
        Err(KeyError::DuplicateKeyId { .. })
    ));
    // One public half under two IDs is two keys.
    assert!(KeySet::new([key("k1", 1), key("k2", 1)]).is_ok());
}

#[test]
fn key_sets_are_equal_in_any_order() {
    let a = KeySet::new([key("k1", 1), key("k2", 2)]).unwrap();
    let b = KeySet::new([key("k2", 2), key("k1", 1)]).unwrap();
    let c = KeySet::new([key("k1", 1)]).unwrap();
    let d = KeySet::new([key("k1", 1), key("k2", 3)]).unwrap();
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_ne!(a, d);
}

#[test]
fn debug_names_keys_by_their_public_half() {
    let text = format!("{:?}", KeySet::new([key("k1", 1)]).unwrap());
    assert!(text.contains("k1"), "{text}");
    assert!(text.contains(&key("k1", 1).public_key_text()), "{text}");
}
