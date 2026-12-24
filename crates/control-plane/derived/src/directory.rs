//! The directory: where a sandbox runs, as hints only (`running`, `paused`, `restoring`). A
//! sandbox that ends or moves away is a removal, never a terminal entry.
//!
//! Every copy of an owner is ordered by one rule over `(tenancy, owner, seq)`: a higher tenancy is
//! newer; at equal tenancy a different owner is a conflict; at equal tenancy and owner a higher
//! roster sequence is newer. A publish replaces only an older copy; a removal also wins a tie.

use agentrun_identity::SandboxId;

use crate::error::{CorruptSnafu, InvalidSnafu, Result};

/// The owner of a run: a node incarnation.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Owner {
    pub node_id: String,
    pub instance: String,
}

impl Owner {
    /// The owner's text in a stored entry.
    pub fn text(&self) -> String {
        format!("{}/{}", self.node_id, self.instance)
    }

    /// The owner of its stored text.
    pub fn parse(text: &str) -> Result<Self> {
        match text.split_once('/') {
            Some((node_id, instance)) if !node_id.is_empty() && !instance.is_empty() => Ok(Owner {
                node_id: node_id.to_owned(),
                instance: instance.to_owned(),
            }),
            _ => CorruptSnafu {
                what: "directory owner",
                detail: text.to_owned(),
            }
            .fail(),
        }
    }
}

/// The version of one copy of an owner.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    pub tenancy: u64,
    pub owner: Owner,
    pub seq: u64,
}

/// How an incoming copy compares with the stored one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Newer,
    Same,
    Older,
    /// Equal tenancy, another owner: a defect; the reader goes to the anchor.
    Conflict,
}

/// Orders an incoming version against a stored one.
pub fn order(incoming: &Version, stored: &Version) -> Order {
    order_of(
        (incoming.tenancy, incoming.seq),
        (stored.tenancy, stored.seq),
        incoming.owner == stored.owner,
    )
}

/// Orders an incoming `(tenancy, seq)` against a stored one, given whether both name one owner.
pub fn order_of(incoming: (u64, u64), stored: (u64, u64), one_owner: bool) -> Order {
    use std::cmp::Ordering;

    match (incoming.0.cmp(&stored.0), incoming.1.cmp(&stored.1)) {
        (Ordering::Greater, _) => Order::Newer,
        (Ordering::Less, _) => Order::Older,
        (Ordering::Equal, _) if !one_owner => Order::Conflict,
        (Ordering::Equal, Ordering::Greater) => Order::Newer,
        (Ordering::Equal, Ordering::Equal) => Order::Same,
        (Ordering::Equal, Ordering::Less) => Order::Older,
    }
}

/// What a directory script answers: `1` for a write, `0` for none, `-1` for another owner at the
/// same tenancy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Written,
    Unchanged,
    Conflict,
}

impl Answer {
    /// The script's integer answer.
    pub const fn code(self) -> i64 {
        match self {
            Answer::Written => 1,
            Answer::Unchanged => 0,
            Answer::Conflict => -1,
        }
    }

    /// The answer of a script's integer.
    pub fn of_code(code: i64) -> Result<Self> {
        match code {
            1 => Ok(Answer::Written),
            0 => Ok(Answer::Unchanged),
            -1 => Ok(Answer::Conflict),
            other => CorruptSnafu {
                what: "directory answer",
                detail: other.to_string(),
            }
            .fail(),
        }
    }
}

/// What a publish does to a stored copy; `refresh` renews the key's life without a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub answer: Answer,
    pub refresh: bool,
}

/// A publish replaces only an older copy; one that matches the stored copy renews its life.
pub fn decide_publish(incoming: &Version, stored: Option<&Version>) -> Decision {
    publish_over(stored.map(|s| order(incoming, s)))
}

/// What a publish does over a stored copy it compares with as `stored`.
pub fn publish_over(stored: Option<Order>) -> Decision {
    match stored {
        None | Some(Order::Newer) => Decision {
            answer: Answer::Written,
            refresh: true,
        },
        Some(Order::Same) => Decision {
            answer: Answer::Unchanged,
            refresh: true,
        },
        Some(Order::Older) => Decision {
            answer: Answer::Unchanged,
            refresh: false,
        },
        Some(Order::Conflict) => Decision {
            answer: Answer::Conflict,
            refresh: false,
        },
    }
}

/// A removal wins over an older copy and over a tie, so it is never lost to the publish it undoes.
pub fn decide_remove(incoming: &Version, stored: Option<&Version>) -> Answer {
    remove_over(stored.map(|s| order(incoming, s)))
}

/// What a removal does over a stored copy it compares with as `stored`.
pub fn remove_over(stored: Option<Order>) -> Answer {
    match stored {
        None | Some(Order::Older) => Answer::Unchanged,
        Some(Order::Newer | Order::Same) => Answer::Written,
        Some(Order::Conflict) => Answer::Conflict,
    }
}

/// Where a hint says a sandbox is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HintState {
    Running,
    Paused,
    Restoring,
}

impl HintState {
    pub const fn as_str(self) -> &'static str {
        match self {
            HintState::Running => "running",
            HintState::Paused => "paused",
            HintState::Restoring => "restoring",
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        Ok(match text {
            "running" => HintState::Running,
            "paused" => HintState::Paused,
            "restoring" => HintState::Restoring,
            other => {
                return CorruptSnafu {
                    what: "directory state",
                    detail: other.to_owned(),
                }
                .fail();
            }
        })
    }
}

/// Whether warm stock is idle or taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Warm {
    Idle,
    Taken,
}

impl Warm {
    pub const fn as_str(self) -> &'static str {
        match self {
            Warm::Idle => "idle",
            Warm::Taken => "taken",
        }
    }
}

/// One directory entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub sandbox_id: String,
    pub data_plane_address: String,
    pub state: HintState,
    pub warm: Option<Warm>,
    pub version: Version,
}

impl Entry {
    /// Whether routing, listing and reading may use it: an idle warm sandbox is skipped.
    pub fn routable(&self) -> bool {
        self.warm != Some(Warm::Idle)
    }

    /// Checks the entry's sandbox ID and owner.
    pub fn validate(&self) -> Result<()> {
        if let Err(e) = SandboxId::parse(&self.sandbox_id) {
            return InvalidSnafu {
                what: "directory entry",
                detail: e.to_string(),
            }
            .fail();
        }
        if self.version.owner.node_id.is_empty()
            || self.version.owner.instance.is_empty()
            || self.version.owner.node_id.contains('/')
        {
            return InvalidSnafu {
                what: "directory entry",
                detail: "the owner is not a node incarnation".to_owned(),
            }
            .fail();
        }
        Ok(())
    }

    /// The entry's stored fields, in a fixed order.
    pub fn fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("tenancy", padded(self.version.tenancy)),
            ("owner", self.version.owner.text()),
            ("seq", padded(self.version.seq)),
            ("data_plane", self.data_plane_address.clone()),
            ("state", self.state.as_str().to_owned()),
            ("warm", self.warm.map_or("", Warm::as_str).to_owned()),
        ]
    }

    /// The entry of its stored fields.
    pub fn of_fields(sandbox_id: &str, fields: &[(String, String)]) -> Result<Self> {
        let get = |name: &str| -> Result<&str> {
            fields
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
                .ok_or_else(|| {
                    CorruptSnafu {
                        what: "directory entry",
                        detail: format!("no field {name}"),
                    }
                    .build()
                })
        };
        let number = |name: &str| -> Result<u64> {
            get(name)?.parse().map_err(|_| {
                CorruptSnafu {
                    what: "directory entry",
                    detail: format!("field {name} is not a number"),
                }
                .build()
            })
        };
        let warm = match get("warm")? {
            "" => None,
            "idle" => Some(Warm::Idle),
            "taken" => Some(Warm::Taken),
            other => {
                return CorruptSnafu {
                    what: "directory warm",
                    detail: other.to_owned(),
                }
                .fail();
            }
        };
        Ok(Entry {
            sandbox_id: sandbox_id.to_owned(),
            data_plane_address: get("data_plane")?.to_owned(),
            state: HintState::parse(get("state")?)?,
            warm,
            version: Version {
                tenancy: number("tenancy")?,
                owner: Owner::parse(get("owner")?)?,
                seq: number("seq")?,
            },
        })
    }
}

/// A number as 20 zero-padded digits, so text order is numeric order (a Lua number is exact
/// only to 2^53).
pub fn padded(value: u64) -> String {
    format!("{value:020}")
}

/// One change of the directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Publish(Entry),
    Remove {
        sandbox_id: String,
        version: Version,
    },
}

impl Change {
    /// The sandbox the change is of.
    pub fn sandbox_id(&self) -> &str {
        match self {
            Change::Publish(e) => &e.sandbox_id,
            Change::Remove { sandbox_id, .. } => sandbox_id,
        }
    }

    /// The version the change carries.
    pub fn version(&self) -> &Version {
        match self {
            Change::Publish(e) => &e.version,
            Change::Remove { version, .. } => version,
        }
    }

    /// Whether this change supersedes `other`, a change of the same sandbox: the newer version
    /// wins, a removal wins a tie, and at a conflict the one that waits stays, as the stored copy
    /// does.
    pub fn supersedes(&self, other: &Change) -> bool {
        match order(self.version(), other.version()) {
            Order::Newer => true,
            Order::Older | Order::Conflict => false,
            Order::Same => {
                matches!(self, Change::Remove { .. }) || matches!(other, Change::Publish(_))
            }
        }
    }
}

#[cfg(test)]
#[path = "directory.test.rs"]
mod tests;
