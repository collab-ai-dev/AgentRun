<<<<<<< mine
//! Which missing node is dialled when: a bounded number at once, in an order of this replica's
//! own, and a node that cannot be reached at a pause that grows.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

use agentrun_fact_wire::follow::Redial;
use agentrun_scheduling::NodeKey;
=======
//! When a member without a placement channel is dialled.
//!
//! A node that takes no channel is dialled after a pause that doubles from the first to 15 s, a
//! quarter to either side, so hosts down for maintenance cost few handshakes and a host that comes
//! back is not met by every replica at once. Another address or another incarnation is dialled at
//! once. At most 64 dials run at a time, and a replica that starts in a large cell spreads its
//! first ones over a second.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_fact_wire::follow::{Redial, spread};
use agentrun_scheduling::NodeKey;
use parking_lot::Mutex;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
>>>>>>> theirs
use tokio::time::Instant;

use crate::client::NodeTarget;

<<<<<<< mine
/// The most dials open at once: the TLS handshakes of a replica that starts in a large cell come
/// one after another, not all in one moment.
pub const DIALS_AT_ONCE: usize = 64;

/// The pause after the first failed dial of a node, which doubles to the longest.
const FIRST_PAUSE: Duration = Duration::from_secs(1);
/// The longest pause between two dials of a node.
const LONGEST_PAUSE: Duration = Duration::from_secs(30);

#[derive(Debug)]
struct Failed {
    address: String,
    pause: Redial,
    next: Instant,
    why: String,
}

/// The dials under way and those that failed.
#[derive(Debug, Default)]
pub struct Dials {
    under_way: BTreeSet<NodeKey>,
    failed: BTreeMap<NodeKey, Failed>,
    /// Replicas that start together meet the nodes in different orders.
    order: RandomState,
}

impl Dials {
    /// Takes those of `missing` that are dialled at `now`, in their order: first the nodes that no
    /// dial failed for. What is kept of a node ends with its membership and with its address.
    pub fn take(&mut self, missing: Vec<NodeTarget>, now: Instant) -> Vec<NodeTarget> {
        let listed: BTreeMap<&NodeKey, &str> = missing
            .iter()
            .map(|target| (&target.key, target.address.as_str()))
            .collect();
        self.failed
            .retain(|key, failed| listed.get(key) == Some(&failed.address.as_str()));
        let mut due: Vec<(bool, u64, NodeTarget)> = missing
            .into_iter()
            .filter(|target| !self.under_way.contains(&target.key))
            .filter_map(|target| {
                let failed = self.failed.get(&target.key);
                if failed.is_some_and(|failed| now < failed.next) {
                    return None;
                }
                Some((failed.is_some(), self.order.hash_one(&target.key), target))
            })
            .collect();
        due.sort_by_key(|(failed, place, _)| (*failed, *place));
        self.under_way
            .extend(due.iter().map(|(_, _, target)| target.key.clone()));
        due.into_iter().map(|(_, _, target)| target).collect()
    }

    /// The dial of `target` opened its channel, or was not needed any more.
    pub fn opened(&mut self, target: &NodeTarget) {
        self.under_way.remove(&target.key);
        self.failed.remove(&target.key);
    }

    /// The dial of `target` failed at `now` for `why`. Answers whether that is news: the first
    /// failure, or another reason than the last one's.
    pub fn failed(&mut self, target: &NodeTarget, why: String, now: Instant) -> bool {
        self.under_way.remove(&target.key);
        let known = self.failed.remove(&target.key);
        let news = known.as_ref().is_none_or(|known| known.why != why);
        let mut pause = known.map_or(Redial::new(FIRST_PAUSE, LONGEST_PAUSE), |known| known.pause);
        let next = now + pause.pause(false);
        self.failed.insert(
            target.key.clone(),
            Failed {
                address: target.address.clone(),
                pause,
                next,
                why,
            },
        );
        news
=======
/// The longest pause between two dials of one node.
pub(crate) const LONGEST: Duration = Duration::from_secs(15);

/// The dials that run at a time.
pub(crate) const AT_ONCE: usize = 64;

/// The members above which a replica that starts spreads its first dials.
const SPREAD_ABOVE: usize = 256;

#[derive(Debug)]
struct Member {
    address: String,
    redial: Redial,
    due: Instant,
    /// A dial waits or runs.
    under_way: bool,
}

/// The dials of one replica.
#[derive(Debug)]
pub(crate) struct Dials {
    first: Duration,
    /// None until the first pass that found members.
    members: Mutex<Option<BTreeMap<NodeKey, Member>>>,
    permits: Arc<Semaphore>,
}

/// A dial that is under way, until dropped.
#[derive(Debug)]
pub(crate) struct Dialling {
    dials: Arc<Dials>,
    key: NodeKey,
    due: Instant,
    opened: bool,
}

impl Dials {
    /// Dials whose shortest pause is `first`.
    pub(crate) fn new(first: Duration) -> Arc<Self> {
        Arc::new(Dials {
            first,
            members: Mutex::default(),
            permits: Arc::new(Semaphore::new(AT_ONCE)),
        })
    }

    /// The members of `targets` to dial within `ahead` that hold no channel by `attached`. Who left
    /// the membership is forgotten.
    pub(crate) fn take(
        self: &Arc<Self>,
        targets: Vec<NodeTarget>,
        attached: impl Fn(&NodeKey) -> bool,
        ahead: Duration,
    ) -> Vec<(NodeTarget, Dialling)> {
        let now = Instant::now();
        let mut held = self.members.lock();
        if held.is_none() && targets.is_empty() {
            return Vec::new();
        }
        let starting = held.is_none() && targets.len() > SPREAD_ABOVE;
        let mut before = held.take().unwrap_or_default();
        let mut members = BTreeMap::new();
        let mut dials = Vec::new();
        for target in targets {
            let known = before.remove(&target.key);
            let mut member = match known {
                Some(member) if member.address == target.address => member,
                other => Member {
                    address: target.address.clone(),
                    redial: Redial::new(self.first, LONGEST),
                    due: now + first_wait(starting),
                    under_way: other.is_some_and(|member| member.under_way),
                },
            };
            if !member.under_way && member.due <= now + ahead && !attached(&target.key) {
                member.under_way = true;
                let dialling = Dialling {
                    dials: Arc::clone(self),
                    key: target.key.clone(),
                    due: member.due,
                    opened: false,
                };
                members.insert(target.key.clone(), member);
                dials.push((target, dialling));
            } else {
                members.insert(target.key, member);
            }
        }
        *held = Some(members);
        dials
    }
}

fn first_wait(starting: bool) -> Duration {
    if starting {
        spread(Duration::from_millis(500), 1.0)
    } else {
        Duration::ZERO
    }
}

impl Dialling {
    /// Waits until the dial is due and one of the places is free.
    pub(crate) async fn turn(&self) -> Option<OwnedSemaphorePermit> {
        tokio::time::sleep_until(self.due).await;
        Arc::clone(&self.dials.permits).acquire_owned().await.ok()
    }

    /// The node took the channel.
    pub(crate) fn opened(mut self) {
        self.opened = true;
    }
}

impl Drop for Dialling {
    fn drop(&mut self) {
        let mut members = self.dials.members.lock();
        let member = members.as_mut().and_then(|all| all.get_mut(&self.key));
        if let Some(member) = member {
            member.under_way = false;
            member.due = Instant::now() + member.redial.pause(self.opened);
        }
>>>>>>> theirs
    }
}

#[cfg(test)]
#[path = "dials.test.rs"]
mod tests;
