use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
const AT: i64 = 1_767_225_600;

fn key() -> ForwardingKey {
    ForwardingKey::new(&[42; 32])
}

fn metadata() -> ForwardedMetadata<'static> {
    ForwardedMetadata {
        at: AT,
        client: "203.0.113.7",
        scheme: ForwardedScheme::Https,
        sandbox_id: SANDBOX,
        port: 8080,
        method: "GET",
        path: "/api/items?x=1",
        host: "app.example.com",
        ticket: "atk1.e30.AA",
    }
}

#[test]
fn the_mac_is_hmac_sha256_over_ten_length_prefixed_fields() {
    let m = metadata();
    let mut reference = <Hmac<Sha256> as Mac>::new_from_slice(&[42; 32]).unwrap();
    for field in [
        "agentrun-forwarded-v1",
        "1767225600",
        "203.0.113.7",
        "https",
        SANDBOX,
        "8080",
        "GET",
        "/api/items?x=1",
        "app.example.com",
        "atk1.e30.AA",
    ] {
        reference.update(&(field.len() as u64).to_be_bytes());
        reference.update(field.as_bytes());
    }
    let expected: [u8; 32] = reference.finalize().into_bytes().into();
    assert_eq!(m.mac(&key()), expected);
    let signature = m.sign(&key());
    assert_eq!(signature.as_str().len(), 43);
    assert_eq!(decode_32(signature.as_str().as_bytes()), Some(expected));
}

#[test]
fn a_sealed_set_opens_within_the_bound_in_both_directions() {
    let m = metadata();
    let signature = m.sign(&key());
    for now in [AT - 30, AT - 1, AT, AT + 1, AT + 30] {
        m.verify(&key().into(), signature.as_str(), now, 30)
            .unwrap();
    }
    for now in [AT - 31, AT + 31, i64::MIN, i64::MAX] {
        let refused = m
            .verify(&key().into(), signature.as_str(), now, 30)
            .unwrap_err();
        assert!(
            matches!(refused, ForwardedError::OutOfTime { .. }),
            "{refused:?}"
        );
        assert_eq!(
            refused.data_plane_code(),
            DataPlaneCode::InvalidIngressRequest
        );
    }
    m.verify(&key().into(), signature.as_str(), AT, 0).unwrap();
    assert!(
        m.verify(&key().into(), signature.as_str(), AT + 1, 0)
            .is_err()
    );
}

#[test]
fn every_field_is_sealed() {
    let m = metadata();
    let signature = m.sign(&key());
    let changed = [
        ForwardedMetadata { at: AT + 1, ..m },
        ForwardedMetadata {
            client: "203.0.113.8",
            ..m
        },
        ForwardedMetadata {
            scheme: ForwardedScheme::Http,
            ..m
        },
        ForwardedMetadata {
            sandbox_id: "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v8-n9x8y7w6",
            ..m
        },
        ForwardedMetadata { port: 8081, ..m },
        ForwardedMetadata {
            method: "POST",
            ..m
        },
        ForwardedMetadata {
            path: "/admin",
            ..m
        },
        ForwardedMetadata { host: "", ..m },
        ForwardedMetadata {
            ticket: "atk1.e30.AB",
            ..m
        },
    ];
    for other in changed {
        let refused = other
            .verify(&key().into(), signature.as_str(), AT, 30)
            .unwrap_err();
        assert!(
            matches!(refused, ForwardedError::BadMac { .. }),
            "{other:?}"
        );
    }
    let other_key = ForwardingKey::new(&[43; 32]);
    assert!(
        m.verify(&other_key.clone().into(), signature.as_str(), AT, 30)
            .is_err()
    );
}

#[test]
fn a_byte_cannot_move_between_fields() {
    // The length prefixes keep `GE` + `T/x` apart from `GET` + `/x`.
    let a = ForwardedMetadata {
        method: "GET",
        path: "/x",
        ..metadata()
    };
    let b = ForwardedMetadata {
        method: "GE",
        path: "T/x",
        ..metadata()
    };
    assert_ne!(a.mac(&key()), b.mac(&key()));
    let c = ForwardedMetadata {
        host: "",
        ticket: "app.example.comatk1.e30.AA",
        ..metadata()
    };
    assert_ne!(metadata().mac(&key()), c.mac(&key()));
}

#[test]
fn a_signature_is_43_characters_of_unpadded_base64url() {
    let m = metadata();
    let good = m.sign(&key());
    let text = good.as_str();
    for bad in [
        String::new(),
        text[..42].to_owned(),
        format!("{text}="),
        format!("{text}A"),
        text.replace(['_', '-'], "+"),
        format!(" {}", &text[1..]),
    ] {
        if bad == text {
            continue;
        }
        let refused = m.verify(&key().into(), &bad, AT, 30).unwrap_err();
        assert!(
            matches!(
                refused,
                ForwardedError::Malformed { .. } | ForwardedError::BadMac { .. }
            ),
            "{bad}: {refused:?}"
        );
    }
    let mut flipped = text.as_bytes().to_vec();
    flipped[0] = if flipped[0] == b'A' { b'B' } else { b'A' };
    let flipped = String::from_utf8(flipped).unwrap();
    assert!(matches!(
        m.verify(&key().into(), &flipped, AT, 30).unwrap_err(),
        ForwardedError::BadMac { .. }
    ));
}

#[test]
fn the_issue_time_is_plain_decimal() {
    assert_eq!(ForwardedMetadata::parse_at("1767225600").unwrap(), AT);
    assert_eq!(ForwardedMetadata::parse_at("0").unwrap(), 0);
    for bad in [
        "",
        "01767225600",
        "+1767225600",
        "-1",
        "1767225600 ",
        "1e9",
        "x",
    ] {
        assert!(
            matches!(
                ForwardedMetadata::parse_at(bad),
                Err(ForwardedError::Malformed { .. })
            ),
            "{bad:?}"
        );
    }
}

#[test]
fn the_scheme_is_http_or_https() {
    assert_eq!(
        ForwardedScheme::parse("http").unwrap(),
        ForwardedScheme::Http
    );
    assert_eq!(
        ForwardedScheme::parse("https").unwrap(),
        ForwardedScheme::Https
    );
    for bad in ["HTTP", "Https", "ws", "", "https "] {
        assert!(ForwardedScheme::parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(ForwardedScheme::Https.to_string(), "https");
}

#[test]
fn a_key_file_is_32_bytes_of_unpadded_base64url() {
    let text = String::from_utf8(encode_32(&[42; 32]).to_vec()).unwrap();
    let from_file = ForwardingKey::from_key_text(&format!("{text}\n")).unwrap();
    assert_eq!(metadata().mac(&from_file), metadata().mac(&key()));
    for bad in [String::new(), text[..42].to_owned(), format!("{text}=")] {
        assert!(matches!(
            ForwardingKey::from_key_text(&bad),
            Err(KeyError::InvalidForwardingKey { .. })
        ));
    }
}

#[test]
fn an_owner_opens_what_either_key_of_its_file_sealed() {
    let line = |byte: u8| String::from_utf8(encode_32(&[byte; 32]).to_vec()).unwrap();
    let (new, old, m) = (ForwardingKey::new(&[7; 32]), key(), metadata());
    let opened = |keys: &ForwardingKeys, key: &ForwardingKey| {
        m.verify(keys, m.sign(key).as_str(), AT, 30).ok()
    };
    let both = ForwardingKeys::from_key_text(&format!("{}\n\n {}\n", line(7), line(42))).unwrap();
    assert_eq!(opened(&both, &new), Some(SealedBy::First));
    assert_eq!(opened(&both, &old), Some(SealedBy::Second));
    assert_eq!(opened(&both, &ForwardingKey::new(&[8; 32])), None);
    let one = ForwardingKeys::from_key_text(&line(7)).unwrap();
    assert_eq!(opened(&one, &new), Some(SealedBy::First));
    assert_eq!(opened(&one, &old), None);

    let three = format!("{}\n{}\n{}", line(1), line(2), line(3));
    let twice = format!("{}\n{}\n", line(7), line(7));
    for (text, why) in [
        ("\n", "empty"),
        (&three, "more than two"),
        (&twice, "same key"),
    ] {
        let refused = ForwardingKeys::from_key_text(text).unwrap_err().to_string();
        assert!(refused.contains(why), "{refused}");
        assert!(!refused.contains(&line(7)), "a key in an error");
    }
    assert!(ForwardingKeys::from_key_text(&format!("{}\nshort", line(7))).is_err());
}

#[test]
fn debug_prints_neither_the_key_nor_the_ticket() {
    let text = format!("{:?} {:?}", key(), metadata());
    assert!(!text.contains("atk1"), "{text}");
    assert!(!text.contains("42"), "{text}");
    assert!(text.contains("203.0.113.7"), "{text}");
}
