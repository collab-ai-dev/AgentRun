//! What a name under `/run/netns` stands for, and what a start does with it. A named namespace is
//! an empty file with the namespace bound over it, so a maker that ended between the two leaves a
//! file that opens and is no namespace, and one that cannot be read may be the hub of guests that
//! run: only a name that is not there, or such a file, is made anew.

/// What stands under a namespace's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// A network namespace; `is_own`: the one the node itself runs in.
    Namespace {
        /// Whether it is the node's own.
        is_own: bool,
    },
    /// Nothing.
    Missing,
    /// An empty file: its maker ended before it bound the namespace, or the host restarted.
    Unbound,
    /// Something else.
    Other,
}

/// What a start does with a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Opens the namespace.
    Open,
    /// Makes one; `removes` the file that is there first.
    Make {
        /// Whether an unbound file goes first.
        removes: bool,
    },
    /// Refuses, and says why.
    Refuse(&'static str),
}

/// What a start does with a name under which `found` stands.
pub fn step(found: Found) -> Step {
    match found {
        Found::Namespace { is_own: false } => Step::Open,
        Found::Namespace { is_own: true } => {
            Step::Refuse("it is the network namespace the node itself runs in")
        }
        Found::Missing => Step::Make { removes: false },
        Found::Unbound => Step::Make { removes: true },
        Found::Other => Step::Refuse("it is no network namespace"),
    }
}

#[cfg(test)]
#[path = "namespace.test.rs"]
mod tests;
