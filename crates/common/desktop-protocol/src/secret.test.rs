use super::*;

#[test]
fn a_secret_never_prints_its_text() {
    let secret = Secret::new("Aa1!hunter2");
    assert_eq!(format!("{secret:?}"), "<redacted>");
    assert_eq!(secret.expose(), "Aa1!hunter2");
    assert_eq!(secret.len(), 11);
    assert!(!secret.is_empty());
    assert!(Secret::default().is_empty());
}

#[test]
fn a_secret_is_plain_json_text() {
    let secret: Secret = serde_json::from_str("\"ticket\"").unwrap();
    assert_eq!(secret.expose(), "ticket");
    assert_eq!(serde_json::to_string(&secret).unwrap(), "\"ticket\"");
    assert!(serde_json::from_str::<Secret>("7").is_err());
}

#[test]
fn wipe_empties_the_text() {
    let mut text = String::from("password");
    wipe(&mut text);
    assert!(text.is_empty());
}
