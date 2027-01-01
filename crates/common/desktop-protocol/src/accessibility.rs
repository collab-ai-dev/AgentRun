//! The macOS accessibility helper's requests and answers.
//!
//! A request names an element by its path: the application's process and each child's index from
//! the application's element down, with the role the element had when it was read. The helper
//! resolves the path again and refuses it when the element there has another role.

use serde::{Deserialize, Serialize};
use snafu::ensure;

use crate::bounds::{
    MAX_CHORDS, MAX_ELEMENT_TEXT_CHARS, MAX_SCROLL_PIXELS, MAX_TREE_DEPTH, MAX_TREE_ELEMENTS,
    MAX_TYPED_CHARS,
};
use crate::codec::{Bounded, required};
use crate::error::{AnswerMismatchSnafu, OutOfBoundsSnafu, Result};

/// Where an element is: its application's process, each child's index from the application's
/// element down, and the role the element had.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElementPath {
    /// The application's process ID.
    pub application: i32,
    /// Each child's index, from the application's element down; empty for the application's own.
    pub indexes: Vec<u32>,
    /// The role the element had when the path was read (`AXButton`).
    pub role: String,
}

/// A named key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamedKey {
    Return,
    Tab,
    Space,
    Delete,
    ForwardDelete,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

/// A key that types one character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterKey {
    /// The character: exactly one.
    pub character: char,
}

/// The key of a chord: a named key or one character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Key {
    Named(NamedKey),
    Character(CharacterKey),
}

/// A modifier held through a chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    Command,
    Shift,
    Option,
    Control,
}

/// One key pressed with its modifiers held.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chord {
    pub key: Key,
    pub modifiers: Vec<Modifier>,
}

/// A request to the one-shot macOS accessibility helper.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum AccessibilityRequest {
    /// Reads an application's elements depth first, under a depth and an element count.
    Tree {
        /// The application's process; `null` for the frontmost application.
        #[serde(deserialize_with = "required")]
        application: Option<i32>,
        /// The deepest level read; the application's own element is level 0.
        depth: u8,
        /// The most elements answered.
        elements: u16,
    },
    /// Finds the element at a screen point.
    ElementAt {
        /// Screen points.
        x: f64,
        /// Screen points.
        y: f64,
    },
    /// `AXPress`.
    Press { element: ElementPath },
    /// Sets `AXValue`.
    SetValue { element: ElementPath, value: String },
    /// Makes the element's application frontmost, then sets `AXFocused`.
    Focus { element: ElementPath },
    /// Posts the text as Unicode key events, then each chord.
    Keys { text: String, chords: Vec<Chord> },
    /// Turns the wheel where the pointer is, in pixels. The pointer route turns it so, once it
    /// has placed the pointer: macOS scrolls a tenth of a line for a turn of the VM's mouse.
    Scroll {
        /// Towards the top.
        up: i32,
        /// Towards the right.
        right: i32,
    },
}

impl Bounded for AccessibilityRequest {
    fn check(&self) -> Result<()> {
        let what = "an accessibility request";
        match self {
            AccessibilityRequest::Tree {
                depth, elements, ..
            } => {
                ensure!(
                    *depth <= MAX_TREE_DEPTH,
                    OutOfBoundsSnafu {
                        what,
                        reason: format!("a depth of {depth} is over {MAX_TREE_DEPTH}"),
                    }
                );
                ensure!(
                    (1..=MAX_TREE_ELEMENTS).contains(elements),
                    OutOfBoundsSnafu {
                        what,
                        reason: format!(
                            "{elements} elements are not between 1 and {MAX_TREE_ELEMENTS}"
                        ),
                    }
                );
            }
            AccessibilityRequest::ElementAt { x, y } => ensure!(
                x.is_finite() && y.is_finite(),
                OutOfBoundsSnafu {
                    what,
                    reason: "a point is not finite",
                }
            ),
            AccessibilityRequest::Keys { text, chords } => {
                let typed = text.chars().count();
                ensure!(
                    typed <= MAX_TYPED_CHARS,
                    OutOfBoundsSnafu {
                        what,
                        reason: format!("{typed} characters are over {MAX_TYPED_CHARS}"),
                    }
                );
                ensure!(
                    chords.len() <= MAX_CHORDS,
                    OutOfBoundsSnafu {
                        what,
                        reason: format!("{} chords are over {MAX_CHORDS}", chords.len()),
                    }
                );
            }
            AccessibilityRequest::Scroll { up, right } => {
                let most = MAX_SCROLL_PIXELS.unsigned_abs();
                let turns = [up, right].map(|turn| turn.unsigned_abs());
                ensure!(
                    turns != [0, 0] && turns.iter().all(|turn| *turn <= most),
                    OutOfBoundsSnafu {
                        what,
                        reason: format!(
                            "a scroll of {up} pixels up and {right} to the right is not 1 to \
                             {MAX_SCROLL_PIXELS} either way"
                        ),
                    }
                );
            }
            AccessibilityRequest::Press { .. }
            | AccessibilityRequest::SetValue { .. }
            | AccessibilityRequest::Focus { .. } => {}
        }
        Ok(())
    }
}

impl AccessibilityRequest {
    /// The request's operation, as the contract names it.
    pub fn operation(&self) -> &'static str {
        match self {
            AccessibilityRequest::Tree { .. } => "tree",
            AccessibilityRequest::ElementAt { .. } => "element_at",
            AccessibilityRequest::Press { .. } => "press",
            AccessibilityRequest::SetValue { .. } => "set_value",
            AccessibilityRequest::Focus { .. } => "focus",
            AccessibilityRequest::Keys { .. } => "keys",
            AccessibilityRequest::Scroll { .. } => "scroll",
        }
    }

    /// Whether the request only reads: one whose outcome is not known may be sent again.
    pub fn is_read(&self) -> bool {
        matches!(
            self,
            AccessibilityRequest::Tree { .. } | AccessibilityRequest::ElementAt { .. }
        )
    }

    /// Checks that `answer` is what this request is answered with: a tree read with its
    /// application's elements within the requested depth and count, an element for a point, and
    /// `done` for an action.
    pub fn check_answer(&self, answer: &AccessibilityAnswer) -> Result<()> {
        match (self, answer) {
            (
                AccessibilityRequest::Tree {
                    application: asked,
                    depth,
                    elements: most,
                },
                AccessibilityAnswer::Tree {
                    application,
                    elements,
                    ..
                },
            ) => {
                if let Some(asked) = asked {
                    ensure!(
                        *asked == application.pid,
                        AnswerMismatchSnafu {
                            reason: format!(
                                "the tree of process {} answers a read of {asked}",
                                application.pid
                            ),
                        }
                    );
                }
                ensure!(
                    elements.len() <= usize::from(*most),
                    AnswerMismatchSnafu {
                        reason: format!(
                            "{} elements answer a read of at most {most}",
                            elements.len()
                        ),
                    }
                );
                for element in elements {
                    ensure!(
                        element.path.application == application.pid,
                        AnswerMismatchSnafu {
                            reason: "an element belongs to another application".to_string(),
                        }
                    );
                    ensure!(
                        element.path.indexes.len() <= usize::from(*depth),
                        AnswerMismatchSnafu {
                            reason: format!("an element lies below the depth of {depth}"),
                        }
                    );
                }
                Ok(())
            }
            (AccessibilityRequest::ElementAt { .. }, AccessibilityAnswer::Element { .. }) => Ok(()),
            (
                AccessibilityRequest::Press { .. }
                | AccessibilityRequest::SetValue { .. }
                | AccessibilityRequest::Focus { .. }
                | AccessibilityRequest::Keys { .. }
                | AccessibilityRequest::Scroll { .. },
                AccessibilityAnswer::Done {},
            ) => Ok(()),
            (request, answer) => AnswerMismatchSnafu {
                reason: format!(
                    "`{}` is answered with `{}`",
                    request.operation(),
                    answer.kind()
                ),
            }
            .fail(),
        }
    }
}

/// An application a tree read reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Application {
    /// Its process ID.
    pub pid: i32,
    /// Its name, where it reports one.
    #[serde(deserialize_with = "required")]
    pub name: Option<String>,
}

/// An element's frame, in screen points as the guest's accessibility API reports them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One element, read with one batched attribute read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Element {
    /// Where it is, with its role.
    pub path: ElementPath,
    /// The name that its developer gave it, where there is one; cut to the text bound. It stays
    /// when a language or a window changes a title and a place, and two elements may share one.
    #[serde(deserialize_with = "required")]
    pub identifier: Option<String>,
    /// Its subrole; cut to the text bound.
    #[serde(deserialize_with = "required")]
    pub subrole: Option<String>,
    /// Its title; cut to the text bound.
    #[serde(deserialize_with = "required")]
    pub title: Option<String>,
    /// Its description; cut to the text bound.
    #[serde(deserialize_with = "required")]
    pub description: Option<String>,
    /// Its value as text; cut to the text bound.
    #[serde(deserialize_with = "required")]
    pub value: Option<String>,
    /// Its frame, where it has one.
    #[serde(deserialize_with = "required")]
    pub frame: Option<Frame>,
    pub enabled: bool,
    pub focused: bool,
    /// The actions it supports (`AXPress`).
    pub actions: Vec<String>,
    /// How many children it has, read or not.
    pub children: u32,
}

/// `text` cut to the bound of a text an element reports, at a character boundary.
pub fn cut_text(text: &str) -> &str {
    match text.char_indices().nth(MAX_ELEMENT_TEXT_CHARS) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

fn cut_owned(text: &mut Option<String>) {
    if let Some(text) = text {
        let end = cut_text(text).len();
        text.truncate(end);
    }
}

impl Element {
    /// Cuts every text the element reports to the bound, as a helper does before it answers.
    pub fn cut_texts(&mut self) {
        cut_owned(&mut self.identifier);
        cut_owned(&mut self.subrole);
        cut_owned(&mut self.title);
        cut_owned(&mut self.description);
        cut_owned(&mut self.value);
    }

    fn check(&self) -> Result<()> {
        for (name, text) in [
            ("identifier", &self.identifier),
            ("subrole", &self.subrole),
            ("title", &self.title),
            ("description", &self.description),
            ("value", &self.value),
        ] {
            if let Some(text) = text {
                let chars = text.chars().count();
                ensure!(
                    chars <= MAX_ELEMENT_TEXT_CHARS,
                    OutOfBoundsSnafu {
                        what: "an element",
                        reason: format!(
                            "its {name} is {chars} characters, over {MAX_ELEMENT_TEXT_CHARS}"
                        ),
                    }
                );
            }
        }
        if let Some(frame) = &self.frame {
            ensure!(
                [frame.x, frame.y, frame.width, frame.height]
                    .iter()
                    .all(|value| value.is_finite()),
                OutOfBoundsSnafu {
                    what: "an element",
                    reason: "its frame is not finite",
                }
            );
        }
        Ok(())
    }
}

/// The macOS helper's answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case", deny_unknown_fields)]
pub enum AccessibilityAnswer {
    /// A tree read: the elements depth first, and whether there was more.
    Tree {
        application: Application,
        elements: Vec<Element>,
        truncated: bool,
    },
    /// The element at a point.
    Element { element: Element },
    /// An action was done.
    Done {},
}

impl AccessibilityAnswer {
    /// The answer's kind, as the contract names it.
    pub fn kind(&self) -> &'static str {
        match self {
            AccessibilityAnswer::Tree { .. } => "tree",
            AccessibilityAnswer::Element { .. } => "element",
            AccessibilityAnswer::Done {} => "done",
        }
    }
}

impl Bounded for AccessibilityAnswer {
    fn check(&self) -> Result<()> {
        match self {
            AccessibilityAnswer::Tree { elements, .. } => {
                ensure!(
                    elements.len() <= usize::from(MAX_TREE_ELEMENTS),
                    OutOfBoundsSnafu {
                        what: "a tree read",
                        reason: format!("{} elements are over {MAX_TREE_ELEMENTS}", elements.len()),
                    }
                );
                elements.iter().try_for_each(Element::check)
            }
            AccessibilityAnswer::Element { element } => element.check(),
            AccessibilityAnswer::Done {} => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "accessibility.test.rs"]
mod tests;
