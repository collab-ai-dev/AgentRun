use serde_json::json;

use super::write;

fn canonical(value: serde_json::Value) -> Option<String> {
    let mut out = Vec::new();
    write(&value, &mut out)?;
    Some(String::from_utf8(out).unwrap())
}

#[test]
fn sorts_keys_by_byte_value_without_whitespace() {
    let value = json!({"b": [1, {"z": true, "a": null}], "a": "x\n\"é", "B": -1});
    assert_eq!(
        canonical(value).unwrap(),
        r#"{"B":-1,"a":"x\n\"é","b":[1,{"a":null,"z":true}]}"#
    );
}

#[test]
fn refuses_a_fraction() {
    assert_eq!(canonical(json!({"a": 1.5})), None);
}
