//! Provider authorization: before a provider reads metadata or bytes it admits the caller on
//! the key its transport proved; the request's own claim about its caller is not trusted.
//!
//! - **Trusted node membership** (the default): the key must be a current member bound to the
//!   exact node incarnation the request names. A key the view does not name, or names with a
//!   lapsed entry or as another incarnation of its node, is answered busy (the view trails the
//!   cluster by a refresh, and a node that started again asks before it names the new one); a
//!   key that names itself another node is refused. A key that two nodes state (two hosts made of
//!   one image, with its key file) names neither, until one of them is gone.
//! - **An endpoint allow list** (standalone nodes): the key must be on the list.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::Deserialize;
use std::sync::RwLock;

use crate::clock::unix_secs;

/// What authorization decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Admit,
    /// Not now: the view may not know the caller yet.
    Busy,
    Refuse,
}

/// One member: its incarnation, and until when the entry holds (Unix seconds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub node_instance: String,
    pub expires_at: u64,
}

/// The cluster's members as the control process last stated them
/// (`remote.range-members.json`).
#[derive(Debug, Default)]
pub struct MemberView {
    members: RwLock<HashMap<String, Member>>,
    /// The keys that more than one node stated last.
    shared: RwLock<HashSet<String>>,
}

#[derive(Deserialize)]
struct MembersRecord {
    #[serde(default)]
    members: Vec<MemberEntry>,
}

#[derive(Deserialize)]
struct MemberEntry {
    endpoint: String,
    node_instance: String,
    expires_at: u64,
}

/// The most members a node keeps.
pub const MAX_MEMBERS: usize = 4096;

/// The furthest ahead a member entry may expire.
pub const MAX_MEMBER_AHEAD_SECS: u64 = 125;

impl MemberView {
    /// An empty view.
    pub fn new() -> Arc<Self> {
        Arc::new(MemberView::default())
    }

    /// Replaces the view with `members` (endpoint to entry), keeping at most 4,096 and clamping
    /// each expiry to 125 s ahead of `now`. Of two incarnations of one node the entry that holds
    /// longer counts, and a key of two nodes is left out.
    pub fn replace(&self, members: impl IntoIterator<Item = (String, Member)>, now: u64) {
        let mut view: HashMap<String, Member> = HashMap::new();
        let mut shared: HashSet<String> = HashSet::new();
        for (endpoint, mut member) in members {
            if view.len() >= MAX_MEMBERS {
                break;
            }
            member.expires_at = member
                .expires_at
                .min(now.saturating_add(MAX_MEMBER_AHEAD_SECS));
            match view.get(&endpoint).filter(|held| held.expires_at > now) {
                // An entry that is over says nothing beside one that holds.
                Some(_) if member.expires_at <= now => {}
                Some(held) if node_of(&held.node_instance) != node_of(&member.node_instance) => {
                    if !self.was_shared(&endpoint) && !shared.contains(&endpoint) {
                        tracing::warn!(
                            %endpoint,
                            one = %held.node_instance,
                            other = %member.node_instance,
                            "two nodes state the same peer key: neither is served"
                        );
                    }
                    shared.insert(endpoint);
                }
                Some(held) if held.expires_at > member.expires_at => {}
                _ => {
                    view.insert(endpoint, member);
                }
            }
        }
        view.retain(|endpoint, _| !shared.contains(endpoint));
        *self
            .shared
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = shared;
        *self
            .members
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = view;
    }

    fn was_shared(&self, endpoint: &str) -> bool {
        self.shared
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(endpoint)
    }

    /// Replaces the view from the members record's bytes; a record that does not decode keeps
    /// the view as it is.
    pub fn load_record(&self, bytes: &[u8]) -> bool {
        let Ok(record) = serde_json::from_slice::<MembersRecord>(bytes) else {
            return false;
        };
        self.replace(
            record.members.into_iter().map(|m| {
                (
                    m.endpoint,
                    Member {
                        node_instance: m.node_instance,
                        expires_at: m.expires_at,
                    },
                )
            }),
            unix_secs(),
        );
        true
    }

    /// The entry of `endpoint`.
    pub fn get(&self, endpoint: &str) -> Option<Member> {
        self.members
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(endpoint)
            .cloned()
    }
}

/// The node of an incarnation, `<node>/<instance>`.
fn node_of(instance: &str) -> &str {
    instance.rsplit_once('/').map_or(instance, |(node, _)| node)
}

/// How a provider authorizes its callers.
#[derive(Debug, Clone)]
pub enum Authorization {
    Membership(Arc<MemberView>),
    AllowList(Arc<HashSet<String>>),
}

impl Authorization {
    /// Judges a caller that proved `endpoint` and names itself `node_instance`, at `now` (Unix
    /// seconds).
    pub fn judge(&self, endpoint: &str, node_instance: &str, now: u64) -> Verdict {
        match self {
            Authorization::AllowList(allowed) => {
                if allowed.contains(endpoint) {
                    Verdict::Admit
                } else {
                    Verdict::Refuse
                }
            }
            Authorization::Membership(view) => match view.get(endpoint) {
                None => Verdict::Busy,
                Some(member) if member.expires_at <= now => Verdict::Busy,
                Some(member) if member.node_instance == node_instance => Verdict::Admit,
                Some(member) if node_of(&member.node_instance) == node_of(node_instance) => {
                    Verdict::Busy
                }
                Some(_) => Verdict::Refuse,
            },
        }
    }
}

#[cfg(test)]
#[path = "authorize.test.rs"]
mod tests;
