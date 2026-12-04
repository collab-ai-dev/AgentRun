use super::*;

const POINT: &str = r#"{"x":10,"y":20}"#;

fn actions(list: &[&str]) -> String {
    format!(r#"{{"actions":[{}]}}"#, list.join(","))
}

#[test]
fn every_action_round_trips() {
    let json = actions(&[
        &format!(r#"{{"kind":"move","at":{POINT}}}"#),
        &format!(r#"{{"kind":"tap","at":{POINT},"button":"right"}}"#),
        &format!(r#"{{"kind":"drag","from":{POINT},"to":{{"x":65535,"y":0}}}}"#),
        &format!(r#"{{"kind":"wheel","at":{POINT},"notches":-20}}"#),
    ]);
    let request = PointerRequest::decode(json.as_bytes()).unwrap();
    assert_eq!(request.actions.len(), 4);
    assert_eq!(request.encode().unwrap(), json.as_bytes());
}

#[test]
fn a_tap_defaults_to_the_left_button() {
    let json = actions(&[&format!(r#"{{"kind":"tap","at":{POINT}}}"#)]);
    let request = PointerRequest::decode(json.as_bytes()).unwrap();
    assert_eq!(
        request.actions[0],
        PointerAction::Tap {
            at: ScreenPoint { x: 10, y: 20 },
            button: PointerButton::Left,
        }
    );
}

#[test]
fn the_action_count_is_1_to_32() {
    let one = format!(r#"{{"kind":"move","at":{POINT}}}"#);
    assert!(PointerRequest::decode(actions(&[]).as_bytes()).is_err());
    let full = vec![one.as_str(); 32];
    assert!(PointerRequest::decode(actions(&full).as_bytes()).is_ok());
    let over = vec![one.as_str(); 33];
    assert!(PointerRequest::decode(actions(&over).as_bytes()).is_err());
    let empty = PointerRequest { actions: vec![] };
    assert!(empty.encode().is_err());
}

#[test]
fn a_wheel_turns_1_to_20_notches_either_way() {
    for notches in [-20, -1, 1, 20] {
        let json = actions(&[&format!(
            r#"{{"kind":"wheel","at":{POINT},"notches":{notches}}}"#
        )]);
        assert!(PointerRequest::decode(json.as_bytes()).is_ok(), "{notches}");
    }
    for notches in ["0", "21", "-21", "128", "1.5"] {
        let json = actions(&[&format!(
            r#"{{"kind":"wheel","at":{POINT},"notches":{notches}}}"#
        )]);
        assert!(
            PointerRequest::decode(json.as_bytes()).is_err(),
            "{notches}"
        );
    }
}

#[test]
fn actions_refuse_what_their_schema_refuses() {
    for action in [
        r#"{"kind":"move","at":{"x":-1,"y":0}}"#.to_string(),
        r#"{"kind":"move","at":{"x":65536,"y":0}}"#.to_string(),
        r#"{"kind":"move","at":{"x":1}}"#.to_string(),
        r#"{"kind":"move","at":{"x":1,"y":1,"z":1}}"#.to_string(),
        format!(r#"{{"kind":"tap","at":{POINT},"button":"back"}}"#),
        format!(r#"{{"kind":"drag","from":{POINT}}}"#),
        format!(r#"{{"kind":"wheel","at":{POINT}}}"#),
        format!(r#"{{"kind":"hover","at":{POINT}}}"#),
        format!(r#"{{"kind":"move","at":{POINT},"button":"left"}}"#),
    ] {
        let json = actions(&[&action]);
        assert!(PointerRequest::decode(json.as_bytes()).is_err(), "{action}");
    }
    assert!(PointerRequest::decode(br#"{"actions":[],"extra":1}"#).is_err());
}
