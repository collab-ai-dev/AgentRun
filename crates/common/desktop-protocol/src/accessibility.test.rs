use super::*;

fn request(json: &str) -> Result<AccessibilityRequest> {
    let request: AccessibilityRequest = serde_json::from_str(json).map_err(|error| {
        crate::error::JsonSnafu {
            what: "test request",
        }
        .into_error(error)
    })?;
    request.check()?;
    Ok(request)
}

use snafu::IntoError;

fn element(pid: i32, indexes: Vec<u32>) -> Element {
    Element {
        path: ElementPath {
            application: pid,
            indexes,
            role: "AXButton".to_string(),
        },
        identifier: Some("confirm".to_string()),
        subrole: None,
        title: Some("OK".to_string()),
        description: None,
        value: None,
        frame: Some(Frame {
            x: 1.5,
            y: 2.0,
            width: 30.0,
            height: 20.25,
        }),
        enabled: true,
        focused: false,
        actions: vec!["AXPress".to_string()],
        children: 0,
    }
}

#[test]
fn every_request_round_trips() {
    for json in [
        r#"{"operation":"tree","application":42,"depth":64,"elements":4096}"#,
        r#"{"operation":"tree","application":null,"depth":0,"elements":1}"#,
        r#"{"operation":"element_at","x":10.5,"y":20.0}"#,
        r#"{"operation":"press","element":{"application":42,"indexes":[0,3],"role":"AXButton"}}"#,
        r#"{"operation":"set_value","element":{"application":42,"indexes":[],"role":"AXTextField"},"value":"hello"}"#,
        r#"{"operation":"focus","element":{"application":-1,"indexes":[4294967295],"role":"AXWindow"}}"#,
        r#"{"operation":"keys","text":"héllo","chords":[{"key":"return","modifiers":[]},{"key":{"character":"c"},"modifiers":["command","shift"]}]}"#,
        r#"{"operation":"scroll","up":-1000,"right":0}"#,
    ] {
        let decoded = request(json).unwrap();
        assert_eq!(serde_json::to_string(&decoded).unwrap(), json);
        // What reads may be asked again when its answer is lost.
        let reads = ["tree", "element_at"].contains(&decoded.operation());
        assert_eq!(decoded.is_read(), reads, "{json}");
    }
}

#[test]
fn a_scroll_turns_and_stays_within_its_bound() {
    let scroll = |up: i32, right: i32| {
        request(&format!(
            r#"{{"operation":"scroll","up":{up},"right":{right}}}"#
        ))
        .is_ok()
    };
    assert!(scroll(50, 0) && scroll(0, -1_000) && scroll(1_000, 1_000));
    assert!(!scroll(0, 0) && !scroll(1_001, 0) && !scroll(1, i32::MIN));
}

#[test]
fn an_integer_point_decodes_as_a_number() {
    let decoded = request(r#"{"operation":"element_at","x":10,"y":20}"#).unwrap();
    assert_eq!(
        decoded,
        AccessibilityRequest::ElementAt { x: 10.0, y: 20.0 }
    );
}

#[test]
fn requests_refuse_what_their_bounds_refuse() {
    let long_text = format!(
        r#"{{"operation":"keys","text":"{}","chords":[]}}"#,
        "é".repeat(MAX_TYPED_CHARS + 1)
    );
    let chord = r#"{"key":"tab","modifiers":[]}"#;
    let many_chords = format!(
        r#"{{"operation":"keys","text":"","chords":[{}]}}"#,
        vec![chord; MAX_CHORDS + 1].join(",")
    );
    for json in [
        r#"{"operation":"tree","application":1,"depth":65,"elements":1}"#.to_string(),
        r#"{"operation":"tree","application":1,"depth":1,"elements":4097}"#.to_string(),
        r#"{"operation":"tree","application":1,"depth":-1,"elements":1}"#.to_string(),
        r#"{"operation":"tree","depth":1,"elements":1}"#.to_string(),
        r#"{"operation":"tree","application":2147483648,"depth":1,"elements":1}"#.to_string(),
        r#"{"operation":"tree","application":1,"depth":1.5,"elements":1}"#.to_string(),
        r#"{"operation":"press","element":{"application":1,"indexes":[-1],"role":"AXButton"}}"#
            .to_string(),
        r#"{"operation":"press","element":{"application":1,"indexes":[],"role":"r","extra":1}}"#
            .to_string(),
        r#"{"operation":"press"}"#.to_string(),
        r#"{"operation":"keys","text":"","chords":[{"key":{"character":"ab"},"modifiers":[]}]}"#
            .to_string(),
        r#"{"operation":"keys","text":"","chords":[{"key":{"character":""},"modifiers":[]}]}"#
            .to_string(),
        r#"{"operation":"keys","text":"","chords":[{"key":"f13","modifiers":[]}]}"#.to_string(),
        r#"{"operation":"keys","text":"","chords":[{"key":"tab","modifiers":["hyper"]}]}"#
            .to_string(),
        r#"{"operation":"keys","text":""}"#.to_string(),
        r#"{"operation":"scroll"}"#.to_string(),
        r#"{"operation":"focus","element":{"application":1,"indexes":[],"role":"r"},"x":1}"#
            .to_string(),
        long_text,
        many_chords,
    ] {
        assert!(request(&json).is_err(), "{json}");
    }
}

#[test]
fn the_bounds_themselves_are_admitted() {
    let text = format!(
        r#"{{"operation":"keys","text":"{}","chords":[]}}"#,
        "é".repeat(MAX_TYPED_CHARS)
    );
    assert!(request(&text).is_ok());
    let chord = r#"{"key":{"character":"é"},"modifiers":["option"]}"#;
    let chords = format!(
        r#"{{"operation":"keys","text":"","chords":[{}]}}"#,
        vec![chord; MAX_CHORDS].join(",")
    );
    assert!(request(&chords).is_ok());
}

#[test]
fn every_answer_round_trips() {
    let tree = AccessibilityAnswer::Tree {
        application: Application {
            pid: 42,
            name: Some("Finder".to_string()),
        },
        elements: vec![element(42, vec![]), element(42, vec![0, 1])],
        truncated: true,
    };
    let point = AccessibilityAnswer::Element {
        element: element(7, vec![2]),
    };
    for answer in [tree, point, AccessibilityAnswer::Done {}] {
        let json = serde_json::to_string(&answer).unwrap();
        let decoded: AccessibilityAnswer = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, answer);
        decoded.check().unwrap();
    }
    assert_eq!(
        serde_json::to_string(&AccessibilityAnswer::Done {}).unwrap(),
        r#"{"answer":"done"}"#
    );
}

#[test]
fn answers_refuse_unknown_fields_and_missing_nullable_ones() {
    for json in [
        r#"{"answer":"done","extra":1}"#,
        r#"{"answer":"finished"}"#,
        r#"{"answer":"tree","application":{"pid":1},"elements":[],"truncated":false}"#,
        r#"{"answer":"tree","application":{"pid":1,"name":null},"elements":[]}"#,
        r#"{"answer":"element","element":{"path":{"application":1,"indexes":[],"role":"r"},"subrole":null,"title":null,"description":null,"value":null,"enabled":true,"focused":false,"actions":[],"children":0}}"#,
        r#"{"answer":"element","element":{"path":{"application":1,"indexes":[],"role":"r"},"subrole":null,"title":null,"description":null,"value":null,"frame":null,"enabled":true,"focused":false,"actions":[],"children":-1}}"#,
    ] {
        assert!(
            serde_json::from_str::<AccessibilityAnswer>(json).is_err(),
            "{json}"
        );
    }
}

#[test]
fn an_answer_over_its_bounds_is_refused() {
    let mut long = element(1, vec![]);
    long.title = Some("x".repeat(MAX_ELEMENT_TEXT_CHARS + 1));
    assert!(
        AccessibilityAnswer::Element {
            element: long.clone()
        }
        .check()
        .is_err()
    );
    long.cut_texts();
    assert_eq!(
        long.title.as_deref().map(|t| t.chars().count()),
        Some(MAX_ELEMENT_TEXT_CHARS)
    );
    assert!(
        AccessibilityAnswer::Element { element: long }
            .check()
            .is_ok()
    );

    let many = AccessibilityAnswer::Tree {
        application: Application { pid: 1, name: None },
        elements: vec![element(1, vec![]); usize::from(MAX_TREE_ELEMENTS) + 1],
        truncated: true,
    };
    assert!(many.check().is_err());
}

#[test]
fn cut_text_cuts_at_a_character_boundary() {
    let text = "é".repeat(MAX_ELEMENT_TEXT_CHARS + 10);
    let cut = cut_text(&text);
    assert_eq!(cut.chars().count(), MAX_ELEMENT_TEXT_CHARS);
    assert_eq!(cut_text("short"), "short");
}

#[test]
fn an_answer_must_fit_its_request() {
    let tree_request = AccessibilityRequest::Tree {
        application: Some(42),
        depth: 1,
        elements: 2,
    };
    let fitting = AccessibilityAnswer::Tree {
        application: Application {
            pid: 42,
            name: None,
        },
        elements: vec![element(42, vec![]), element(42, vec![0])],
        truncated: true,
    };
    tree_request.check_answer(&fitting).unwrap();

    let too_deep = AccessibilityAnswer::Tree {
        application: Application {
            pid: 42,
            name: None,
        },
        elements: vec![element(42, vec![0, 0])],
        truncated: false,
    };
    assert!(tree_request.check_answer(&too_deep).is_err());
    let too_many = AccessibilityAnswer::Tree {
        application: Application {
            pid: 42,
            name: None,
        },
        elements: vec![element(42, vec![]); 3],
        truncated: false,
    };
    assert!(tree_request.check_answer(&too_many).is_err());
    let other_app = AccessibilityAnswer::Tree {
        application: Application { pid: 7, name: None },
        elements: vec![],
        truncated: false,
    };
    assert!(tree_request.check_answer(&other_app).is_err());
    let stray = AccessibilityAnswer::Tree {
        application: Application {
            pid: 42,
            name: None,
        },
        elements: vec![element(7, vec![])],
        truncated: false,
    };
    assert!(tree_request.check_answer(&stray).is_err());
    let frontmost = AccessibilityRequest::Tree {
        application: None,
        depth: 1,
        elements: 2,
    };
    frontmost.check_answer(&other_app).unwrap();

    let press = AccessibilityRequest::Press {
        element: element(1, vec![]).path,
    };
    press.check_answer(&AccessibilityAnswer::Done {}).unwrap();
    assert!(press.check_answer(&fitting).is_err());
    let at = AccessibilityRequest::ElementAt { x: 0.0, y: 0.0 };
    at.check_answer(&AccessibilityAnswer::Element {
        element: element(1, vec![]),
    })
    .unwrap();
    assert!(at.check_answer(&AccessibilityAnswer::Done {}).is_err());
}

#[test]
fn a_tree_read_asks_for_one_element_at_least() {
    for (elements, is_taken) in [
        (0, false),
        (1, true),
        (MAX_TREE_ELEMENTS, true),
        (MAX_TREE_ELEMENTS + 1, false),
    ] {
        let request = AccessibilityRequest::Tree {
            application: None,
            depth: 1,
            elements,
        };
        assert_eq!(request.check().is_ok(), is_taken, "{elements}");
    }
}
