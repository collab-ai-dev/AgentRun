//! The worker's side of the network channel: what each message does to the admissions it
//! serves, and what it answers.
//!
//! An `Admit` carries exactly one descriptor, the hub; the worker checks it is the namespace
//! the message names, binds the admission's listeners in it ([`Binder`]) and answers `Admitted`
//! or `AdmitRefused`. A later `Admit` of a served key keeps the usage baseline it has (a slot's
//! TAP outlives the sandboxes the stock hands it to). A `State` retires every served admission
//! it does not permit and answers `Retired` for each it is retiring. A usage ask is answered at
//! once with what crossed since the baseline.

use std::any::Any;
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::Arc;

use agentrun_network_policy::CanonicalPolicy;
use agentrun_node_channel::net::v1 as wire;

use crate::admission::{Admission, AdmissionKey, Budget, Counters};
use crate::exports::ExportService;
use crate::judge::{Denials, Judge, Policy, content_of};
use crate::metrics::METRICS;
use crate::places::{Counted, WorkerPlaces};
use crate::ports::{MAX_TUPLES, MAX_TUPLES_PER_SANDBOX};
use crate::settings::WorkerSettings;

/// What keeps an admission's sockets open: dropped at its retirement, which closes them.
pub type Bound = Box<dyn Any + Send>;

/// Binds an admission's listeners in the hub and serves them.
pub trait Binder: Send + Sync {
    /// Binds `admission`'s listeners in the namespace `hub`, which must be `jail`, and starts
    /// serving them; the answer keeps them open.
    fn bind(
        &self,
        hub: Option<OwnedFd>,
        jail: Option<&wire::NamespaceIdentity>,
        admission: &Arc<Admission>,
    ) -> Result<Bound, String>;
}

struct Served {
    admission: Arc<Admission>,
    _bound: Bound,
}

/// The worker's identity, for an inventory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerIdentity {
    /// The group's ID, 16 bytes.
    pub id: Vec<u8>,
    /// The version's digest.
    pub version: String,
    /// The process's status fields that name it.
    pub pid: i32,
    /// The process's start time in clock ticks since boot.
    pub start_time: u64,
    /// When it started, Unix seconds.
    pub started_at: i64,
}

/// Gives a live socket a mark.
type SocketTagger = dyn Fn(&OwnedFd, u32) -> std::io::Result<()> + Send + Sync;

/// The admissions a worker serves, and the policy content they are judged by.
pub struct Worker<B> {
    settings: WorkerSettings,
    /// The flow places its admissions take theirs from.
    flows: Arc<WorkerPlaces>,
    tuples: Arc<WorkerPlaces>,
    identity: WorkerIdentity,
    denials: Arc<Denials>,
    binder: B,
    contents: HashMap<String, Arc<CanonicalPolicy>>,
    bindings: HashMap<String, Arc<Policy>>,
    served: HashMap<AdmissionKey, Served>,
    aliases: HashMap<AdmissionKey, AdmissionKey>,
    /// Gives a live socket a mark: the kernel's, or a test's.
    tagger: Box<SocketTagger>,
    /// The export server: its tables and images.
    pub exports: Arc<ExportService>,
}

impl<B> std::fmt::Debug for Worker<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Worker")
            .field("identity", &self.identity)
            .field("served", &self.served.len())
            .finish_non_exhaustive()
    }
}

impl<B: Binder> Worker<B> {
    /// A worker serving nothing.
    pub fn new(
        settings: WorkerSettings,
        identity: WorkerIdentity,
        denials: Arc<Denials>,
        binder: B,
    ) -> Self {
        Worker {
            flows: WorkerPlaces::new(Counted::Flows, settings.max_flows, settings.max_executions),
            tuples: WorkerPlaces::new(Counted::Tuples, MAX_TUPLES, settings.max_executions),
            settings,
            identity,
            denials,
            binder,
            contents: HashMap::new(),
            bindings: HashMap::new(),
            served: HashMap::new(),
            aliases: HashMap::new(),
            tagger: Box::new(crate::sys::set_mark),
            exports: ExportService::new(),
        }
    }

    /// Gives live sockets their marks with `tagger` in place of the kernel.
    pub fn with_tagger(
        mut self,
        tagger: impl Fn(&OwnedFd, u32) -> std::io::Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.tagger = Box::new(tagger);
        self
    }

    /// The admissions served.
    pub fn served(&self) -> usize {
        self.served.len()
    }

    /// The served admission of `key`, an alias of a policy transfer included.
    pub fn admission(&self, key: &AdmissionKey) -> Option<&Arc<Admission>> {
        let key = self.aliases.get(key).unwrap_or(key);
        self.served.get(key).map(|served| &served.admission)
    }

    /// Applies one message; `descriptor` is the one its kind carries. Answers what the worker
    /// sends back, in order.
    pub fn apply(
        &mut self,
        message: wire::to_net::Message,
        descriptor: Option<OwnedFd>,
        now_ms: i64,
    ) -> Vec<wire::from_net::Message> {
        use wire::from_net::Message as Out;
        use wire::to_net::Message as In;
        match message {
            In::State(state) => self.state(state),
            In::Admit(admit) => vec![self.admit(admit, descriptor, now_ms)],
            In::Retire(retire) => {
                let key = retire.key.unwrap_or_default();
                self.retire(&AdmissionKey::of(&key));
                vec![Out::Retired(wire::Retired { key: Some(key) })]
            }
            In::PolicyContent(content) => {
                match content_of(&content) {
                    Ok(policy) => {
                        self.contents.insert(content.digest, Arc::new(policy));
                    }
                    Err(reason) => tracing::warn!(%reason, "policy content refused"),
                }
                Vec::new()
            }
            In::PolicyBinding(binding) => {
                match Policy::from_binding(&binding, &self.contents) {
                    Ok(policy) => {
                        self.bindings
                            .insert(binding.digest.clone(), Arc::new(policy));
                    }
                    Err(reason) => tracing::warn!(%reason, "policy binding refused"),
                }
                Vec::new()
            }
            In::ForgetPolicyContent(_) => {
                self.contents.clear();
                Vec::new()
            }
            In::PolicyTransfer(transfer) => vec![self.transfer(transfer)],
            In::Usage(ask) => vec![Out::Usage(self.usage(&ask))],
            In::Inspect(_) => vec![Out::Inventory(self.inventory())],
            In::ExportImage(image) => {
                self.exports.write().add_image(&image, descriptor);
                Vec::new()
            }
            In::ExportAdd(add) => {
                let key = add.key.as_ref().map(AdmissionKey::of);
                let served = key
                    .as_ref()
                    .is_some_and(|key| self.admission(key).is_some());
                let refused = if served {
                    key.and_then(|key| self.exports.write().add_entries(&key, &add.entries).err())
                } else {
                    Some("the admission is not served here".to_owned())
                };
                vec![Out::ExportAdded(wire::ExportAdded {
                    ask: add.ask,
                    refused,
                })]
            }
            // Routes are owner ingress's.
            In::Route(_) | In::Unroute(_) | In::Resumed(_) => Vec::new(),
        }
    }

    fn state(&mut self, state: wire::State) -> Vec<wire::from_net::Message> {
        let permitted: Vec<AdmissionKey> = state.admissions.iter().map(AdmissionKey::of).collect();
        let unlisted: Vec<AdmissionKey> = self
            .served
            .keys()
            .filter(|key| !permitted.contains(key))
            .cloned()
            .collect();
        let mut answers = Vec::new();
        for key in unlisted {
            self.retire(&key);
        }
        for key in state.retiring {
            self.retire(&AdmissionKey::of(&key));
            answers.push(wire::from_net::Message::Retired(wire::Retired {
                key: Some(key),
            }));
        }
        answers
    }

    fn admit(
        &mut self,
        admit: wire::Admit,
        hub: Option<OwnedFd>,
        now_ms: i64,
    ) -> wire::from_net::Message {
        let key = admit.identity.as_ref().map(|identity| wire::AdmissionKey {
            network_epoch: identity.network_epoch.clone(),
            mark: identity.mark,
        });
        let refused = |reason: String| {
            wire::from_net::Message::AdmitRefused(wire::AdmitRefused {
                key: key.clone(),
                reason,
            })
        };
        let digest = admit
            .identity
            .as_ref()
            .map(|identity| identity.policy_digest.clone())
            .unwrap_or_default();
        let policy = if digest.is_empty() {
            Arc::new(Policy::allow_all())
        } else {
            match self.bindings.get(&digest) {
                Some(policy) => Arc::clone(policy),
                None => return refused(format!("no prepared policy {digest}")),
            }
        };
        let judge = Judge {
            denials: Arc::clone(&self.denials),
            policy,
        };
        let mut admission = match Admission::from_admit(
            &admit,
            judge,
            Budget::new(
                self.flows.sandbox(
                    admit
                        .open_flows
                        .unwrap_or(self.settings.max_flows_per_sandbox),
                ),
                self.tuples.sandbox(MAX_TUPLES_PER_SANDBOX),
            ),
            now_ms,
        ) {
            Ok(admission) => admission,
            Err(refusal) => return refused(refusal.as_str().to_owned()),
        };
        let admission_key = admission.key();
        // An admission stated again as it is served (a new connection's replay, a control
        // process that started again) goes on as it is: its flows, its listeners and its
        // baseline stay, and nothing is bound. Its table takes each entry it lacked.
        if let Some(served) = self.served.get(&admission_key)
            && served.admission.identity == admission.identity
            && served.admission.listeners == admission.listeners
            && served.admission.forwards == admission.forwards
            && served.admission.export_guests == admission.export_guests
            && served.admission.exports.is_some() == admit.exports.is_some()
        {
            if let Some(exports) = &admit.exports
                && let Err(reason) = self
                    .exports
                    .write()
                    .restate_table(&admission_key, &exports.entries)
            {
                return refused(reason);
            }
            return wire::from_net::Message::Admitted(wire::Admitted {
                key,
                exports: admit.exports.is_some(),
            });
        }
        // A served admission keeps the baseline it has.
        if let Some(served) = self.served.get(&admission_key) {
            admission.baseline = served.admission.baseline;
        }
        let executions: std::collections::HashSet<_> = self
            .served
            .values()
            .map(|served| served.admission.execution())
            .collect();
        if !executions.contains(&admission.execution())
            && executions.len() >= self.settings.max_executions as usize
        {
            return refused("the group serves as many executions as it takes".into());
        }
        if self.served.contains_key(&admission_key) {
            self.retire(&admission_key);
        }
        if admit.exports.is_some() {
            admission.exports = Some(Arc::clone(&self.exports));
        }
        let admission = Arc::new(admission);
        let bound = match self.binder.bind(hub, admit.jail.as_ref(), &admission) {
            Ok(bound) => bound,
            Err(reason) => return refused(reason),
        };
        if let Some(exports) = &admit.exports
            && let Err(reason) = self
                .exports
                .write()
                .set_table(&admission_key, &exports.entries)
        {
            return refused(reason);
        }
        self.served.insert(
            admission_key,
            Served {
                admission,
                _bound: bound,
            },
        );
        METRICS.admissions.set(self.served.len() as i64);
        wire::from_net::Message::Admitted(wire::Admitted {
            key,
            exports: admit.exports.is_some(),
        })
    }

    /// Stops serving `key` (or the admission a transfer re-keyed from it): its flows end, its
    /// sockets close.
    pub fn retire(&mut self, key: &AdmissionKey) {
        let target = self
            .aliases
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.clone());
        if let Some(served) = self.served.remove(&target) {
            served.admission.cut.cancel();
            served.admission.budget.leave();
        }
        self.aliases
            .retain(|alias, target| alias != key && target != key);
        self.exports.write().remove_table(key);
        METRICS.admissions.set(self.served.len() as i64);
    }

    fn usage(&self, ask: &wire::UsageAsk) -> wire::UsageAnswer {
        let traffic = ask.key.as_ref().and_then(|key| {
            let admission = self.admission(&AdmissionKey::of(key))?;
            let baseline = admission.baseline?;
            let counters = ask.counters.as_ref()?;
            Some(baseline.traffic(&Counters::of(counters)))
        });
        wire::UsageAnswer {
            ask: ask.ask,
            traffic,
        }
    }

    fn transfer(&mut self, transfer: wire::PolicyTransfer) -> wire::from_net::Message {
        let phase = wire::PolicyTransferPhase::try_from(transfer.phase)
            .unwrap_or(wire::PolicyTransferPhase::Unspecified);
        let key_of = |identity: &Option<wire::AdmissionIdentity>| {
            identity.as_ref().map(|identity| AdmissionKey {
                epoch: identity.network_epoch.clone(),
                mark: identity.mark,
            })
        };
        let (previous, next) = (key_of(&transfer.previous), key_of(&transfer.next));
        let digest = transfer
            .next
            .as_ref()
            .map(|next| next.policy_digest.clone())
            .unwrap_or_default();
        let error = match (phase, &previous, &next) {
            (_, None, _) | (_, _, None) => Some("the transfer names no admission".to_owned()),
            (wire::PolicyTransferPhase::Prepare, Some(previous), Some(next)) => {
                self.prepare(previous, next, &digest)
            }
            (wire::PolicyTransferPhase::Publish, Some(previous), Some(next)) => {
                match transfer.next.as_ref() {
                    Some(identity) => self.publish(previous, next, identity, &digest),
                    None => Some("the transfer names no admission".into()),
                }
            }
            (wire::PolicyTransferPhase::Close, Some(previous), Some(next)) => {
                // A transfer abandoned before its publication gives the sockets it retagged
                // their previous mark back; after one, both marks close and its flows with them.
                if !self.aliases.contains_key(previous)
                    && let Some(served) = self.served.get(previous)
                {
                    served.admission.sockets.restore(&self.tagger);
                }
                self.aliases.remove(next);
                None
            }
            (wire::PolicyTransferPhase::Unspecified, ..) => Some("no phase".into()),
        };
        wire::from_net::Message::PolicyTransferAck(wire::PolicyTransferAck {
            operation: transfer.operation,
            key: next.map(|key| key.to_wire()),
            phase: transfer.phase,
            error,
        })
    }

    /// Prepares a transfer: each proven flow of the served admission that passes the
    /// replacement's policy has its sockets retagged with the replacement's mark; every other
    /// flow is cut.
    fn prepare(
        &mut self,
        previous: &AdmissionKey,
        next: &AdmissionKey,
        digest: &str,
    ) -> Option<String> {
        let Some(admission) = self.admission(previous).cloned() else {
            return Some("the previous admission is not served here".into());
        };
        let policy = if digest.is_empty() {
            Arc::new(Policy::allow_all())
        } else {
            match self.bindings.get(digest) {
                Some(policy) => Arc::clone(policy),
                None => return Some(format!("no prepared policy {digest}")),
            }
        };
        if admission.key() == *next {
            // Prepared again after its publication: the replacement serves already.
            return None;
        }
        let judge = Judge {
            denials: Arc::clone(&self.denials),
            policy,
        };
        let retagged =
            admission
                .sockets
                .prepare(admission.identity.mark, next.mark, &judge, &self.tagger);
        tracing::info!(
            sandbox = %admission.identity.sandbox_id,
            kept = retagged.kept,
            cut = retagged.cut,
            "a live update retagged the admission's flows"
        );
        None
    }

    /// Publishes a transfer: the served admission is re-keyed to the next admission, takes its
    /// identity (new connections carry its mark) and its policy, and the previous key names it
    /// still. Its flows, baseline and sockets carry on.
    fn publish(
        &mut self,
        previous: &AdmissionKey,
        next: &AdmissionKey,
        identity: &wire::AdmissionIdentity,
        digest: &str,
    ) -> Option<String> {
        let target = self
            .aliases
            .get(previous)
            .cloned()
            .unwrap_or_else(|| previous.clone());
        let policy = if digest.is_empty() {
            Arc::new(Policy::allow_all())
        } else {
            match self.bindings.get(digest) {
                Some(policy) => Arc::clone(policy),
                None => return Some(format!("no prepared policy {digest}")),
            }
        };
        if target == *next {
            // A publication sent again finds the replacement served already.
            return self.served.contains_key(next).then_some(()).map_or_else(
                || Some("the previous admission is not served here".into()),
                |()| None,
            );
        }
        let Some(served) = self.served.remove(&target) else {
            return Some("the previous admission is not served here".into());
        };
        let old = &served.admission;
        let replacement = Arc::new(Admission {
            identity: identity.clone(),
            listeners: old.listeners.clone(),
            forwards: old.forwards.clone(),
            baseline: old.baseline,
            budget: old.budget.clone(),
            cut: old.cut.clone(),
            judge: Judge {
                denials: Arc::clone(&self.denials),
                policy,
            },
            denial_log: parking_lot::Mutex::new(crate::audit::DenialLog::new(
                tokio::time::Instant::now(),
            )),
            sockets: Arc::clone(&old.sockets),
            export_guests: old.export_guests.clone(),
            exports: old.exports.clone(),
            export_reads: Arc::clone(&old.export_reads),
            successor: std::sync::OnceLock::new(),
        });
        old.sockets.settle();
        self.exports.write().rekey(&target, next);
        // The listeners bound for the old admission serve each new flow under its successor.
        let _ = old.successor.set(Arc::clone(&replacement));
        self.served.insert(
            next.clone(),
            Served {
                admission: replacement,
                _bound: served._bound,
            },
        );
        for alias in self.aliases.values_mut() {
            if *alias == target {
                *alias = next.clone();
            }
        }
        self.aliases.remove(next);
        self.aliases.insert(target, next.clone());
        None
    }

    /// The process and how much it serves, as a beat and an inventory tell it.
    pub fn status(&self) -> wire::Status {
        wire::Status {
            pid: self.identity.pid,
            start_time: self.identity.start_time,
            started_at: self.identity.started_at,
            active_sessions: 0,
            routes: 0,
            admissions: self.served.len() as u64,
        }
    }

    fn inventory(&self) -> wire::Inventory {
        wire::Inventory {
            status: Some(self.status()),
            worker: Some(wire::EgressWorker {
                id: self.identity.id.clone(),
                version: self.identity.version.clone(),
                max_executions: self.settings.max_executions,
            }),
            admissions: self
                .served
                .values()
                .map(|served| wire::AdmissionOwnership {
                    key: Some(served.admission.key().to_wire()),
                    sandbox_id: served.admission.identity.sandbox_id.clone(),
                    generation: served.admission.identity.generation,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
#[path = "worker.test.rs"]
mod tests;
