//! The seven operations over an accessibility API and a keyboard, the same on every system so they
//! are tested against a scripted tree.
//!
//! - `tree` reads an application's elements depth first, one batched attribute read per
//!   element, down to the requested depth and up to the requested count, and says when there was
//!   more. A child that is one of its own ancestors is left out, and so is one that went away or
//!   does not answer, with what is below it: only the application itself must answer. A read that
//!   names no application reads the one whose window is in front.
//! - `element_at` finds the element at a screen point and its path: its parents up to the
//!   application, and each one's index among its parent's children.
//! - `press`, `set_value` and `focus` resolve the element again from its path, refuse it where the
//!   element there has another role than the path says, and act.
//! - `keys` posts the text, then each chord, and waits one interval after each stroke. `scroll`
//!   turns the wheel where the pointer is, and waits as long.
//!
//! Without the grant an operation needs, the helper refuses before it reads or posts anything.

use std::time::Duration;

use agentrun_desktop_protocol::bounds::{KEY_INTERVAL, MAX_TREE_DEPTH};
use agentrun_desktop_protocol::{
    AccessibilityAnswer, AccessibilityRequest, Application, Element, ElementPath, Frame,
};
use snafu::ensure;

use crate::error::{ElementSnafu, Error, NoGrantSnafu};
use crate::keys::{Stroke, plan};

/// The role of an application's own element.
pub const APPLICATION_ROLE: &str = "AXApplication";

/// The role of an element that reports none, as the system names it.
pub const UNKNOWN_ROLE: &str = "AXUnknown";

/// The deepest an element's path is followed up to its application.
const MAX_PATH_DEPTH: usize = MAX_TREE_DEPTH as usize;

/// How long a tree is read. Each element of an application that hangs costs one messaging
/// timeout, and the caller waits no longer than its own deadline for the answer.
const TREE_DEADLINE: Duration = Duration::from_secs(30);

/// The layer of an application's ordinary windows: the menu bar and the Dock lie above it, the
/// desktop below.
const WINDOW_LAYER: i64 = 0;

/// A window on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// The process that owns it.
    pub pid: i32,
    /// The layer it is on.
    pub layer: i64,
    /// Its owner's name.
    pub owner: Option<String>,
}

/// What one batched attribute read of an element answers. A text is at most the text bound's
/// characters; an attribute the element lacks is `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attributes<N> {
    pub role: Option<String>,
    pub identifier: Option<String>,
    pub subrole: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub value: Option<String>,
    pub frame: Option<Frame>,
    pub enabled: Option<bool>,
    pub focused: Option<bool>,
    /// One entry for each child, in its place; `None` for one that is no element.
    pub children: Vec<Option<N>>,
}

/// An accessibility API: the system's, or a scripted tree.
pub trait Accessibility {
    /// An element.
    type Node: Clone;

    /// Whether this process holds the Accessibility grant.
    fn trusted(&self) -> bool;

    /// The application element of process `pid`.
    fn application(&self, pid: i32) -> Result<Self::Node, Error>;

    /// The windows on the screen, front to back.
    fn windows(&self) -> Result<Vec<Window>, Error>;

    /// Whether the session on the screen is locked, as far as the system says.
    fn locked(&self) -> bool;

    /// How long the request has been served.
    fn elapsed(&self) -> Duration;

    /// One batched read of an element's attributes.
    fn read(&self, node: &Self::Node) -> Result<Attributes<Self::Node>, Error>;

    /// The actions an element supports.
    fn actions(&self, node: &Self::Node) -> Result<Vec<String>, Error>;

    /// An element's children, one entry for each in its place; `None` for one that is no
    /// element.
    fn children(&self, node: &Self::Node) -> Result<Vec<Option<Self::Node>>, Error>;

    /// An element's role.
    fn role(&self, node: &Self::Node) -> Result<Option<String>, Error>;

    /// An element's parent; `None` above an application.
    fn parent(&self, node: &Self::Node) -> Result<Option<Self::Node>, Error>;

    /// The process an element belongs to.
    fn pid(&self, node: &Self::Node) -> Result<i32, Error>;

    /// Whether two handles name the same element.
    fn same(&self, a: &Self::Node, b: &Self::Node) -> bool;

    /// The element at a screen point.
    fn element_at(&self, x: f64, y: f64) -> Result<Self::Node, Error>;

    /// Performs `AXPress`.
    fn press(&self, node: &Self::Node) -> Result<(), Error>;

    /// Sets `AXValue` to a text.
    fn set_value(&self, node: &Self::Node, value: &str) -> Result<(), Error>;

    /// Makes an application frontmost.
    fn set_frontmost(&self, application: &Self::Node) -> Result<(), Error>;

    /// Sets `AXFocused`.
    fn set_focused(&self, node: &Self::Node) -> Result<(), Error>;
}

/// A keyboard and a wheel that post their events.
pub trait Keyboard {
    /// Whether this process holds the PostEvent grant.
    fn allowed(&self) -> bool;

    /// Posts one stroke: its key down and key up.
    fn post(&self, stroke: &Stroke) -> Result<(), Error>;

    /// Posts one turn of the wheel, in pixels towards the top and the right.
    fn scroll(&self, up: i32, right: i32) -> Result<(), Error>;

    /// Waits after a stroke.
    fn pause(&self, interval: Duration);
}

/// Serves one request.
pub fn serve<A, K>(
    request: &AccessibilityRequest,
    accessibility: &A,
    keyboard: &K,
) -> Result<AccessibilityAnswer, Error>
where
    A: Accessibility,
    K: Keyboard,
{
    // What is posted needs another grant than what is asked of an application.
    let allowed = || {
        ensure!(keyboard.allowed(), NoGrantSnafu { grant: "PostEvent" });
        Ok::<_, Error>(())
    };
    match request {
        AccessibilityRequest::Keys { text, chords } => {
            allowed()?;
            for stroke in plan(text, chords) {
                keyboard.post(&stroke)?;
                // After the last one too: the caller's next click must not overtake it.
                keyboard.pause(KEY_INTERVAL);
            }
            return Ok(AccessibilityAnswer::Done {});
        }
        AccessibilityRequest::Scroll { up, right } => {
            allowed()?;
            keyboard.scroll(*up, *right)?;
            keyboard.pause(KEY_INTERVAL);
            return Ok(AccessibilityAnswer::Done {});
        }
        _ => {}
    }
    ensure!(
        accessibility.trusted(),
        NoGrantSnafu {
            grant: "Accessibility"
        }
    );
    let ax = accessibility;
    match request {
        AccessibilityRequest::Tree {
            application,
            depth,
            elements,
        } => tree(ax, *application, *depth, *elements),
        AccessibilityRequest::ElementAt { x, y } => element_at(ax, *x, *y),
        AccessibilityRequest::Press { element } => {
            ax.press(&resolve(ax, element)?)?;
            Ok(AccessibilityAnswer::Done {})
        }
        AccessibilityRequest::SetValue { element, value } => {
            ax.set_value(&resolve(ax, element)?, value)?;
            Ok(AccessibilityAnswer::Done {})
        }
        AccessibilityRequest::Focus { element } => {
            let node = resolve(ax, element)?;
            ax.set_frontmost(&ax.application(element.application)?)?;
            ax.set_focused(&node)?;
            Ok(AccessibilityAnswer::Done {})
        }
        AccessibilityRequest::Keys { .. } | AccessibilityRequest::Scroll { .. } => {
            Ok(AccessibilityAnswer::Done {})
        }
    }
}

/// The element an answer reports, from its read.
fn element<N>(
    attributes: Attributes<N>,
    actions: Vec<String>,
    application: i32,
    indexes: Vec<u32>,
) -> (Element, Vec<Option<N>>) {
    let Attributes {
        role,
        identifier,
        subrole,
        title,
        description,
        value,
        frame,
        enabled,
        focused,
        children,
    } = attributes;
    let mut element = Element {
        path: ElementPath {
            application,
            indexes,
            role: role.unwrap_or_else(|| UNKNOWN_ROLE.to_string()),
        },
        identifier,
        subrole,
        title,
        description,
        value,
        frame: frame.filter(|frame| {
            [frame.x, frame.y, frame.width, frame.height]
                .iter()
                .all(|value| value.is_finite())
        }),
        // An element that does not report `AXEnabled` (a text, a group) is not disabled.
        enabled: enabled.unwrap_or(true),
        focused: focused.unwrap_or(false),
        actions,
        children: u32::try_from(children.len()).unwrap_or(u32::MAX),
    };
    element.cut_texts();
    (element, children)
}

struct Walk<'a, A: Accessibility> {
    ax: &'a A,
    application: i32,
    depth: u8,
    most: usize,
    elements: Vec<Element>,
    truncated: bool,
}

impl<A: Accessibility> Walk<'_, A> {
    /// Takes `node` and, above the depth, reads its children, while the count and the deadline
    /// allow.
    fn visit(
        &mut self,
        node: &A::Node,
        attributes: Attributes<A::Node>,
        indexes: Vec<u32>,
        ancestors: &mut Vec<A::Node>,
    ) {
        let level = indexes.len();
        let actions = self.ax.actions(node).unwrap_or_default();
        let (element, children) = element(attributes, actions, self.application, indexes);
        let indexes = element.path.indexes.clone();
        self.elements.push(element);
        if children.is_empty() {
            return;
        }
        if level >= usize::from(self.depth) {
            self.truncated = true;
            return;
        }
        ancestors.push(node.clone());
        for (index, child) in children.iter().enumerate() {
            let Some(child) = child else {
                continue;
            };
            if ancestors
                .iter()
                .any(|ancestor| self.ax.same(ancestor, child))
            {
                continue;
            }
            if self.elements.len() >= self.most || self.ax.elapsed() >= TREE_DEADLINE {
                self.truncated = true;
                break;
            }
            // Menus and pages change while they are read: what went away is left out, and its
            // siblings keep their places.
            let Ok(attributes) = self.ax.read(child) else {
                continue;
            };
            let mut path = indexes.clone();
            path.push(u32::try_from(index).unwrap_or(u32::MAX));
            self.visit(child, attributes, path, ancestors);
        }
        ancestors.pop();
    }
}

/// The application whose window is in front: the owner of the first ordinary window.
///
/// The system-wide element's focused application is not asked: that call answers a process
/// outside a user's session, as this one is, with an error every time.
///
/// A locked session shows no application's window either. That is an answer of its own: there may
/// well be an open one, and keys, which still go to the login window, can unlock the session.
fn frontmost<A: Accessibility>(ax: &A) -> Result<Window, Error> {
    ax.windows()?
        .into_iter()
        .find(|window| window.layer == WINDOW_LAYER)
        .ok_or_else(|| {
            let reason = match ax.locked() {
                true => "the session on the screen is locked: its password unlocks it",
                false => "no application has a window on the screen: open one, or name a process",
            };
            ElementSnafu { reason }.build()
        })
}

fn tree<A: Accessibility>(
    ax: &A,
    application: Option<i32>,
    depth: u8,
    most: u16,
) -> Result<AccessibilityAnswer, Error> {
    let (pid, owner) = match application {
        Some(pid) => (pid, None),
        None => frontmost(ax).map(|window| (window.pid, window.owner))?,
    };
    let root = ax.application(pid)?;
    let attributes = ax.read(&root)?;
    let name = owner.or_else(|| attributes.title.clone());
    let mut walk = Walk {
        ax,
        application: pid,
        depth,
        most: usize::from(most),
        elements: Vec::new(),
        truncated: false,
    };
    walk.visit(&root, attributes, Vec::new(), &mut Vec::new());
    Ok(AccessibilityAnswer::Tree {
        application: Application { pid, name },
        elements: walk.elements,
        truncated: walk.truncated,
    })
}

/// The element a path names, refused where it is gone or its role changed.
fn resolve<A: Accessibility>(ax: &A, path: &ElementPath) -> Result<A::Node, Error> {
    let mut node = ax.application(path.application)?;
    for (level, index) in path.indexes.iter().enumerate() {
        let children = ax.children(&node)?;
        node = usize::try_from(*index)
            .ok()
            .and_then(|index| children.get(index).cloned().flatten())
            .ok_or_else(|| {
                ElementSnafu {
                    reason: format!(
                        "the element at level {} has no child {index}: the interface changed",
                        level + 1
                    ),
                }
                .build()
            })?;
    }
    let role = ax.role(&node)?.unwrap_or_else(|| UNKNOWN_ROLE.to_string());
    ensure!(
        role == path.role,
        ElementSnafu {
            reason: format!(
                "the element at the path is `{role}`, not `{}`: the interface changed",
                path.role
            ),
        }
    );
    Ok(node)
}

fn element_at<A: Accessibility>(ax: &A, x: f64, y: f64) -> Result<AccessibilityAnswer, Error> {
    let found = ax.element_at(x, y)?;
    let pid = ax.pid(&found)?;
    // The chain from the element up to the topmost parent.
    let mut chain = vec![found.clone()];
    let mut current = found.clone();
    while let Some(parent) = ax.parent(&current)? {
        if chain.iter().any(|seen| ax.same(seen, &parent)) {
            break;
        }
        ensure!(
            chain.len() <= MAX_PATH_DEPTH,
            ElementSnafu {
                reason: "the element at the point lies too deep to name",
            }
        );
        chain.push(parent.clone());
        current = parent;
    }
    let application = ax.application(pid)?;
    let top = current;
    ensure!(
        ax.same(&top, &application),
        ElementSnafu {
            reason: "the element at the point is not reached from its application",
        }
    );
    let mut indexes = Vec::with_capacity(chain.len().saturating_sub(1));
    for pair in chain.windows(2).rev() {
        let (child, parent) = (&pair[0], &pair[1]);
        let index = ax
            .children(parent)?
            .iter()
            .position(|candidate| {
                candidate
                    .as_ref()
                    .is_some_and(|candidate| ax.same(candidate, child))
            })
            .ok_or_else(|| {
                ElementSnafu {
                    reason: "the element at the point is not among its parent's children",
                }
                .build()
            })?;
        indexes.push(u32::try_from(index).unwrap_or(u32::MAX));
    }
    let attributes = ax.read(&found)?;
    let actions = ax.actions(&found).unwrap_or_default();
    let (element, _) = element(attributes, actions, pid, indexes);
    Ok(AccessibilityAnswer::Element { element })
}

#[cfg(test)]
#[path = "serve.test.rs"]
mod tests;
