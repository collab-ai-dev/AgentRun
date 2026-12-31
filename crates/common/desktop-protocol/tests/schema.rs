//! The frames against their JSON Schema: what the encoders write validates, what the schema
//! refuses the decoders refuse, and the bounds the schema carries are the crate's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_desktop_protocol::bounds::{
    DRAG_MS, HOLD_MS, MAX_SCROLL_PIXELS, MAX_SECTION_ERROR_CHARS, MAX_SECTION_OUTPUT_CHARS,
    MAX_TREE_DEPTH, MAX_TREE_ELEMENTS, MAX_WHEEL_NOTCHES, POINTER_ACTIONS,
    WINDOWS_DIAGNOSTIC_SECTIONS,
};
use agentrun_desktop_protocol::{
    AccessibilityAnswer, AccessibilityRequest, Application, BrowserDesktop, CertificateDescriptor,
    CertificatePin, CharacterKey, Chord, DesktopGrant, DesktopPassword, DesktopProxyAccess,
    DesktopRequest, DesktopState, Element, ElementPath, Frame, GrantId, Helper, HelperAnswer,
    HelperRequest, Key, Modifier, NamedKey, PointerAction, PointerButton, PointerRequest,
    ScreenPoint, Secret, WindowsDiagnosticSection, WindowsDiagnostics,
};
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};

fn schema() -> Value {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../specs/json/desktop.schema.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A validator of the subset of JSON Schema 2020-12 the desktop schema uses.
struct Validator {
    root: Value,
}

impl Validator {
    fn def(&self, name: &str) -> &Value {
        self.root["$defs"]
            .get(name)
            .unwrap_or_else(|| panic!("no $def {name}"))
    }

    fn valid(&self, name: &str, value: &Value) -> bool {
        self.check(self.def(name), value)
    }

    fn check(&self, schema: &Value, value: &Value) -> bool {
        let Some(schema) = schema.as_object() else {
            panic!("a schema that is not an object: {schema}");
        };
        for (keyword, rule) in schema {
            let ok = match keyword.as_str() {
                "$ref" => {
                    let name = rule.as_str().unwrap().trim_start_matches("#/$defs/");
                    self.check(self.def(name), value)
                }
                "type" => match rule.as_str().unwrap() {
                    "object" => value.is_object(),
                    "array" => value.is_array(),
                    "string" => value.is_string(),
                    "boolean" => value.is_boolean(),
                    "null" => value.is_null(),
                    "number" => value.is_number(),
                    "integer" => {
                        value.is_i64()
                            || value.is_u64()
                            || value.as_f64().is_some_and(|f| f.fract() == 0.0)
                    }
                    other => panic!("type {other}"),
                },
                "properties" => match value.as_object() {
                    Some(object) => rule.as_object().unwrap().iter().all(|(name, sub)| {
                        object.get(name).is_none_or(|field| self.check(sub, field))
                    }),
                    None => true,
                },
                "required" => match value.as_object() {
                    Some(object) => rule
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|name| object.contains_key(name.as_str().unwrap())),
                    None => true,
                },
                "additionalProperties" => {
                    assert_eq!(rule, &Value::Bool(false));
                    match value.as_object() {
                        Some(object) => {
                            let known = schema["properties"].as_object().unwrap();
                            object.keys().all(|key| known.contains_key(key))
                        }
                        None => true,
                    }
                }
                "oneOf" => {
                    rule.as_array()
                        .unwrap()
                        .iter()
                        .filter(|sub| self.check(sub, value))
                        .count()
                        == 1
                }
                "anyOf" => (rule.as_array().unwrap().iter()).any(|sub| self.check(sub, value)),
                "not" => !self.check(rule, value),
                "const" => value == rule,
                "enum" => rule.as_array().unwrap().contains(value),
                "minimum" => value.as_f64().is_none_or(|v| v >= rule.as_f64().unwrap()),
                "maximum" => value.as_f64().is_none_or(|v| v <= rule.as_f64().unwrap()),
                "minItems" => value
                    .as_array()
                    .is_none_or(|items| items.len() as u64 >= rule.as_u64().unwrap()),
                "maxItems" => value
                    .as_array()
                    .is_none_or(|items| items.len() as u64 <= rule.as_u64().unwrap()),
                "minLength" => value
                    .as_str()
                    .is_none_or(|text| text.chars().count() as u64 >= rule.as_u64().unwrap()),
                "maxLength" => value
                    .as_str()
                    .is_none_or(|text| text.chars().count() as u64 <= rule.as_u64().unwrap()),
                "pattern" => value
                    .as_str()
                    .is_none_or(|text| Regex::new(rule.as_str().unwrap()).unwrap().is_match(text)),
                "items" => value
                    .as_array()
                    .is_none_or(|items| items.iter().all(|item| self.check(rule, item))),
                "description" | "$comment" | "title" => true,
                other => panic!("the validator does not know {other}"),
            };
            if !ok {
                return false;
            }
        }
        true
    }
}

fn validator() -> Validator {
    Validator { root: schema() }
}

fn value_of<T: Serialize>(frame: &T) -> Value {
    serde_json::to_value(frame).unwrap()
}

const GRANT: &str = "0123456789abcdef0123456789abcdef";

fn grant() -> DesktopGrant {
    DesktopGrant {
        sandbox_id: "sbx".to_string(),
        grant_id: GrantId::parse(GRANT).unwrap(),
        password: DesktopPassword::from_entropy([7; 32]),
    }
}

fn path() -> ElementPath {
    ElementPath {
        application: 42,
        indexes: vec![0, 4_294_967_295],
        role: "AXButton".to_string(),
    }
}

fn element() -> Element {
    Element {
        path: path(),
        identifier: Some("_XCUI:CloseWindow".to_string()),
        subrole: Some("AXCloseButton".to_string()),
        title: None,
        description: Some("close".to_string()),
        value: None,
        frame: Some(Frame {
            x: 0.5,
            y: -3.0,
            width: 12.0,
            height: 12.0,
        }),
        enabled: true,
        focused: false,
        actions: vec!["AXPress".to_string()],
        children: 0,
    }
}

fn access() -> DesktopProxyAccess {
    DesktopProxyAccess {
        sandbox_id: "sbx".to_string(),
        data_plane_endpoint: "https://node.example:8443".to_string(),
        connect_ticket: Secret::new("atk1.a.b"),
        certificate_sha256: CertificatePin::of_certificate(b"cert"),
    }
}

#[test]
fn every_frame_the_crate_writes_validates_against_its_schema() {
    let v = validator();
    let samples: Vec<(&str, Value)> = vec![
        ("DesktopGrant", value_of(&grant())),
        (
            "DesktopRequest",
            value_of(&DesktopRequest::Open { grant: grant() }),
        ),
        (
            "DesktopRequest",
            value_of(&DesktopRequest::Inspect {
                grant_id: GrantId::parse(GRANT).unwrap(),
            }),
        ),
        (
            "DesktopRequest",
            value_of(&DesktopRequest::Close {
                grant_id: GrantId::parse(GRANT).unwrap(),
            }),
        ),
        (
            "DesktopRequest",
            value_of(&DesktopRequest::Fork {
                sandbox_id: "child".to_string(),
            }),
        ),
        (
            "DesktopDescriptor",
            value_of(&CertificateDescriptor {
                grant_id: GrantId::parse(GRANT).unwrap(),
                username: "agentrun".to_string(),
                state: DesktopState::Ready,
                port: std::num::NonZeroU16::new(3389).unwrap(),
                certificate_sha256: Some(CertificatePin::of_certificate(b"c")),
            }),
        ),
        (
            "DesktopDescriptor",
            value_of(&CertificateDescriptor {
                grant_id: GrantId::parse(GRANT).unwrap(),
                username: "agentrun".to_string(),
                state: DesktopState::Unclaimed,
                port: std::num::NonZeroU16::new(65535).unwrap(),
                certificate_sha256: None,
            }),
        ),
        ("DesktopProxyAccess", value_of(&access())),
        (
            "BrowserDesktop",
            value_of(&BrowserDesktop {
                access: access(),
                username: "agentrun".to_string(),
                password: Secret::new("Aa1!x"),
                ticket_expires_at: 1_800_000_000,
            }),
        ),
        (
            "AccessibilityRequest",
            value_of(&AccessibilityRequest::Tree {
                application: None,
                depth: MAX_TREE_DEPTH,
                elements: MAX_TREE_ELEMENTS,
            }),
        ),
        (
            "AccessibilityRequest",
            value_of(&AccessibilityRequest::Tree {
                application: Some(-7),
                depth: 0,
                elements: 1,
            }),
        ),
        (
            "AccessibilityRequest",
            value_of(&AccessibilityRequest::ElementAt { x: 1.5, y: 2.0 }),
        ),
        (
            "AccessibilityRequest",
            value_of(&AccessibilityRequest::Press { element: path() }),
        ),
        (
            "AccessibilityRequest",
            value_of(&AccessibilityRequest::SetValue {
                element: path(),
                value: "v".to_string(),
            }),
        ),
        (
            "AccessibilityRequest",
            value_of(&AccessibilityRequest::Focus { element: path() }),
        ),
        (
            "AccessibilityRequest",
            value_of(&AccessibilityRequest::Keys {
                text: "hello".to_string(),
                chords: vec![
                    Chord {
                        key: Key::Named(NamedKey::PageDown),
                        modifiers: vec![Modifier::Command, Modifier::Control],
                    },
                    Chord {
                        key: Key::Character(CharacterKey { character: 'é' }),
                        modifiers: vec![],
                    },
                ],
            }),
        ),
        (
            "AccessibilityRequest",
            value_of(&AccessibilityRequest::Scroll {
                up: 0,
                right: -MAX_SCROLL_PIXELS,
            }),
        ),
        (
            "AccessibilityAnswer",
            value_of(&AccessibilityAnswer::Tree {
                application: Application {
                    pid: 42,
                    name: Some("Finder".to_string()),
                },
                elements: vec![element()],
                truncated: false,
            }),
        ),
        (
            "AccessibilityAnswer",
            value_of(&AccessibilityAnswer::Element { element: element() }),
        ),
        (
            "AccessibilityAnswer",
            value_of(&AccessibilityAnswer::Done {}),
        ),
        (
            "PointerRequest",
            value_of(&PointerRequest {
                actions: vec![
                    PointerAction::Move {
                        at: ScreenPoint { x: 0, y: 0 },
                    },
                    PointerAction::Tap {
                        at: ScreenPoint { x: 1919, y: 1079 },
                        button: PointerButton::Middle,
                        hold_ms: Some(*HOLD_MS.end()),
                    },
                    PointerAction::Drag {
                        from: ScreenPoint { x: 1, y: 1 },
                        to: ScreenPoint { x: 65535, y: 65535 },
                        duration_ms: Some(*DRAG_MS.start()),
                    },
                    PointerAction::Wheel {
                        at: ScreenPoint { x: 5, y: 5 },
                        notches: -MAX_WHEEL_NOTCHES,
                        notches_right: 0,
                    },
                ],
            }),
        ),
        (
            "WindowsDiagnostics",
            value_of(&WindowsDiagnostics {
                version: 1,
                collected_utc: "2026-12-01T00:00:00Z".to_string(),
                sections: WINDOWS_DIAGNOSTIC_SECTIONS
                    .map(|name| WindowsDiagnosticSection {
                        name: name.to_string(),
                        output: "ok".to_string(),
                        error: None,
                        truncated: false,
                    })
                    .to_vec(),
            }),
        ),
    ];
    for (name, value) in samples {
        assert!(v.valid(name, &value), "{name}: {value}");
    }
}

/// Whether a decoder admits a document.
type Decoder = Box<dyn Fn(&Value) -> bool>;

/// Documents the schema refuses, each with the decoder that must refuse it too.
#[test]
fn every_document_the_schema_refuses_the_decoders_refuse() {
    let v = validator();
    let decode_request = |helper: Helper, value: &Value| {
        HelperRequest::decode(helper, value.to_string().as_bytes()).is_ok()
    };
    let decode_pointer =
        |value: &Value| PointerRequest::decode(value.to_string().as_bytes()).is_ok();
    let password = DesktopPassword::from_entropy([7; 32]).expose().to_string();
    let element_path = json!({"application": 1, "indexes": [], "role": "r"});
    let cases: Vec<(&str, Value, Decoder)> = vec![
        (
            "DesktopRequest",
            json!({"operation": "open", "grant": {"sandbox_id": "s", "grant_id": "abc", "password": password}}),
            Box::new(move |v| decode_request(Helper::Windows, v)),
        ),
        (
            "DesktopRequest",
            json!({"operation": "open", "grant": {"sandbox_id": "s", "grant_id": GRANT, "password": "weak"}}),
            Box::new(move |v| decode_request(Helper::Windows, v)),
        ),
        (
            "DesktopRequest",
            json!({"operation": "close", "grant_id": GRANT, "extra": 1}),
            Box::new(move |v| decode_request(Helper::Windows, v)),
        ),
        (
            "DesktopRequest",
            json!({"operation": "delete", "grant_id": GRANT}),
            Box::new(move |v| decode_request(Helper::Windows, v)),
        ),
        (
            "AccessibilityRequest",
            json!({"operation": "tree", "application": null, "depth": 65, "elements": 1}),
            Box::new(move |v| decode_request(Helper::MacOs, v)),
        ),
        (
            "AccessibilityRequest",
            json!({"operation": "tree", "application": null, "depth": 1, "elements": 4097}),
            Box::new(move |v| decode_request(Helper::MacOs, v)),
        ),
        (
            "AccessibilityRequest",
            json!({"operation": "tree", "depth": 1, "elements": 1}),
            Box::new(move |v| decode_request(Helper::MacOs, v)),
        ),
        (
            "AccessibilityRequest",
            json!({"operation": "tree", "application": 2_147_483_648_i64, "depth": 1, "elements": 1}),
            Box::new(move |v| decode_request(Helper::MacOs, v)),
        ),
        (
            "AccessibilityRequest",
            json!({"operation": "press", "element": {"application": 1, "indexes": [-1], "role": "r"}}),
            Box::new(move |v| decode_request(Helper::MacOs, v)),
        ),
        (
            "AccessibilityRequest",
            json!({"operation": "keys", "text": "", "chords": [{"key": {"character": "ab"}, "modifiers": []}]}),
            Box::new(move |v| decode_request(Helper::MacOs, v)),
        ),
        (
            "AccessibilityRequest",
            json!({"operation": "keys", "text": "", "chords": [{"key": "f1", "modifiers": []}]}),
            Box::new(move |v| decode_request(Helper::MacOs, v)),
        ),
        (
            "AccessibilityRequest",
            json!({"operation": "keys", "text": "", "chords": [{"key": "tab", "modifiers": ["meta"]}]}),
            Box::new(move |v| decode_request(Helper::MacOs, v)),
        ),
        (
            "AccessibilityRequest",
            json!({"operation": "focus", "element": element_path, "value": "x"}),
            Box::new(move |v| decode_request(Helper::MacOs, v)),
        ),
        (
            "PointerRequest",
            json!({"actions": []}),
            Box::new(decode_pointer),
        ),
        (
            "PointerRequest",
            json!({"actions": vec![json!({"kind": "move", "at": {"x": 1, "y": 1}}); 33]}),
            Box::new(decode_pointer),
        ),
        (
            "PointerRequest",
            json!({"actions": [{"kind": "wheel", "at": {"x": 1, "y": 1}, "notches": 0}]}),
            Box::new(decode_pointer),
        ),
        (
            "PointerRequest",
            json!({"actions": [{"kind": "wheel", "at": {"x": 1, "y": 1}, "notches": 21}]}),
            Box::new(decode_pointer),
        ),
        (
            "PointerRequest",
            json!({"actions": [{"kind": "move", "at": {"x": 65536, "y": 1}}]}),
            Box::new(decode_pointer),
        ),
        (
            "PointerRequest",
            json!({"actions": [{"kind": "tap", "at": {"x": 1, "y": 1}, "button": "back"}]}),
            Box::new(decode_pointer),
        ),
        (
            "DesktopProxyAccess",
            json!({"sandbox_id": "s", "data_plane_endpoint": "e", "connect_ticket": "t", "certificate_sha256": "AB"}),
            Box::new(|v| DesktopProxyAccess::decode(&v.to_string()).is_ok()),
        ),
        (
            "DesktopProxyAccess",
            json!({"sandbox_id": "s", "data_plane_endpoint": "e", "connect_ticket": "t"}),
            Box::new(|v| DesktopProxyAccess::decode(&v.to_string()).is_ok()),
        ),
    ];
    for (name, value, decodes) in cases {
        assert!(!v.valid(name, &value), "the schema admits {name}: {value}");
        assert!(!decodes(&value), "the decoder admits {name}: {value}");
    }
}

#[test]
fn every_answer_the_schema_admits_decodes() {
    let v = validator();
    let tree_request = HelperRequest::MacOs(AccessibilityRequest::Tree {
        application: Some(42),
        depth: 64,
        elements: 4096,
    });
    let answer = json!({
        "answer": "tree",
        "application": {"pid": 42, "name": null},
        "elements": [value_of(&element())],
        "truncated": true,
    });
    assert!(v.valid("AccessibilityAnswer", &answer));
    let decoded = tree_request
        .decode_answer(answer.to_string().as_bytes())
        .unwrap();
    let HelperAnswer::Accessibility(decoded) = decoded else {
        panic!("not an accessibility answer");
    };
    assert_eq!(value_of(&decoded), answer);
}

#[test]
fn the_bounds_the_schema_carries_are_the_crates() {
    let schema = schema();
    let defs = &schema["$defs"];
    let tree = &defs["AccessibilityRequest"]["oneOf"][0]["properties"];
    assert_eq!(tree["depth"]["maximum"], json!(MAX_TREE_DEPTH));
    assert_eq!(tree["elements"]["minimum"], json!(1));
    assert_eq!(tree["elements"]["maximum"], json!(MAX_TREE_ELEMENTS));
    let actions = &defs["PointerRequest"]["properties"]["actions"];
    assert_eq!(actions["minItems"], json!(POINTER_ACTIONS.start()));
    assert_eq!(actions["maxItems"], json!(POINTER_ACTIONS.end()));
    let whole = &defs["WindowsDiagnostics"]["properties"];
    assert_eq!(
        whole["version"]["const"],
        json!(WindowsDiagnostics::VERSION)
    );
    for bound in ["minItems", "maxItems"] {
        assert_eq!(
            whole["sections"][bound],
            json!(WINDOWS_DIAGNOSTIC_SECTIONS.len())
        );
    }
    let section = &defs["WindowsDiagnosticSection"]["properties"];
    assert_eq!(
        section["output"]["maxLength"],
        json!(MAX_SECTION_OUTPUT_CHARS)
    );
    assert_eq!(
        section["error"]["oneOf"][0]["maxLength"],
        json!(MAX_SECTION_ERROR_CHARS)
    );
    let notches = &defs["PointerAction"]["oneOf"][3]["properties"]["notches"];
    assert_eq!(notches["minimum"], json!(-MAX_WHEEL_NOTCHES));
    assert_eq!(notches["maximum"], json!(MAX_WHEEL_NOTCHES));
    assert_eq!(
        defs["ScreenPoint"]["properties"]["x"]["maximum"],
        json!(u16::MAX)
    );
    assert_eq!(
        defs["DesktopGrant"]["properties"]["grant_id"]["pattern"],
        json!("^[0-9a-f]{32}$")
    );
    assert_eq!(
        defs["DesktopGrant"]["properties"]["password"]["pattern"],
        json!("^Aa1![0-9a-f]{64}$")
    );
    assert_eq!(
        defs["DesktopProxyAccess"]["properties"]["certificate_sha256"]["pattern"],
        json!("^[0-9a-f]{64}$")
    );
}

#[test]
fn every_named_value_of_the_schema_is_the_crates() {
    let schema = schema();
    let defs = &schema["$defs"];
    let names = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    };
    for name in names(&defs["Key"]["oneOf"][0]["enum"]) {
        let key: Key = serde_json::from_value(json!(name)).unwrap();
        assert_eq!(value_of(&key), json!(name));
    }
    for name in names(&defs["Modifier"]["enum"]) {
        let modifier: Modifier = serde_json::from_value(json!(name)).unwrap();
        assert_eq!(value_of(&modifier), json!(name));
    }
    for name in names(&defs["DesktopState"]["enum"]) {
        let state: DesktopState = serde_json::from_value(json!(name)).unwrap();
        assert_eq!(value_of(&state), json!(name));
    }
    let operations: Vec<String> = defs["AccessibilityRequest"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|variant| {
            variant["properties"]["operation"]["const"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        operations,
        [
            "tree",
            "element_at",
            "press",
            "set_value",
            "focus",
            "keys",
            "scroll"
        ]
    );
    let operations: Vec<&str> = defs["DesktopRequest"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|variant| {
            variant["properties"]["operation"]["const"]
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(operations, ["open", "inspect", "close", "fork"]);
}

#[test]
fn the_schema_cites_no_design_page() {
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../specs/json/desktop.schema.json"),
    )
    .unwrap();
    assert!(!text.contains(".md"));
    assert!(!text.contains("Page:"));
}
