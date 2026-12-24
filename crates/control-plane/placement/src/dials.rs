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
use tokio::time::Instant;

use crate::client::NodeTarget;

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
    }
}

#[cfg(test)]
#[path = "dials.test.rs"]
mod tests;
