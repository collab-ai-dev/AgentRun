//! What a worker serves, for a reader beside its management connection: that connection is the
//! control process's alone, and there is one at a time.

use std::sync::Arc;

use agentrun_identity::Uuid;
use parking_lot::Mutex;
use serde::Serialize;

use crate::admission::Admission;
use crate::settings::WorkerSettings;
use crate::worker::WorkerIdentity;

/// The admissions a worker serves. Every clone tells of the same worker.
#[derive(Clone, Debug)]
pub struct Roster {
    worker: RosterWorker,
    pid: i32,
    served: Arc<Mutex<Vec<Arc<Admission>>>>,
}

/// A worker and what it serves at one moment.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Serving {
    pub worker: RosterWorker,
    pub pid: i32,
    /// By sandbox.
    pub admissions: Vec<RosterEntry>,
}

/// Which worker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RosterWorker {
    /// The group, as its record is named.
    pub id: String,
    /// The version's digest.
    pub version: String,
    pub max_executions: u32,
}

/// An execution that is served.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct RosterEntry {
    pub sandbox: String,
    /// The network epoch.
    pub epoch: String,
    /// The slot generation.
    pub generation: u64,
}

impl Roster {
    /// The roster of a worker that serves nothing yet.
    pub(crate) fn new(identity: &WorkerIdentity, settings: &WorkerSettings) -> Self {
        let id = <[u8; 16]>::try_from(identity.id.as_slice());
        Roster {
            worker: RosterWorker {
                id: id.map_or_else(
                    |_| hex::encode(&identity.id),
                    |id| Uuid::from_bytes(id).to_string(),
                ),
                version: identity.version.clone(),
                max_executions: settings.max_executions,
            },
            pid: identity.pid,
            served: Arc::default(),
        }
    }

    /// The worker serves `admissions` from now on.
    pub(crate) fn set<'a>(&self, admissions: impl Iterator<Item = &'a Arc<Admission>>) {
        let now = admissions.cloned().collect();
        let before = std::mem::replace(&mut *self.served.lock(), now);
        // The last hold of an admission that ended may be this one: not under the lock.
        drop(before);
    }

    /// What is served now.
    pub fn serving(&self) -> Serving {
        let served = self.served.lock().clone();
        let mut admissions: Vec<_> = served
            .iter()
            .map(|admission| {
                let binding = admission.binding();
                RosterEntry {
                    sandbox: binding.identity.sandbox_id.clone(),
                    epoch: binding.identity.network_epoch.clone(),
                    generation: binding.identity.generation,
                }
            })
            .collect();
        admissions.sort_unstable();
        Serving {
            worker: self.worker.clone(),
            pid: self.pid,
            admissions,
        }
    }
}
