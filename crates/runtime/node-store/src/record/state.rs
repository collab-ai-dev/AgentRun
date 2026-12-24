//! The node state of a sandbox row, by its stored name.

use std::fmt;

/// What a row costs the capacity ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChargeClass {
    /// Guest, overhead, disk and network slot.
    Full,
    /// Its disk alone.
    DiskOnly,
    /// Nothing.
    Nothing,
}

macro_rules! node_states {
    ($($(#[$meta:meta])* $variant:ident => $stored:literal, $short:literal;)*) => {
        /// A row's node state. The `state` column carries the stored (wire) name; three states
        /// have a short name that differs from it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum NodeState {
            $($(#[$meta])* $variant,)*
        }

        impl NodeState {
            /// Every state.
            pub const ALL: &'static [NodeState] = &[$(NodeState::$variant,)*];

            /// The stored (wire) name, which the `state` column and every query name.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(NodeState::$variant => $stored,)*
                }
            }

            /// The short name the design pages use.
            pub const fn short_name(self) -> &'static str {
                match self {
                    $(NodeState::$variant => $short,)*
                }
            }

            /// The state of a stored name.
            pub fn parse(stored: &str) -> Option<Self> {
                match stored {
                    $($stored => Some(NodeState::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

node_states! {
    /// A boot is starting.
    Creating => "creating", "creating";
    /// A start from an artifact.
    Restoring => "creating_from_artifact", "restoring";
    /// Idle warm stock.
    Warm => "warm", "warm";
    /// A guest the node vouches for.
    Running => "running", "running";
    /// An online capture with no children.
    Snapshotting => "snapshotting", "snapshotting";
    /// An online capture with children.
    Forking => "forking", "forking";
    /// A pause capture.
    Pausing => "pausing", "pausing";
    /// A sealed checkpoint on this node.
    Paused => "paused_local_ready", "paused";
    /// An archive commit may have been sent.
    Archiving => "archiving", "archiving";
    /// A restore of the sandbox's own checkpoint.
    Resuming => "resuming", "resuming";
    /// A rollback is replacing the VM.
    RollingBack => "rolling_back", "rolling_back";
    /// A kill is ending the run.
    Killing => "killing", "killing";
    /// The node cannot prove that no VM runs under the row.
    Quarantined => "quarantined", "quarantined";
    /// No run is here; the row keeps the end reason.
    Ended => "terminal_local", "ended";
}

impl NodeState {
    /// The stored name of the ended state, which the partial index of ended rows names.
    pub const ENDED_STORED: &'static str = "terminal_local";

    /// Whether the row has ended.
    pub const fn is_ended(self) -> bool {
        matches!(self, NodeState::Ended)
    }

    /// Whether a run in this state shows that the start which made it finished: the guest
    /// answered, and the run holds the sandbox. A start that fails passes through the other
    /// states too, so none of them says that a restore is done.
    pub const fn shows_finished_restore(self) -> bool {
        // No wildcard: a new state is judged here before it compiles.
        match self {
            NodeState::Running
            | NodeState::Paused
            | NodeState::Pausing
            | NodeState::Snapshotting
            | NodeState::Forking
            | NodeState::RollingBack
            | NodeState::Archiving => true,
            NodeState::Creating
            | NodeState::Restoring
            | NodeState::Resuming
            | NodeState::Killing
            | NodeState::Quarantined
            | NodeState::Warm
            | NodeState::Ended => false,
        }
    }

    /// What the row costs the capacity ledger.
    pub const fn charge(self) -> ChargeClass {
        match self {
            NodeState::Ended => ChargeClass::Nothing,
            NodeState::Paused | NodeState::Archiving => ChargeClass::DiskOnly,
            _ => ChargeClass::Full,
        }
    }

    /// Whether the row's running deadline applies: the states the expiry search reads.
    pub const fn has_deadline(self) -> bool {
        matches!(
            self,
            NodeState::Creating
                | NodeState::Restoring
                | NodeState::Running
                | NodeState::Snapshotting
                | NodeState::Resuming
                | NodeState::Forking
                | NodeState::RollingBack
        )
    }

    /// Whether the state is a transition a journal must explain at a restart.
    pub const fn is_transitional(self) -> bool {
        matches!(
            self,
            NodeState::Pausing
                | NodeState::Resuming
                | NodeState::Snapshotting
                | NodeState::Forking
                | NodeState::RollingBack
                | NodeState::Killing
        )
    }
}

impl fmt::Display for NodeState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
#[path = "state.test.rs"]
mod tests;
