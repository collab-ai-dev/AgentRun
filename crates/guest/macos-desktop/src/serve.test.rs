use std::cell::{Cell, RefCell};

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
    /// Whether only its actions fail.
    has_no_actions: bool,
}

/// A scripted accessibility tree; node 0 is the application of process 42.
#[derive(Debug)]
struct FakeTree {
    trusted: bool,
    elements: Vec<FakeElement>,
    at_point: Option<usize>,
    log: RefCell<Vec<String>>,
    windows: Vec<Window>,
    locked: bool,
    /// The time served, and what each read adds to it.
    elapsed: Cell<Duration>,
    read_takes: Duration,
}

/// The child of a scripted element that is no element.
const NO_ELEMENT: usize = usize::MAX;

fn window(pid: i32, layer: i64, owner: &str) -> Window {
    Window {
        pid,
        layer,
        owner: Some(owner.to_string()),
    }
}

fn entries(children: &[usize]) -> Vec<Option<usize>> {
    children
        .iter()
        .map(|child| (*child != NO_ELEMENT).then_some(*child))
        .collect()
}

fn node(pid: i32, role: &'static str, title: &str, children: Vec<usize>) -> FakeElement {
    FakeElement {
        pid,
        role,
        title: Some(title.to_string()),
        children,
        parent: None,
        busy: false,
        has_no_actions: false,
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
            // The menu bar and the Dock are in front of every application.
            windows: vec![
                window(7, 25, "Control Center"),
                window(8, 20, "Dock"),
                window(42, 0, "The Finder"),
                window(9, 0, "Terminal"),
            ],
            locked: false,
            elapsed: Cell::default(),
            read_takes: Duration::ZERO,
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

    fn windows(&self) -> Result<Vec<Window>, Error> {
        Ok(self.windows.clone())
    }

    fn locked(&self) -> bool {
        self.locked
    }

    fn elapsed(&self) -> Duration {
        self.elapsed.get()
    }

    fn read(&self, node: &usize) -> Result<Attributes<usize>, Error> {
        self.elapsed.set(self.elapsed.get() + self.read_takes);
        self.busy(*node)?;
        self.log.borrow_mut().push(format!("read {node}"));
        let element = &self.elements[*node];
        Ok(Attributes {
            role: (!element.role.is_empty()).then(|| element.role.to_string()),
            title: element.title.clone(),
            identifier: element.title.as_ref().map(|title| format!("id-{title}")),
            enabled: (element.role == "AXButton").then_some(false),
            frame: Some(Frame {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            }),
            children: entries(&element.children),
            ..Attributes::default()
        })
    }

    fn actions(&self, node: &usize) -> Result<Vec<String>, Error> {
        if self.elements[*node].has_no_actions {
            return BusySnafu {
                action: "read an element's actions",
            }
            .fail();
        }
        Ok(if self.elements[*node].role == "AXButton" {
            vec!["AXPress".to_string()]
        } else {
            Vec::new()
        })
    }

    fn children(&self, node: &usize) -> Result<Vec<Option<usize>>, Error> {
        self.busy(*node)?;
        Ok(entries(&self.elements[*node].children))
    }

    fn role(&self, node: &usize) -> Result<Option<String>, Error> {
        let role = self.elements[*node].role;
        Ok((!role.is_empty()).then(|| role.to_string()))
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
    turns: RefCell<Vec<(i32, i32)>>,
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

    fn scroll(&self, up: i32, right: i32) -> Result<(), Error> {
        self.turns.borrow_mut().push((up, right));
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
}

fn paths_of(elements: &[Element]) -> Vec<Vec<u32>> {
    elements
        .iter()
        .map(|element| element.path.indexes.clone())
        .collect()
}

#[test]
fn a_read_of_no_named_application_reads_the_one_in_front() {
    let mut tree = FakeTree::new();
    let request = tree_request(None, 0, 1);
    let keyboard = FakeKeyboard::default();
    let (application, ..) = tree_of(serve(&request, &tree, &keyboard).unwrap());
    assert_eq!(application.pid, 42);
    assert_eq!(application.name.as_deref(), Some("The Finder"));
    let (_, elements, _) = tree_of(serve(&request, &tree, &keyboard).unwrap());
    assert_eq!(elements[0].identifier.as_deref(), Some("id-Finder"));

    // A desktop that has just started draws its background and has no window yet.
    tree.windows.truncate(2);
    tree.windows.push(window(42, -2_147_483_603, "Finder"));
    let error = serve(&request, &tree, &keyboard).unwrap_err();
    assert!(
        error.to_string().contains("no application has a window"),
        "{error}"
    );
    assert_eq!(error.exit(), HelperExitAlias::Refused, "not to be retried");

    // A locked session has none either, and says so.
    tree.locked = true;
    let error = serve(&request, &tree, &keyboard).unwrap_err();
    assert!(error.to_string().contains("is locked"), "{error}");
    assert_eq!(error.exit(), HelperExitAlias::Refused, "not to be retried");
    // Whoever knows the password can still type it.
    let keys = AccessibilityRequest::Keys {
        text: "password".to_string(),
        chords: Vec::new(),
    };
    serve(&keys, &tree, &keyboard).unwrap();
}

/// A page that redraws, or a menu that closes, while it is read.
#[test]
fn an_element_that_went_away_is_left_out_with_what_is_below_it() {
    let mut tree = FakeTree::new();
    tree.elements[1].busy = true;
    tree.elements[5].has_no_actions = true;
    let (_, elements, truncated) = tree_of(
        serve(
            &tree_request(Some(42), 64, 4096),
            &tree,
            &FakeKeyboard::default(),
        )
        .unwrap(),
    );
    // Those that stay keep the places by which an action finds them.
    assert_eq!(paths_of(&elements), [vec![], vec![1], vec![1, 0]]);
    assert!(!truncated);
}

#[test]
fn a_child_that_is_no_element_keeps_its_place() {
    let mut tree = FakeTree::new();
    tree.elements[1].children = vec![NO_ELEMENT, 3, 4];
    let keyboard = FakeKeyboard::default();
    let request = tree_request(Some(42), 2, 4);
    let (_, elements, _) = tree_of(serve(&request, &tree, &keyboard).unwrap());
    assert_eq!(
        paths_of(&elements),
        [vec![], vec![0], vec![0, 1], vec![0, 2]]
    );
    let press = |indexes| AccessibilityRequest::Press {
        element: path(indexes, "AXButton"),
    };
    serve(&press(vec![0, 1]), &tree, &keyboard).unwrap();
    assert_eq!(
        tree.log.borrow().last().map(String::as_str),
        Some("press 3")
    );
    assert!(serve(&press(vec![0, 0]), &tree, &keyboard).is_err());
    let at_point = AccessibilityRequest::ElementAt { x: 1.0, y: 1.0 };
    let AccessibilityAnswer::Element { element } = serve(&at_point, &tree, &keyboard).unwrap()
    else {
        panic!("not an element");
    };
    assert_eq!(element.path.indexes, [0, 2]);
}

/// Each element of an application that hangs costs one messaging timeout.
#[test]
fn a_tree_read_ends_at_its_deadline_with_what_it_has() {
    let mut tree = FakeTree::new();
    tree.read_takes = TREE_DEADLINE / 3;
    let (_, elements, truncated) = tree_of(
        serve(
            &tree_request(Some(42), 64, 4096),
            &tree,
            &FakeKeyboard::default(),
        )
        .unwrap(),
    );
    assert_eq!(elements.len(), 3);
    assert!(truncated);
}

#[test]
fn an_element_without_a_role_is_unknown_in_its_path_and_its_action() {
    let mut tree = FakeTree::new();
    tree.elements[3].role = "";
    let keyboard = FakeKeyboard::default();
    let request = tree_request(Some(42), 2, 3);
    let (_, elements, _) = tree_of(serve(&request, &tree, &keyboard).unwrap());
    assert_eq!(elements[2].path, path(vec![0, 0], "AXUnknown"));
    let press = AccessibilityRequest::Press {
        element: elements[2].path.clone(),
    };
    serve(&press, &tree, &keyboard).unwrap();
}

#[test]
fn an_element_deeper_than_a_path_goes_is_not_named() {
    let chain = |levels: usize| {
        let mut tree = FakeTree::new();
        tree.elements = (0..=levels)
            .map(|level| {
                let role = if level == 0 {
                    APPLICATION_ROLE
                } else {
                    "AXGroup"
                };
                let mut element = node(42, role, "", vec![]);
                if level < levels {
                    element.children = vec![level + 1];
                }
                element.parent = level.checked_sub(1);
                element
            })
            .collect();
        tree.at_point = Some(levels);
        let request = AccessibilityRequest::ElementAt { x: 1.0, y: 1.0 };
        serve(&request, &tree, &FakeKeyboard::default())
    };
    let deepest = usize::from(MAX_TREE_DEPTH);
    let AccessibilityAnswer::Element { element } = chain(deepest).unwrap() else {
        panic!("not an element");
    };
    assert_eq!(element.path.indexes.len(), deepest);
    assert!(chain(deepest + 1).is_err());
}

#[test]
fn an_application_that_does_not_answer_is_busy() {
    let mut tree = FakeTree::new();
    tree.elements[0].busy = true;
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
    let typed = |code, unit| StrokeKey::Text {
        code,
        units: vec![unit],
    };
    assert_eq!(strokes[0].key, typed(0x04, u16::from(b'h')));
    assert_eq!(strokes[1].key, typed(0, 0xE9));
    assert_eq!(strokes[2].key, StrokeKey::Code(0x24));
    assert_eq!(strokes[3].key, StrokeKey::Code(0x08));
    assert!(strokes[3].modifiers.command);
    // The last one too: a click that follows the answer must find the text typed.
    assert_eq!(*keyboard.pauses.borrow(), vec![KEY_INTERVAL; 4]);
    assert!(tree.log.borrow().is_empty(), "keys read no element");
}

#[test]
fn a_scroll_is_one_turn_of_the_wheel_and_its_pause() {
    // The wheel asks no application, and needs no grant for it.
    let mut tree = FakeTree::new();
    tree.trusted = false;
    let keyboard = FakeKeyboard::default();
    let request = AccessibilityRequest::Scroll {
        up: 50,
        right: -100,
    };
    assert_eq!(
        serve(&request, &tree, &keyboard).unwrap(),
        AccessibilityAnswer::Done {}
    );
    assert_eq!(*keyboard.turns.borrow(), [(50, -100)]);
    assert_eq!(*keyboard.pauses.borrow(), [KEY_INTERVAL]);
    let denied = FakeKeyboard {
        denied: true,
        ..FakeKeyboard::default()
    };
    assert!(serve(&request, &tree, &denied).is_err());
    assert!(denied.turns.borrow().is_empty());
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
