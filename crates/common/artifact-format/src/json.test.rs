use super::{Reader, Writer};
use crate::error::Refusal;

#[test]
fn keys_are_read_in_the_callers_order() {
    let mut r = Reader::new(br#"{"a":1,"b":"x"}"#).unwrap();
    let mut m = r.object().unwrap();
    r.key(&mut m, "a").unwrap();
    assert_eq!(r.u64().unwrap(), 1);
    r.key(&mut m, "b").unwrap();
    assert_eq!(r.str().unwrap(), "x");
    r.end_object(m).unwrap();
    r.finish().unwrap();
}

#[test]
fn a_key_out_of_order_is_refused() {
    let mut r = Reader::new(br#"{"b":1,"a":2}"#).unwrap();
    let mut m = r.object().unwrap();
    let error = r.key(&mut m, "a").unwrap_err();
    assert_eq!(error.refusal(), Refusal::Key);
}

#[test]
fn an_unknown_key_is_refused_at_the_end() {
    let mut r = Reader::new(br#"{"a":1,"z":2}"#).unwrap();
    let mut m = r.object().unwrap();
    r.key(&mut m, "a").unwrap();
    r.u64().unwrap();
    assert_eq!(r.end_object(m).unwrap_err().refusal(), Refusal::Key);
}

#[test]
fn whitespace_and_other_spellings_are_refused() {
    for text in [
        &br#"{ "a":1}"#[..],
        br#"{"a": 1}"#,
        br#"{"a":01}"#,
        br#"{"a":1.0}"#,
        br#"{"a":1e3}"#,
        br#"{"a":-1}"#,
    ] {
        let mut r = Reader::new(text).unwrap();
        let outcome = r.object().and_then(|mut m| {
            r.key(&mut m, "a")?;
            r.u64()?;
            r.end_object(m)
        });
        assert!(outcome.is_err(), "{}", String::from_utf8_lossy(text));
    }
}

#[test]
fn only_the_writers_escapes_are_read() {
    let mut r = Reader::new(br#""a\"b\\c\n\u001f""#).unwrap();
    assert_eq!(r.str().unwrap(), "a\"b\\c\n\u{1f}");
    for text in [
        &br#""\/""#[..],
        format!("\"\\{}0041\"", 'u').as_bytes(),
        br#""\u000a""#,
        br#""\u001F""#,
    ] {
        let mut r = Reader::new(text).unwrap();
        assert!(r.str().is_err(), "{}", String::from_utf8_lossy(text));
    }
}

#[test]
fn the_writer_and_reader_agree_on_every_control_character() {
    let text: String = (0u8..0x20).map(char::from).chain("é\"\\".chars()).collect();
    let mut w = Writer::new();
    w.str(&text);
    let bytes = w.into_bytes();
    let mut r = Reader::new(&bytes).unwrap();
    assert_eq!(r.str().unwrap(), text);
    r.finish().unwrap();
}

#[test]
fn the_writer_places_commas() {
    let mut w = Writer::new();
    w.begin_object();
    w.key("a");
    w.begin_array();
    for v in [0, 7, u64::MAX] {
        w.element();
        w.u64(v);
    }
    w.end_array();
    w.key("b");
    w.null();
    w.end_object();
    assert_eq!(
        w.as_bytes(),
        br#"{"a":[0,7,18446744073709551615],"b":null}"#
    );
}

#[test]
fn a_raw_value_keeps_its_text_and_refuses_a_repeated_key() {
    let mut r = Reader::new(br#"[{"x":[1,-2,"s",true,null]}]"#).unwrap();
    let mut e = r.array().unwrap();
    assert!(r.next_element(&mut e).unwrap());
    assert_eq!(r.raw_value().unwrap(), r#"{"x":[1,-2,"s",true,null]}"#);
    assert!(!r.next_element(&mut e).unwrap());
    let mut r = Reader::new(br#"{"x":1,"x":2}"#).unwrap();
    assert!(r.raw_value().is_err());
}
