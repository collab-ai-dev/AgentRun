//! The poll of the tenant policies. Every API server replica and the admin worker ask for the
//! snapshot every few seconds, and nearly always nothing changed. What a poll learns stays in the
//! process: an idle one reads two stamps, whatever the cell holds, and all pollers of one change
//! share one snapshot.
//!
//! Nothing here can be stale. The policy stamp at the horizon moves with every write of a policy
//! or a profile, and the template generation with every write that changes what a template read
//! answers, so the pair names what the snapshot says; what was learned under another pair is
//! read again.

use std::sync::Arc;

use bytes::Bytes;
use parking_lot::Mutex;

use super::{templates, tenants, to_json};
use crate::backend::Tx;
use crate::error::Result;
use crate::metrics::METRICS;

/// What names one state of the feed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct At {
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

/// A snapshot as it is sent.
#[derive(Clone, Debug)]
struct Sent {
    revision: i64,
    generation: i64,
    body: Bytes,
}

/// What a poll is answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Poll {
    /// The poller holds the revision there is.
    NotModified { revision: i64, generation: i64 },
    /// The encoded snapshot.
    Snapshot {
        revision: i64,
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
    pub fn poll(&self, tx: &mut dyn Tx, held: &[i64]) -> Result<Poll> {
        let known = self.known(tx)?;
        let (revision, generation) = (known.revision, known.at.generation);
        if held.contains(&revision) {
            return Ok(Poll::NotModified {
                revision,
                generation,
            });
        }
        if let Some(sent) = self.sent(revision, generation) {
            return Ok(sent);
        }
        let _one = self.building.lock();
        if let Some(sent) = self.sent(revision, generation) {
            return Ok(sent);
        }
        let snapshot = tenants::snapshot_at(tx, revision, generation)?;
        METRICS.policy_snapshots_total.inc();
        let sent = Sent {
            revision,
            generation,
            body: Bytes::from(to_json("tenant policy snapshot", &snapshot)?),
        };
        *self.sent.lock() = Some(sent.clone());
        Ok(sent.into())
    }

    fn sent(&self, revision: i64, generation: i64) -> Option<Poll> {
        let sent = self.sent.lock();
        let sent = sent.as_ref()?;
        (sent.revision == revision && sent.generation == generation).then(|| sent.clone().into())
    }

    fn known(&self, tx: &mut dyn Tx) -> Result<Known> {
        let horizon = tx.horizon()?;
        let at = At {
            policies: tenants::policy_stamp(tx, horizon)?,
            generation: templates::generation(tx, horizon)?,
        };
        let held = self.known.lock().clone();
        let known = match held {
            Some(known) if known.at == at => return Ok(known),
            // Only templates changed: the names written since say whether a profile names one.
            Some(known)
                if known.at.policies == at.policies && known.at.generation < at.generation =>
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
                    at,
                    revision: mark.unwrap_or(at.policies),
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
            revision: sent.revision,
            generation: sent.generation,
            body: sent.body,
        }
    }
}
