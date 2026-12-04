use std::cell::RefCell;

use agentrun_desktop_protocol::{CharacterKey, Chord, Key, Modifier, NamedKey};

use super::*;
use crate::error::BusySnafu;
use crate::keys::StrokeKey;

/// One element of a scripted tree.
#[derive(Clone, Debug)]
struct FakeElement {
    pid: i32,
    role: &'static str,
    title: Option<String>,
    children: Vec<usize>,
    parent: Option<usize>,
    busy: bool,
}

/// A scripted accessibility tree; node 0 is the application of process 42.
#[derive(Debug)]
struct FakeTree {
    trusted: bool,
    elements: Vec<FakeElement>,
    at_point: Option<usize>,
    log: RefCell<Vec<String>>,
}

fn node(pid: i32, role: &'static str, title: &str, children: Vec<usize>) -> FakeElement {
    FakeElement {
        pid,
        role,
        title: Some(title.to_string()),
        children,
        parent: None,
        busy: false,
    }
}

impl FakeTree {
    /// 0 app ─ 1 window ─ 3 button
    ///       │          └ 4 text field
    ///       └ 2 menu bar ─ 5 menu item ─ (1, its own ancestor's sibling) and (0, its ancestor)
    fn new() -> FakeTree {
        let mut elements = vec![
            node(42, "AXApplication", "Finder", vec![1, 2]),
            node(42, "AXWindow", "Home", vec![3, 4]),
            node(42, "AXMenuBar", "", vec![5]),
            node(42, "AXButton", "OK", vec![]),
            node(42, "AXTextField", "Name", vec![]),
            node(42, "AXMenuItem", "File", vec![1, 0]),
        ];
        for parent in 0..elements.len() {
            for child in elements[parent].children.clone() {
                if elements[child].parent.is_none() && child != 0 {
                    elements[child].parent = Some(parent);
                }
            }
        }
        FakeTree {
            trusted: true,
            elements,
            at_point: Some(4),
            log: RefCell::new(Vec::new()),
        }
    }

    fn busy(&self, node: usize) -> Result<(), Error> {
        if self.elements[node].busy {
            return BusySnafu {
                action: "read an element",
            }
            .fail();
        }
        Ok(())
    }
}

impl Accessibility for FakeTree {
    type Node = usize;

    fn trusted(&self) -> bool {
        self.trusted
    }

    fn application(&self, pid: i32) -> Result<usize, Error> {
        if pid == 42 {
            Ok(0)
        } else {
            ElementSnafu {
                reason: format!("no process {pid}"),
            }
            .fail()
        }
    }

    fn frontmost(&self) -> Result<(i32, usize), Error> {
        Ok((42, 0))
    }

    fn read(&self, node: &usize) -> Result<Attributes<usize>, Error> {
        self.busy(*node)?;
        self.log.borrow_mut().push(format!("read {node}"));
        let element = &self.elements[*node];
        Ok(Attributes {
            role: Some(element.role.to_string()),
            title: element.title.clone(),
            enabled: (element.role == "AXButton").then_some(false),
            frame: Some(Frame {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            }),
            children: element.children.clone(),
            ..Attributes::default()
        })
    }

    fn actions(&self, node: &usize) -> Result<Vec<String>, Error> {
        Ok(if self.elements[*node].role == "AXButton" {
            vec!["AXPress".to_string()]
        } else {
            Vec::new()
        })
    }

    fn children(&self, node: &usize) -> Result<Vec<usize>, Error> {
        self.busy(*node)?;
        Ok(self.elements[*node].children.clone())
    }

    fn role(&self, node: &usize) -> Result<Option<String>, Error> {
        Ok(Some(self.elements[*node].role.to_string()))
    }

    fn parent(&self, node: &usize) -> Result<Option<usize>, Error> {
        Ok(self.elements[*node].parent)
    }

    fn pid(&self, node: &usize) -> Result<i32, Error> {
        Ok(self.elements[*node].pid)
    }

    fn same(&self, a: &usize, b: &usize) -> bool {
        a == b
    }

    fn element_at(&self, _x: f64, _y: f64) -> Result<usize, Error> {
        self.at_point.ok_or_else(|| {
            ElementSnafu {
                reason: "nothing there",
            }
            .build()
        })
    }

    fn press(&self, node: &usize) -> Result<(), Error> {
        self.log.borrow_mut().push(format!("press {node}"));
        Ok(())
    }

    fn set_value(&self, node: &usize, value: &str) -> Result<(), Error> {
        self.log.borrow_mut().push(format!("set {node} {value}"));
        Ok(())
    }

    fn set_frontmost(&self, application: &usize) -> Result<(), Error> {
        self.log
            .borrow_mut()
            .push(format!("frontmost {application}"));
        Ok(())
    }

    fn set_focused(&self, node: &usize) -> Result<(), Error> {
        self.log.borrow_mut().push(format!("focus {node}"));
        Ok(())
    }
}

#[derive(Debug, Default)]
struct FakeKeyboard {
    denied: bool,
    strokes: RefCell<Vec<Stroke>>,
    pauses: RefCell<Vec<Duration>>,
}

impl Keyboard for FakeKeyboard {
    fn allowed(&self) -> bool {
        !self.denied
    }

    fn post(&self, stroke: &Stroke) -> Result<(), Error> {
        self.strokes.borrow_mut().push(stroke.clone());
        Ok(())
    }

    fn pause(&self, interval: Duration) {
        self.pauses.borrow_mut().push(interval);
    }
}

fn tree_request(application: Option<i32>, depth: u8, elements: u16) -> AccessibilityRequest {
    AccessibilityRequest::Tree {
        application,
        depth,
        elements,
    }
}

fn path(indexes: Vec<u32>, role: &str) -> ElementPath {
    ElementPath {
        application: 42,
        indexes,
        role: role.to_string(),
    }
}

fn tree_of(answer: AccessibilityAnswer) -> (Application, Vec<Element>, bool) {
    match answer {
        AccessibilityAnswer::Tree {
            application,
            elements,
            truncated,
        } => (application, elements, truncated),
        other => panic!("not a tree: {other:?}"),
    }
}

#[test]
fn a_tree_read_goes_depth_first_and_leaves_out_ancestors() {
    let tree = FakeTree::new();
    let request = tree_request(Some(42), 64, 4096);
    let (application, elements, truncated) =
        tree_of(serve(&request, &tree, &FakeKeyboard::default()).unwrap());
    assert_eq!(application.pid, 42);
    assert_eq!(application.name.as_deref(), Some("Finder"));
    let paths: Vec<(Vec<u32>, String)> = elements
        .iter()
        .map(|element| (element.path.indexes.clone(), element.path.role.clone()))
        .collect();
    assert_eq!(
        paths,
        vec![
            (vec![], "AXApplication".to_string()),
            (vec![0], "AXWindow".to_string()),
            (vec![0, 0], "AXButton".to_string()),
            (vec![0, 1], "AXTextField".to_string()),
            (vec![1], "AXMenuBar".to_string()),
            (vec![1, 0], "AXMenuItem".to_string()),
            // The menu item's child 0 is the window, which is no ancestor of it.
            (vec![1, 0, 0], "AXWindow".to_string()),
            (vec![1, 0, 0, 0], "AXButton".to_string()),
            (vec![1, 0, 0, 1], "AXTextField".to_string()),
        ]
    );
    assert!(!truncated, "leaving out an ancestor is no truncation");
    let button = &elements[2];
    assert_eq!(button.actions, vec!["AXPress".to_string()]);
    assert!(!button.enabled);
    assert!(
        elements[1].enabled,
        "an element without AXEnabled is enabled"
    );
    assert_eq!(elements[5].children, 2);
    request.check_answer(&tree_of_answer(elements)).unwrap();
}

fn tree_of_answer(elements: Vec<Element>) -> AccessibilityAnswer {
    AccessibilityAnswer::Tree {
        application: Application {
            pid: 42,
            name: None,
        },
        elements,
        truncated: false,
    }
}

#[test]
fn a_tree_read_stops_at_its_depth_and_count_and_says_so() {
    let tree = FakeTree::new();
    let (_, elements, truncated) = tree_of(
        serve(
            &tree_request(None, 1, 4096),
            &tree,
            &FakeKeyboard::default(),
        )
        .unwrap(),
    );
    assert_eq!(elements.len(), 3);
    assert!(
        elements
            .iter()
            .all(|element| element.path.indexes.len() <= 1)
    );
    assert!(truncated);

    let (_, elements, truncated) =
        tree_of(serve(&tree_request(None, 64, 4), &tree, &FakeKeyboard::default()).unwrap());
    assert_eq!(elements.len(), 4);
    assert!(truncated);

    let (application, elements, truncated) =
        tree_of(serve(&tree_request(None, 64, 0), &tree, &FakeKeyboard::default()).unwrap());
    assert!(elements.is_empty());
    assert!(truncated);
    assert_eq!(application.name.as_deref(), Some("Finder"));
}

#[test]
fn an_application_that_does_not_answer_is_busy() {
    let mut tree = FakeTree::new();
    tree.elements[3].busy = true;
    let error = serve(
        &tree_request(Some(42), 64, 4096),
        &tree,
        &FakeKeyboard::default(),
    )
    .unwrap_err();
    assert_eq!(error.exit(), HelperExitAlias::Busy);
}

use agentrun_desktop_protocol::HelperExit as HelperExitAlias;

#[test]
fn without_the_grant_nothing_is_read() {
    let mut tree = FakeTree::new();
    tree.trusted = false;
    let error = serve(
        &tree_request(Some(42), 64, 4096),
        &tree,
        &FakeKeyboard::default(),
    )
    .unwrap_err();
    assert!(matches!(
        error,
        Error::NoGrant {
            grant: "Accessibility",
            ..
        }
    ));
    assert!(tree.log.borrow().is_empty());
    assert_eq!(error.exit(), HelperExitAlias::Refused);
}

#[test]
fn an_action_resolves_its_path_again_and_checks_the_role() {
    let tree = FakeTree::new();
    let keyboard = FakeKeyboard::default();
    let press = AccessibilityRequest::Press {
        element: path(vec![0, 0], "AXButton"),
    };
    assert_eq!(
        serve(&press, &tree, &keyboard).unwrap(),
        AccessibilityAnswer::Done {}
    );
    let set = AccessibilityRequest::SetValue {
        element: path(vec![0, 1], "AXTextField"),
        value: "hello".to_string(),
    };
    serve(&set, &tree, &keyboard).unwrap();
    let focus = AccessibilityRequest::Focus {
        element: path(vec![0, 1], "AXTextField"),
    };
    serve(&focus, &tree, &keyboard).unwrap();
    assert_eq!(
        *tree.log.borrow(),
        vec!["press 3", "set 4 hello", "frontmost 0", "focus 4"]
    );

    let moved = AccessibilityRequest::Press {
        element: path(vec![0, 1], "AXButton"),
    };
    let error = serve(&moved, &tree, &keyboard).unwrap_err();
    assert!(error.to_string().contains("`AXTextField`, not `AXButton`"));
    let gone = AccessibilityRequest::Press {
        element: path(vec![0, 7], "AXButton"),
    };
    assert!(matches!(
        serve(&gone, &tree, &keyboard).unwrap_err(),
        Error::Element { .. }
    ));
    assert_eq!(tree.log.borrow().len(), 4, "a refused path acts on nothing");
}

#[test]
fn the_element_at_a_point_carries_its_path() {
    let tree = FakeTree::new();
    let answer = serve(
        &AccessibilityRequest::ElementAt { x: 10.0, y: 20.0 },
        &tree,
        &FakeKeyboard::default(),
    )
    .unwrap();
    let AccessibilityAnswer::Element { element } = answer else {
        panic!("not an element: {answer:?}");
    };
    assert_eq!(element.path, path(vec![0, 1], "AXTextField"));
    assert_eq!(element.title.as_deref(), Some("Name"));
}

#[test]
fn keys_post_the_text_then_each_chord_one_stroke_per_interval() {
    let tree = FakeTree::new();
    let keyboard = FakeKeyboard::default();
    let request = AccessibilityRequest::Keys {
        text: "hé".to_string(),
        chords: vec![
            Chord {
                key: Key::Named(NamedKey::Return),
                modifiers: vec![],
            },
            Chord {
                key: Key::Character(CharacterKey { character: 'c' }),
                modifiers: vec![Modifier::Command],
            },
        ],
    };
    assert_eq!(
        serve(&request, &tree, &keyboard).unwrap(),
        AccessibilityAnswer::Done {}
    );
    let strokes = keyboard.strokes.borrow();
    assert_eq!(strokes.len(), 4);
    assert_eq!(strokes[0].key, StrokeKey::Text(vec![u16::from(b'h')]));
    assert_eq!(strokes[1].key, StrokeKey::Text(vec![0xE9]));
    assert_eq!(strokes[2].key, StrokeKey::Code(0x24));
    assert_eq!(strokes[3].key, StrokeKey::Code(0x08));
    assert!(strokes[3].modifiers.command);
    assert_eq!(*keyboard.pauses.borrow(), vec![KEY_INTERVAL; 3]);
    assert!(tree.log.borrow().is_empty(), "keys read no element");
}

#[test]
fn keys_without_the_post_event_grant_post_nothing() {
    let keyboard = FakeKeyboard {
        denied: true,
        ..FakeKeyboard::default()
    };
    let request = AccessibilityRequest::Keys {
        text: "x".to_string(),
        chords: vec![],
    };
    let error = serve(&request, &FakeTree::new(), &keyboard).unwrap_err();
    assert!(matches!(
        error,
        Error::NoGrant {
            grant: "PostEvent",
            ..
        }
    ));
    assert!(keyboard.strokes.borrow().is_empty());
}
