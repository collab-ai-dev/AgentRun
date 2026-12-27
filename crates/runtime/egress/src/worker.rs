//! The worker's side of the network channel: what each message does to the admissions it
//! serves, and what it answers.
//!
//! An `Admit` carries exactly one descriptor, the hub; the worker checks it is the namespace
//! the message names, binds the admission's listeners in it ([`Binder`]) and answers `Admitted`
//! or `AdmitRefused`. A later `Admit` of a served key keeps the usage baseline it has (a slot's
//! TAP outlives the sandboxes the stock hands it to). A `State` retires every served admission
//! it does not permit. `Retired` is said of an admission once nothing that ran for it is left,
//! its sockets closed ([`Reply::Gone`]). A usage ask is answered at once with what crossed since
//! the baseline.
//!
//! **A live update cut short.** A prepared transfer is kept with the admission it is of, and the
//! inventory names its replacement beside it. The control process may end between the two, or its
//! connection may: it then states the one of the two that the kernel's gates pass. `Admit` of the
//! replacement, the same in every field, publishes the transfer; `Admit` of the admission itself,
//! or a `State` without the replacement, gives the retagged sockets their marks back. Any other
//! admission at the same listeners is a predecessor, retired before they are bound again.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::os::fd::OwnedFd;
use std::sync::Arc;

use agentrun_network_policy::CanonicalPolicy;
use agentrun_node_channel::net::v1 as wire;
use tokio_util::task::TaskTracker;

use crate::admission::{Admission, AdmissionKey, Budget, Counters};
use crate::exports::ExportService;
use crate::judge::{Denials, Judge, Policy, content_of};
use crate::live::ListenerUnmarked;
use crate::metrics::METRICS;
use crate::places::{Counted, WorkerPlaces};
use crate::ports::{MAX_TUPLES, MAX_TUPLES_PER_SANDBOX};
use crate::settings::WorkerSettings;

/// How long the end of a retired admission takes at most, as a rule: past it a log line says so.
const ENDS_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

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
    /// The live update prepared for the admission, neither published nor given up yet.
    transition: Option<Transition>,
    bound: Bound,
}

/// A prepared transfer of a served admission.
struct Transition {
    operation: Vec<u8>,
    next: wire::AdmissionIdentity,
    policy: Arc<Policy>,
}

impl Transition {
    fn next_key(&self) -> AdmissionKey {
        key_of(&self.next)
    }
}

fn key_of(identity: &wire::AdmissionIdentity) -> AdmissionKey {
    AdmissionKey {
        epoch: identity.network_epoch.clone(),
        mark: identity.mark,
    }
}

impl Served {
    /// Gives the sockets a prepared transfer retagged their marks back, and forgets it. It is
    /// kept where a listener does not take its mark: no guest would be answered.
    fn give_up_transition(&mut self, tagger: &SocketTagger) -> Result<(), ListenerUnmarked> {
        if self.transition.is_some() {
            self.admission.sockets.restore(tagger)?;
            self.transition = None;
        }
        Ok(())
    }
}

/// An answer of the worker.
#[derive(Debug)]
pub enum Reply {
    /// Said at once.
    Now(wire::from_net::Message),
    /// `Retired` of an admission, said once what ran for it has ended.
    Gone(Ending),
}

/// A retired admission of which something still runs.
#[derive(Clone, Debug)]
pub struct Ending {
    key: wire::AdmissionKey,
    /// What ran under the key: of more than one admission where it was admitted anew.
    tasks: Vec<TaskTracker>,
}

impl Ending {
    /// Waits for the last of it, however long that takes: until then a socket of the admission
    /// may be open. Answers the key.
    pub async fn over(self) -> wire::AdmissionKey {
        let ended = async {
            for tasks in &self.tasks {
                tasks.wait().await;
            }
        };
        tokio::pin!(ended);
        if tokio::time::timeout(ENDS_WITHIN, &mut ended).await.is_err() {
            tracing::warn!(
                epoch = %self.key.network_epoch,
                mark = self.key.mark,
                tasks = self.tasks.iter().map(TaskTracker::len).sum::<usize>(),
                "a retired admission has not ended yet: its retirement is not confirmed"
            );
            ended.await;
        }
        self.key
    }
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
    /// The keys of replaced admissions, each naming the one that serves in its place.
    aliases: HashMap<AdmissionKey, AdmissionKey>,
    /// What still runs for the admissions retired, by key.
    ending: HashMap<AdmissionKey, Vec<TaskTracker>>,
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
            ending: HashMap::new(),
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
    ) -> Vec<Reply> {
        use wire::from_net::Message as Out;
        use wire::to_net::Message as In;
        self.ending.retain(|_, tasks| {
            tasks.retain(|tasks| !tasks.is_empty());
            !tasks.is_empty()
        });
        let now = |message| vec![Reply::Now(message)];
        match message {
            In::State(state) => self.state(state),
            In::Admit(admit) => now(self.admit(admit, descriptor, now_ms)),
            In::Retire(retire) => vec![self.gone(retire.key.unwrap_or_default())],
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
            In::PolicyTransfer(transfer) => now(self.transfer(&transfer)),
            In::Usage(ask) => now(Out::Usage(self.usage(&ask))),
            In::Inspect(_) => now(Out::Inventory(self.inventory())),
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
                now(Out::ExportAdded(wire::ExportAdded {
                    ask: add.ask,
                    refused,
                }))
            }
            // Routes are owner ingress's.
            In::Route(_) | In::Unroute(_) | In::Resumed(_) => Vec::new(),
        }
    }

    fn state(&mut self, state: wire::State) -> Vec<Reply> {
        let permitted: HashSet<AdmissionKey> =
            state.admissions.iter().map(AdmissionKey::of).collect();
        let mut unlisted = Vec::new();
        for (key, served) in &mut self.served {
            let next = served.transition.as_ref().map(Transition::next_key);
            let next_permitted = next.is_some_and(|next| permitted.contains(&next));
            if !permitted.contains(key) {
                // The replacement alone: its own `Admit` follows and publishes it.
                if !next_permitted {
                    unlisted.push(key.clone());
                }
            } else if !next_permitted {
                // One whose listener does not take its mark is bound again at its `Admit`.
                let _ = served.give_up_transition(&self.tagger);
            }
        }
        for key in &unlisted {
            self.retire(key);
        }
        state
            .retiring
            .into_iter()
            .map(|key| self.gone(key))
            .collect()
    }

    /// Retires `key` and answers for it once it is gone. The key of an admission that a live
    /// update replaced holds nothing any more: it goes, and its replacement serves on.
    fn gone(&mut self, key: wire::AdmissionKey) -> Reply {
        let named = AdmissionKey::of(&key);
        if self.aliases.remove(&named).is_none() {
            self.retire(&named);
        }
        match self.ending.get(&named) {
            Some(tasks) => Reply::Gone(Ending {
                key,
                tasks: tasks.clone(),
            }),
            None => Reply::Now(wire::from_net::Message::Retired(wire::Retired {
                key: Some(key),
            })),
        }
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
        // baseline stay, and nothing is bound. A live update prepared for it was given up.
        let mut stands = self
            .served
            .get(&admission_key)
            .is_some_and(|served| served.admission.identity == admission.identity)
            && self.serves_as(&admission_key, &admission, admit.exports.is_some());
        if stands
            && let Some(served) = self.served.get_mut(&admission_key)
            && let Err(error) = served.give_up_transition(&self.tagger)
        {
            tracing::warn!(sandbox = %admission.identity.sandbox_id, %error, "an admission's listeners are bound again");
            stands = false;
        }
        // One prepared as another's replacement is published: that is what the node has made of
        // the live update.
        if !stands
            && let Some(previous) = self.prepared_as(&admission.identity)
            && self.serves_as(&previous, &admission, admit.exports.is_some())
        {
            match self.publish(&previous, &admission.identity) {
                Ok(()) => stands = true,
                Err(reason) => tracing::warn!(
                    sandbox = %admission.identity.sandbox_id,
                    %reason,
                    "a prepared live update is not published: its admission is bound anew"
                ),
            }
        }
        if stands {
            // Its table takes each entry it lacked.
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
        // What is served under the key, or at one of its listeners, goes first.
        let mut executions = HashSet::new();
        let mut predecessors = Vec::new();
        for (key, served) in &self.served {
            let listens = |address| served.admission.listeners.contains(address);
            if *key == admission_key || admission.listeners.iter().any(listens) {
                predecessors.push(key.clone());
            } else {
                executions.insert(served.admission.execution());
            }
        }
        if !executions.contains(&admission.execution())
            && executions.len() >= self.settings.max_executions as usize
        {
            return refused("the group serves as many executions as it takes".into());
        }
        for predecessor in &predecessors {
            self.retire(predecessor);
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
                transition: None,
                bound,
            },
        );
        METRICS.admissions.set(self.served.len() as i64);
        wire::from_net::Message::Admitted(wire::Admitted {
            key,
            exports: admit.exports.is_some(),
        })
    }

    /// Whether what is served under `key` listens, forwards and exports as `admission` asks,
    /// which has an export table where `exports`.
    fn serves_as(&self, key: &AdmissionKey, admission: &Admission, exports: bool) -> bool {
        self.served.get(key).is_some_and(|served| {
            let served = &served.admission;
            served.listeners == admission.listeners
                && served.forwards == admission.forwards
                && served.export_guests == admission.export_guests
                && served.exports.is_some() == exports
        })
    }

    /// The served admission for which a live update to exactly `next` is prepared.
    fn prepared_as(&self, next: &wire::AdmissionIdentity) -> Option<AdmissionKey> {
        let mut served = self.served.iter();
        served
            .find(|(_, served)| {
                let transition = served.transition.as_ref();
                transition.is_some_and(|transition| transition.next == *next)
            })
            .map(|(key, _)| key.clone())
    }

    /// Stops serving `key` (or the admission a transfer re-keyed from it): its flows end, its
    /// sockets close. Until the last of them has, `key` is ending, and so is each key that
    /// named the admission.
    pub fn retire(&mut self, key: &AdmissionKey) {
        let target = self
            .aliases
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.clone());
        if let Some(served) = self.served.remove(&target) {
            served.admission.cut.cancel();
            served.admission.budget.leave();
            // The listeners close here, in this call: another admission may bind their
            // addresses at once.
            drop(served.bound);
            let tasks = &served.admission.tasks;
            tasks.close();
            if !tasks.is_empty() {
                let aliases = self.aliases.iter().filter(|(_, named)| **named == target);
                let keys: Vec<_> = aliases.map(|(alias, _)| alias.clone()).collect();
                for key in keys.into_iter().chain([target.clone()]) {
                    self.ending.entry(key).or_default().push(tasks.clone());
                }
            }
        }
        self.aliases
            .retain(|alias, named| alias != key && *named != target);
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

    fn transfer(&mut self, transfer: &wire::PolicyTransfer) -> wire::from_net::Message {
        let phase = wire::PolicyTransferPhase::try_from(transfer.phase)
            .unwrap_or(wire::PolicyTransferPhase::Unspecified);
        let outcome = match (&transfer.previous, &transfer.next) {
            (Some(previous), Some(next)) => {
                let previous = key_of(previous);
                match phase {
                    wire::PolicyTransferPhase::Prepare => {
                        self.prepare(&previous, next, &transfer.operation)
                    }
                    wire::PolicyTransferPhase::Publish => self
                        // What came in since the preparation goes over with the rest, and a
                        // preparation that a new connection gave up is made again.
                        .prepare(&previous, next, &transfer.operation)
                        .and_then(|()| self.publish(&previous, next)),
                    wire::PolicyTransferPhase::Close => {
                        self.give_up(&previous, &transfer.operation)
                    }
                    wire::PolicyTransferPhase::Unspecified => Err("no phase".into()),
                }
            }
            _ => Err("the transfer names no admission".to_owned()),
        };
        wire::from_net::Message::PolicyTransferAck(wire::PolicyTransferAck {
            operation: transfer.operation.clone(),
            key: transfer.next.as_ref().map(|next| key_of(next).to_wire()),
            phase: transfer.phase,
            error: outcome.err(),
        })
    }

    /// Prepares a transfer: each proven flow of the served admission that passes the
    /// replacement's policy has its sockets retagged with the replacement's mark; every other
    /// flow is cut. One published already is left as it is.
    fn prepare(
        &mut self,
        previous: &AdmissionKey,
        next: &wire::AdmissionIdentity,
        operation: &[u8],
    ) -> Result<(), String> {
        let target = self.aliases.get(previous).unwrap_or(previous);
        let Some(served) = self.served.get_mut(target) else {
            return Err("the previous admission is not served here".into());
        };
        if *target == key_of(next) {
            return Ok(());
        }
        let policy = if next.policy_digest.is_empty() {
            Arc::new(Policy::allow_all())
        } else {
            match self.bindings.get(&next.policy_digest) {
                Some(policy) => Arc::clone(policy),
                None => return Err(format!("no prepared policy {}", next.policy_digest)),
            }
        };
        let judge = Judge {
            denials: Arc::clone(&self.denials),
            policy: Arc::clone(&policy),
        };
        // Kept before the first socket is retagged: what is retagged can be given back.
        served.transition = Some(Transition {
            operation: operation.to_vec(),
            next: next.clone(),
            policy,
        });
        let admission = &served.admission;
        let retagged = admission
            .sockets
            .prepare(admission.identity.mark, next.mark, &judge, &self.tagger)
            .map_err(|error| error.to_string())?;
        tracing::info!(
            sandbox = %admission.identity.sandbox_id,
            kept = retagged.kept,
            cut = retagged.cut,
            "a live update retagged the admission's flows"
        );
        Ok(())
    }

    /// Publishes the transfer prepared for the admission `previous`: it is re-keyed to `next`,
    /// takes its identity (new connections carry its mark) and its policy, and the previous key
    /// names it still. Its flows, baseline and sockets carry on. One published already is left
    /// as it is.
    fn publish(
        &mut self,
        previous: &AdmissionKey,
        next: &wire::AdmissionIdentity,
    ) -> Result<(), String> {
        let target = self
            .aliases
            .get(previous)
            .cloned()
            .unwrap_or_else(|| previous.clone());
        let next_key = key_of(next);
        if target == next_key {
            return Ok(());
        }
        let Some(mut served) = self.served.remove(&target) else {
            return Err("the previous admission is not served here".into());
        };
        let Some(transition) = served
            .transition
            .take_if(|transition| transition.next == *next)
        else {
            self.served.insert(target, served);
            return Err("no such transfer is prepared".into());
        };
        let old = &served.admission;
        let replacement = Arc::new(Admission {
            identity: next.clone(),
            listeners: old.listeners.clone(),
            forwards: old.forwards.clone(),
            baseline: old.baseline,
            budget: old.budget.clone(),
            cut: old.cut.clone(),
            judge: Judge {
                denials: Arc::clone(&self.denials),
                policy: transition.policy,
            },
            denial_log: parking_lot::Mutex::new(crate::audit::DenialLog::new(
                tokio::time::Instant::now(),
            )),
            sockets: Arc::clone(&old.sockets),
            export_guests: old.export_guests.clone(),
            exports: old.exports.clone(),
            export_reads: Arc::clone(&old.export_reads),
            tasks: old.tasks.clone(),
            successor: std::sync::OnceLock::new(),
        });
        old.sockets.settle();
        self.exports.write().rekey(&target, &next_key);
        // The listeners bound for the old admission serve each new flow under its successor.
        let _ = old.successor.set(Arc::clone(&replacement));
        self.served.insert(
            next_key.clone(),
            Served {
                admission: replacement,
                transition: None,
                bound: served.bound,
            },
        );
        for alias in self.aliases.values_mut() {
            if *alias == target {
                *alias = next_key.clone();
            }
        }
        self.aliases.remove(&next_key);
        self.aliases.insert(target, next_key);
        Ok(())
    }

    /// Gives up the transfer of `operation` prepared for the admission `previous`: the sockets
    /// it retagged have their marks back. One that was published, or given up already, is left as
    /// it is, and so is another operation's, which is an error.
    fn give_up(&mut self, previous: &AdmissionKey, operation: &[u8]) -> Result<(), String> {
        let Some(served) = self.served.get_mut(previous) else {
            return Ok(());
        };
        if let Some(transition) = &served.transition
            && transition.operation != operation
        {
            return Err("another live update of the admission is prepared".into());
        }
        served
            .give_up_transition(&self.tagger)
            .map_err(|error| error.to_string())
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

    /// The worker and every key it serves, a prepared replacement's beside its admission's: a
    /// control process that starts again states one of the two.
    fn inventory(&self) -> wire::Inventory {
        let owned = |identity: &wire::AdmissionIdentity| wire::AdmissionOwnership {
            key: Some(key_of(identity).to_wire()),
            sandbox_id: identity.sandbox_id.clone(),
            generation: identity.generation,
        };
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
                .flat_map(|served| {
                    let prepared = served
                        .transition
                        .as_ref()
                        .map(|transition| &transition.next);
                    std::iter::once(&served.admission.identity).chain(prepared)
                })
                .map(owned)
                .collect(),
        }
    }
}

#[cfg(test)]
#[path = "worker.test.rs"]
mod tests;
