use super::*;

const GRANT: &str = "0123456789abcdef0123456789abcdef";

fn password_text() -> String {
    format!("Aa1!{}", "ab".repeat(32))
}

#[test]
fn a_grant_id_is_32_lowercase_hex_digits() {
    let id = GrantId::parse(GRANT).unwrap();
    assert_eq!(id.as_str(), GRANT);
    assert_eq!(id.to_string(), GRANT);
    assert_eq!(GRANT.parse::<GrantId>().unwrap(), id);
    for bad in [
        "",
        "0123456789abcdef0123456789abcde",
        "0123456789abcdef0123456789abcdef0",
        "0123456789ABCDEF0123456789abcdef",
        "0123456789abcdef0123456789abcdeg",
        "../../../../../../windows/system3",
    ] {
        assert!(GrantId::parse(bad).is_err(), "{bad}");
    }
    assert_eq!(
        GrantId::from_bytes([0xab; 16]).as_str(),
        "abababababababababababababababab"
    );
}

#[test]
fn a_password_has_its_prefix_and_256_bits() {
    let text = password_text();
    let password = DesktopPassword::parse(&text).unwrap();
    assert_eq!(password.expose(), text);
    assert!(!format!("{password:?}").contains("abab"));
    for bad in [
        "Aa1!".to_string(),
        format!("Aa1!{}", "ab".repeat(31)),
        format!("Aa1!{}", "AB".repeat(32)),
        format!("aa1!{}", "ab".repeat(32)),
        format!("Aa1!{}0", "ab".repeat(32)),
    ] {
        assert!(DesktopPassword::parse(&bad).is_err(), "{bad}");
    }
    let made = DesktopPassword::from_entropy([0xab; 32]);
    assert_eq!(made, password);
}

#[test]
fn a_grant_round_trips_and_refuses_what_its_schema_refuses() {
    let json = format!(
        r#"{{"sandbox_id":"sbx","grant_id":"{GRANT}","password":"{}"}}"#,
        password_text()
    );
    let grant: DesktopGrant = serde_json::from_str(&json).unwrap();
    assert_eq!(grant.grant_id.as_str(), GRANT);
    assert_eq!(serde_json::to_string(&grant).unwrap(), json);
    assert!(!format!("{grant:?}").contains("abab"));

    let unknown = json.replace("\"sandbox_id\"", "\"extra\":1,\"sandbox_id\"");
    assert!(serde_json::from_str::<DesktopGrant>(&unknown).is_err());
    let missing = format!(r#"{{"sandbox_id":"sbx","grant_id":"{GRANT}"}}"#);
    assert!(serde_json::from_str::<DesktopGrant>(&missing).is_err());
    let weak = json.replace("Aa1!", "Bb2@");
    assert!(serde_json::from_str::<DesktopGrant>(&weak).is_err());
}

#[test]
fn a_pin_is_the_sha256_of_the_certificate() {
    let der = b"certificate bytes";
    let pin = CertificatePin::of_certificate(der);
    assert!(pin.matches(der));
    assert!(!pin.matches(b"another certificate"));
    let text = pin.to_hex();
    assert_eq!(text.len(), 64);
    assert_eq!(CertificatePin::parse(&text).unwrap(), pin);
    assert_eq!(text.parse::<CertificatePin>().unwrap(), pin);
    assert_eq!(pin.to_string(), text);
    assert_eq!(CertificatePin::from(*pin.bytes()), pin);
    assert_eq!(serde_json::to_string(&pin).unwrap(), format!("\"{text}\""));
    assert!(CertificatePin::parse(&text.to_uppercase()).is_err());
    assert!(CertificatePin::parse(&text[1..]).is_err());
    assert!(serde_json::from_str::<CertificatePin>("\"00\"").is_err());
}
