//! The network channel as the control process feeds it: the projection of every route and of
//! the admissions the node permits and retires, sent change by change in commit order and stated
//! again whole on every new connection, so a restarted control process (or a restarted serving
//! end) needs nothing but the next connection to agree again.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_node_channel::ContractVersion;
use agentrun_node_channel::net::v1 as wire;
use snafu::OptionExt;

use crate::error::{ChannelSnafu, Result};

/// A message to send, and whether its frame carries the hub's descriptor.
#[derive(Clone, Debug, PartialEq)]
pub struct Outgoing {
    /// The message.
    pub message: wire::ToNet,
    /// Whether the frame carries the hub's namespace descriptor.
    pub carries_hub: bool,
}

impl Outgoing {
    fn of(message: wire::to_net::Message) -> Self {
        let carries_hub = matches!(message, wire::to_net::Message::Admit(_));
        Outgoing {
            message: wire::ToNet {
                version: Some(ContractVersion::NET.into()),
                message: Some(message),
            },
            carries_hub,
        }
    }
}

/// What an answer from the serving end tells the control process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The admission's listeners are bound; whether its export service is served.
    Admitted {
        /// The key.
        key: wire::AdmissionKey,
        /// Whether exports are served.
        exports: bool,
    },
    /// The admission cannot be served.
    AdmitRefused {
        /// The key.
        key: wire::AdmissionKey,
        /// Why.
        reason: String,
    },
    /// Nothing of the admission holds a socket: its slot may be reused.
    Retired(wire::AdmissionKey),
    /// The connection is refused.
    Refused(String),
    /// Anything else, for its own consumer.
    Other,
}

type Key = (String, u32);

fn key_of(key: &wire::AdmissionKey) -> Key {
    (key.network_epoch.clone(), key.mark)
}

fn wire_key((network_epoch, mark): &Key) -> wire::AdmissionKey {
    wire::AdmissionKey {
        network_epoch: network_epoch.clone(),
        mark: *mark,
    }
}

/// The control process's projection of the network channel.
#[derive(Clone, Debug, Default)]
pub struct ControlFeed {
    routes: BTreeMap<String, wire::Route>,
    admissions: BTreeMap<Key, wire::Admit>,
    retiring: BTreeSet<Key>,
    connections: u64,
}

impl ControlFeed {
    /// An empty projection.
    pub fn new() -> Self {
        ControlFeed::default()
    }

    /// Connections stated so far.
    pub fn connections(&self) -> u64 {
        self.connections
    }

    /// One sandbox's route as its row now commits it; `None` where the projection is unchanged.
    pub fn route(&mut self, route: wire::Route) -> Option<Outgoing> {
        if self.routes.get(&route.sandbox_id) == Some(&route) {
            return None;
        }
        self.routes.insert(route.sandbox_id.clone(), route.clone());
        Some(Outgoing::of(wire::to_net::Message::Route(
            wire::RouteChange { route: Some(route) },
        )))
    }

    /// A sandbox the node no longer routes; `None` where it routed none.
    pub fn unroute(&mut self, sandbox_id: &str) -> Option<Outgoing> {
        self.routes.remove(sandbox_id)?;
        Some(Outgoing::of(wire::to_net::Message::Unroute(
            wire::Unroute {
                sandbox_id: sandbox_id.to_string(),
            },
        )))
    }

    /// Serves one admission: it joins the permitted admissions, stated again on every connection.
    pub fn admit(&mut self, admit: wire::Admit) -> Result<Outgoing> {
        let identity = admit.identity.as_ref().context(ChannelSnafu {
            reason: "an admission carries no identity",
        })?;
        let key = (identity.network_epoch.clone(), identity.mark);
        self.retiring.remove(&key);
        self.admissions.insert(key, admit.clone());
        Ok(Outgoing::of(wire::to_net::Message::Admit(admit)))
    }

    /// Stops serving one admission: it waits among the retiring until the serving end says it is
    /// gone.
    pub fn retire(&mut self, key: &wire::AdmissionKey) -> Outgoing {
        let key = key_of(key);
        self.admissions.remove(&key);
        self.retiring.insert(key.clone());
        Outgoing::of(wire::to_net::Message::Retire(wire::Retire {
            key: Some(wire_key(&key)),
        }))
    }

    /// Admissions retired and not yet answered as gone.
    pub fn retiring(&self) -> impl Iterator<Item = wire::AdmissionKey> + '_ {
        self.retiring.iter().map(wire_key)
    }

    /// Admissions permitted.
    pub fn permitted(&self) -> usize {
        self.admissions.len()
    }

    /// Reads one answer of the serving end.
    pub fn answered(&mut self, answer: &wire::FromNet) -> Answer {
        use wire::from_net::Message as M;
        match &answer.message {
            Some(M::Retired(retired)) => match &retired.key {
                Some(key) => {
                    self.retiring.remove(&key_of(key));
                    Answer::Retired(key.clone())
                }
                None => Answer::Other,
            },
            Some(M::Admitted(admitted)) => match &admitted.key {
                Some(key) => Answer::Admitted {
                    key: key.clone(),
                    exports: admitted.exports,
                },
                None => Answer::Other,
            },
            Some(M::AdmitRefused(refused)) => match &refused.key {
                Some(key) => Answer::AdmitRefused {
                    key: key.clone(),
                    reason: refused.reason.clone(),
                },
                None => Answer::Other,
            },
            Some(M::Refused(refused)) => Answer::Refused(refused.reason.clone()),
            _ => Answer::Other,
        }
    }

    /// A new connection's first messages: the whole state, then each permitted admission's
    /// `Admit` (each with the hub). A newer connection replaces the older one; messages
    /// buffered on the older one are dropped, and this restatement covers them.
    pub fn connect(&mut self) -> Vec<Outgoing> {
        self.connections += 1;
        let mut out = Vec::with_capacity(1 + self.admissions.len());
        out.push(Outgoing::of(wire::to_net::Message::State(wire::State {
            routes: self.routes.values().cloned().collect(),
            admissions: self.admissions.keys().map(wire_key).collect(),
            retiring: self.retiring.iter().map(wire_key).collect(),
        })));
        out.extend(
            self.admissions
                .values()
                .cloned()
                .map(|admit| Outgoing::of(wire::to_net::Message::Admit(admit))),
        );
        out
    }

    /// The first and only message of an inspection connection.
    pub fn inspect() -> Outgoing {
        Outgoing::of(wire::to_net::Message::Inspect(wire::Inspect {}))
    }
}

#[cfg(test)]
#[path = "feed.test.rs"]
mod tests;
