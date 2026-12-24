//! The poll of the tenant policies. Every API server replica and the admin worker ask for the
//! snapshot every few seconds, and nearly always nothing changed. What a poll learns stays in the
//! process: an idle one reads two stamps, whatever the cell holds, and all pollers of one change
//! share one snapshot.
//!
//! Nothing here can be stale. The policy stamp at the horizon moves with every write of a policy
//! or a profile, and the template generation with every write that changes what a template read
//! answers, so within one feed epoch the pair names what the snapshot says; what was learned under
//! another pair or in another epoch is read again.

use std::sync::Arc;

use agentrun_internal_api::feed::FeedMark;
use bytes::Bytes;
use parking_lot::Mutex;

use super::{templates, tenants, to_json};
use crate::backend::{Horizon, Tx};
use crate::error::Result;
use crate::metrics::METRICS;

/// What names one state of the feed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct At {
    epoch: String,
    /// The highest policy stamp at or below the horizon.
    policies: i64,
    /// The template generation at the horizon.
    generation: i64,
}

/// What one state of the feed was found to be.
#[derive(Clone, Debug)]
struct Known {
    at: At,
    /// The templates the profiles name, as owner and name.
    named: Arc<tenants::NamedTemplates>,
    revision: i64,
}

impl Known {
    fn mark(&self) -> FeedMark {
        let revision = u64::try_from(self.revision).unwrap_or(0);
        FeedMark::new(self.at.epoch.clone(), revision)
    }
}

/// A snapshot as it is sent.
#[derive(Clone, Debug)]
struct Sent {
    mark: FeedMark,
    generation: i64,
    body: Bytes,
}

/// What a poll is answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Poll {
    /// The poller holds what there is.
    NotModified { mark: FeedMark, generation: i64 },
    /// The encoded snapshot.
    Snapshot {
        mark: FeedMark,
        generation: i64,
        body: Bytes,
    },
}

/// What the polls of this process learned.
#[derive(Debug, Default)]
pub struct PolicyFeed {
    known: Mutex<Option<Known>>,
    sent: Mutex<Option<Sent>>,
    /// Held while a snapshot is built: the pollers of one change wait for one build.
    building: Mutex<()>,
}

impl PolicyFeed {
    /// Answers a poller that holds one of `held`.
    pub fn poll(&self, tx: &mut dyn Tx, held: &[FeedMark]) -> Result<Poll> {
        let known = self.known(tx)?;
        let (mark, generation) = (known.mark(), known.at.generation);
        if held.contains(&mark) {
            return Ok(Poll::NotModified { mark, generation });
        }
        if let Some(sent) = self.sent(&mark, generation) {
            return Ok(sent);
        }
        let _one = self.building.lock();
        if let Some(sent) = self.sent(&mark, generation) {
            return Ok(sent);
        }
        let snapshot = tenants::snapshot_at(tx, mark.clone(), generation)?;
        METRICS.policy_snapshots_total.inc();
        let sent = Sent {
            mark,
            generation,
            body: Bytes::from(to_json("tenant policy snapshot", &snapshot)?),
        };
        *self.sent.lock() = Some(sent.clone());
        Ok(sent.into())
    }

    fn sent(&self, mark: &FeedMark, generation: i64) -> Option<Poll> {
        let sent = self.sent.lock();
        let sent = sent.as_ref()?;
        (sent.mark == *mark && sent.generation == generation).then(|| sent.clone().into())
    }

    fn known(&self, tx: &mut dyn Tx) -> Result<Known> {
        let Horizon {
            epoch,
            stamp: horizon,
        } = tx.horizon()?;
        let at = At {
            epoch,
            policies: tenants::policy_stamp(tx, horizon)?,
            generation: templates::generation(tx, horizon)?,
        };
        let held = self.known.lock().clone();
        let known = match held {
            Some(known) if known.at == at => return Ok(known),
            // Only templates changed: the names written since say whether a profile names one.
            Some(known)
                if known.at.epoch == at.epoch
                    && known.at.policies == at.policies
                    && known.at.generation < at.generation =>
            {
                let after = known.at.generation;
                let mark = tenants::highest_mark(tx, &known.named, after, horizon)?;
                let revision = mark.map_or(known.revision, |mark| known.revision.max(mark));
                Known {
                    at,
                    named: known.named,
                    revision,
                }
            }
            _ => {
                let named = tenants::named_templates(tx)?;
                let mark = tenants::highest_mark(tx, &named, at.policies, horizon)?;
                Known {
                    revision: mark.unwrap_or(at.policies),
                    at,
                    named: Arc::new(named),
                }
            }
        };
        *self.known.lock() = Some(known.clone());
        Ok(known)
    }
}

impl From<Sent> for Poll {
    fn from(sent: Sent) -> Self {
        Poll::Snapshot {
            mark: sent.mark,
            generation: sent.generation,
            body: sent.body,
        }
    }
}
