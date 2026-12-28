use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
const UUID: &str = "0190f1e2d3c47a5b8c6d7e8f90a1b2c3";

fn text() -> String {
    format!("dv1-{SANDBOX}-{UUID}")
}

#[test]
fn an_id_prints_as_it_parsed() {
    let id = DiskVersionId::parse(&text()).unwrap();
    assert_eq!(id.to_string(), text());
    assert_eq!(id.sandbox().to_string(), SANDBOX);
    assert_eq!(id.uuid().to_string(), UUID);
    assert_eq!(id.tenant().as_str(), "t0a1b2c3");
    assert_eq!(id.tag().as_str(), "n9x8y7w6");
    assert_eq!(text().len(), DISK_VERSION_ID_LEN);
}

#[test]
fn an_id_of_its_parts_is_the_parsed_one() {
    let id = DiskVersionId::parse(&text()).unwrap();
    assert_eq!(DiskVersionId::new(id.sandbox(), id.uuid()), id);
}

#[test]
fn text_after_the_uuid_or_another_spelling_is_no_id() {
    let cases = [
        (format!("{} ", text()), Refusal::InvalidLength),
        (format!("{}a", text()), Refusal::InvalidLength),
        (format!("dv1-{SANDBOX}-"), Refusal::InvalidLength),
        (format!("dv2-{SANDBOX}-{UUID}"), Refusal::InvalidFormat),
        (
            format!("dv1-{SANDBOX}-{}", UUID.to_uppercase()),
            Refusal::InvalidCharacter,
        ),
        (
            format!("dv1-{SANDBOX}-0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3"),
            Refusal::InvalidLength,
        ),
        (SANDBOX.to_owned(), Refusal::InvalidLength),
    ];
    for (text, refusal) in cases {
        let error = DiskVersionId::parse(&text).unwrap_err();
        assert_eq!(error.refusal(), Some(refusal), "{text}");
    }
}

#[test]
fn an_id_round_trips_through_serde() {
    let id = DiskVersionId::parse(&text()).unwrap();
    let json = serde_json::to_string(&id).unwrap();
    assert_eq!(json, format!("\"{}\"", text()));
    assert_eq!(serde_json::from_str::<DiskVersionId>(&json).unwrap(), id);
}
