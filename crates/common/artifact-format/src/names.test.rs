use super::ObjectName;
use crate::json::{Reader, Writer};

const HEX: &str = "dac1d7cfa95021764849fd102524e141488c5e3a90f861dbb5a12d9ac8584f85";

#[test]
fn a_content_name_is_bare_hex_in_a_document() {
    let name = ObjectName::parse_document(HEX).unwrap();
    assert_eq!(name.to_string(), format!("sha256:{HEX}"));
    assert_eq!(ObjectName::parse(&name.to_string()).unwrap(), name);
    let mut w = Writer::new();
    name.write(&mut w);
    assert_eq!(w.as_bytes(), format!("\"{HEX}\"").as_bytes());
}

#[test]
fn an_assigned_name_round_trips_in_both_spellings() {
    let text = "uuid7-t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d";
    let name = ObjectName::parse_document(text).unwrap();
    assert_eq!(
        name.to_string(),
        "uuid7:t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d"
    );
    assert_eq!(ObjectName::parse(&name.to_string()).unwrap(), name);
    let mut w = Writer::new();
    name.write(&mut w);
    let bytes = w.into_bytes();
    assert_eq!(bytes, format!("\"{text}\"").into_bytes());
    let mut r = Reader::new(&bytes).unwrap();
    assert_eq!(ObjectName::read(&mut r).unwrap(), name);
}

#[test]
fn other_spellings_are_refused() {
    for text in [
        &HEX.to_uppercase()[..],
        &format!("sha256:{HEX}"),
        &HEX[..63],
        "uuid7-t0a1b2c3-01a22be779c04d9d9d9d9d9d9d9d9d9d",
        "uuid7:t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d",
    ] {
        assert!(ObjectName::parse_document(text).is_err(), "{text}");
    }
}
