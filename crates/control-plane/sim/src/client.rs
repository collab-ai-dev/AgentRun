//! The create boundary of a run, as an API server runs it on a replica: a take of idle warm
//! stock first, then the approximate quota's acquire (with its degradation), then the placement
//! step; and what the caller is answered: the placed sandbox, a refusal with its public code (and
//! the sandbox IDs of its attempts), or an ambiguous outcome with the sandbox IDs it may have
//! left. A charge is given back only when the create leaves no sandbox and no unknown attempt.

use std::collections::BTreeSet;

use agentrun_cp_admin::CallError;
use agentrun_cp_admin::CallResult;
use agentrun_cp_derived::Acquire;
use agentrun_cp_placement::engine::{
    Born, CreateKind, Outcome, PlaceRequest, Reason, StockTake, Unplaceable,
};
use agentrun_cp_placement::takes::{Reservation, TakeAnswer};
use agentrun_domain::{Budget, ReturnMargin, Size, TtlSecs};
use agentrun_error::{PublicAnswer, PublicCode};
use agentrun_identity::{OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models::{InternalErrorCode, WarmCreated};
use agentrun_scheduling::{
    FailureClass, MEMORY, NodeKey, PlacementConstraints, QuotaDecision, ResourceVector, SANDBOX,
    TokenBucket, UnixMs, Unplaced, VCPU, WarmKeyText,
};

use crate::event::Event;
use crate::exec::{Slot, poll_once};
use crate::invariants::ViolationKind;
use crate::net::{CallKind, LOOK_TIMEOUT_MS, LostTake, TAKE_TIMEOUT_MS};
use crate::node::Start;
use crate::sim::{Phase, Simulation};

/// How long an API server waits for a stock build.
pub const STOCK_BUILD_TIMEOUT_MS: u64 = 30_000;

/// The nodes a take asks at most.
const TAKE_ASKS: usize = 3;

/// When a take that was not answered is looked for at its node, from its exchange's end.
const LOST_TAKE_LOOKS_MS: [u64; 3] = [250, 1_000, 3_000];

/// How the caller's create holds its tenant's quota.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charge {
    /// No charge: the tenant has no quota.
    Nothing,
    /// One charge in the derived state's counter.
    Held,
    /// Admitted from the replica's local bucket while the derived state could not answer.
    Local,
}

/// What a caller was answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientOutcome {
    /// A sandbox was placed for it.
    Placed {
        /// The node.
        node: NodeKey,
        /// The sandbox.
        sandbox: SandboxId,
    },
    /// Idle warm stock was taken for it.
    Taken {
        /// The node.
        node: NodeKey,
        /// The sandbox.
        sandbox: SandboxId,
    },
    /// Refused, with its public answer and the sandbox IDs of its attempts.
    Refused {
        /// The public answer.
        answer: PublicAnswer,
        /// Its attempts' sandbox IDs.
        sandboxes: Vec<SandboxId>,
    },
    /// The outcome is unknown: these sandboxes may exist.
    Ambiguous {
        /// The sandbox IDs.
        sandboxes: Vec<SandboxId>,
    },
    /// The replica died before it answered: its attempts' sandboxes may exist.
    Lost {
        /// The sandbox IDs.
        sandboxes: Vec<SandboxId>,
    },
}

impl ClientOutcome {
    /// The outcome's name, for the report.
    pub fn name(&self) -> String {
        match self {
            ClientOutcome::Placed { .. } => "placed".to_owned(),
            ClientOutcome::Taken { .. } => "taken".to_owned(),
            ClientOutcome::Refused { answer, .. } => format!("refused:{}", answer.code.as_str()),
            ClientOutcome::Ambiguous { .. } => "ambiguous".to_owned(),
            ClientOutcome::Lost { .. } => "lost".to_owned(),
        }
    }

    /// The sandboxes the caller was told of.
    pub fn sandboxes(&self) -> Vec<SandboxId> {
        match self {
            ClientOutcome::Placed { sandbox, .. } | ClientOutcome::Taken { sandbox, .. } => {
                vec![*sandbox]
            }
            ClientOutcome::Refused { sandboxes, .. }
            | ClientOutcome::Ambiguous { sandboxes }
            | ClientOutcome::Lost { sandboxes } => sandboxes.clone(),
        }
    }
}

/// A warm controller's stock build, answered when it settles.
#[derive(Debug)]
pub struct StockBuild {
    /// Where the answer goes.
    pub slot: Slot<CallResult<WarmCreated>>,
}

/// One create of a run.
#[derive(Debug)]
pub struct CreateRecord {
    /// The operation.
    pub operation: OperationId,
    /// The tenant.
    pub tenant: TenantId,
    /// The tenant's index.
    pub tenant_index: usize,
    /// The replica that serves it, and its start.
    pub replica: (usize, u64),
    /// When it arrived.
    pub arrival: UnixMs,
    /// Its lateness bound.
    pub not_after: UnixMs,
    /// Its resources.
    pub request: ResourceVector,
    /// Its quota charge.
    pub charge: Charge,
    /// When its charge was taken.
    pub acquired_at: Option<UnixMs>,
    /// The warm key it may take from.
    pub warm_key: Option<WarmKeyText>,
    /// The sandbox of stock its take has reserved.
    pub reserved: Option<Reservation>,
    /// The nodes its take has asked.
    pub asked: Vec<NodeKey>,
    /// The warm controller's build, for a stock build.
    pub stock: Option<StockBuild>,
    /// Repeats of a stock build's operation, answered with it.
    pub waiters: Vec<Slot<CallResult<WarmCreated>>>,
    /// Whether the placement step holds it.
    pub submitted: bool,
    /// Every node an attempt went to, as the simulation saw the dispatches.
    pub attempts: BTreeSet<NodeKey>,
    /// What the caller was answered.
    pub outcome: Option<ClientOutcome>,
    /// When.
    pub answered_at: Option<UnixMs>,
    /// Whether the API server stopped waiting at the timeout: the engine's later settle goes
    /// to nobody.
    pub timed_out: bool,
    /// How long its tenant keeps a placed sandbox.
    pub dwell_ms: u64,
}

/// Whether a create that was not placed is ambiguous.
pub fn ambiguous(why: &Reason) -> bool {
    matches!(
        why,
        Reason::Unplaced(Unplaced::OutcomeAmbiguous)
            | Reason::Failed {
                class: FailureClass::Ambiguous,
                ..
            }
    )
}

impl Simulation {
    /// Picks the next replica that runs, in turn.
    fn pick_replica(&mut self) -> Option<usize> {
        let n = self.replicas.len();
        for i in 0..n {
            let r = (self.next_replica + i) % n;
            if self.replicas[r].up {
                self.next_replica = (r + 1) % n;
                return Some(r);
            }
        }
        None
    }

    fn resources(vcpus: u32, mem_mib: u64) -> ResourceVector {
        ResourceVector::of(&[
            (MEMORY, mem_mib << 20),
            (SANDBOX, 1),
            (VCPU, u64::from(vcpus) * 1_000),
        ])
        .unwrap_or_default()
    }

    /// The workload's next create arrives at an API server.
    pub(crate) fn arrive(&mut self) {
        if self.phase != Phase::Load {
            return;
        }
        self.next_arrival();
        let t = self.draw_tenant();
        self.arrival_of(t);
    }

    /// A create of tenant `t` arrives at one of the API servers.
    pub(crate) fn arrival_of(&mut self, t: usize) {
        let now = self.clock.now();
        let Some(r) = self.pick_replica() else {
            self.stats.unserved += 1;
            return;
        };
        let tenant = self.tenants[t].clone();
        // The shape is a domain value: a create of an invalid size never reaches placement.
        let Ok(size) = Size::new(tenant.plan.vcpus, tenant.plan.mem_mib) else {
            self.stats.unserved += 1;
            return;
        };
        let operation = OperationId::from_uuid(Uuid::from_bytes(self.q.rng().bytes16()));
        let timeout = self.config.create_timeout_ms;
        let not_after = match Budget::for_create(timeout, 0, ReturnMargin::DEFAULT) {
            Ok(budget) => UnixMs(budget.not_after(now.0).unix_ms()),
            Err(_) => now.plus(timeout),
        };
        let least = self.config.dwell_min_ms;
        let dwell = (self.q.rng()).between(least, self.config.dwell_max_ms.max(least));
        self.stats.arrivals += 1;
        self.answer_due(operation, self.config.create_timeout_ms);
        self.creates.insert(
            operation,
            CreateRecord {
                operation,
                tenant: tenant.id,
                tenant_index: t,
                replica: (r, self.replicas[r].generation),
                arrival: now,
                not_after,
                request: Self::resources(size.vcpus(), size.mem_mib()),
                charge: Charge::Nothing,
                acquired_at: None,
                warm_key: tenant.warm_key.clone(),
                reserved: None,
                asked: Vec::new(),
                stock: None,
                waiters: Vec::new(),
                submitted: false,
                attempts: BTreeSet::new(),
                outcome: None,
                answered_at: None,
                timed_out: false,
                dwell_ms: dwell,
            },
        );
        // The API server's wait ends at the timeout; an answer that arrives at that instant is
        // taken first, as a timeout polls its future before its timer.
        self.q
            .at(now.plus(timeout + 1), Event::ClientTimeout(operation));
        if self.q.rng().chance(self.config.faults.caller_leaves_ppm) {
            let wait = self.q.rng().between(1, timeout);
            self.q.at(now.plus(wait), Event::ClientLeave(operation));
        }
        if self.try_take(operation) {
            return;
        }
        self.place(operation);
    }

    /// Has a create's take ask the next node its replica sees holding idle stock of its key;
    /// answers whether one was asked.
    fn try_take(&mut self, operation: OperationId) -> bool {
        let now = self.clock.now();
        let Some(record) = self.creates.get_mut(&operation) else {
            return false;
        };
        let (r, generation) = record.replica;
        let (Some(key), tenant) = (record.warm_key.clone(), record.tenant) else {
            return false;
        };
        let replica = &self.replicas[r];
        if !replica.up || replica.generation != generation || record.asked.len() == TAKE_ASKS {
            return false;
        }
        let held = (tenant, key.clone());
        let Some(reserved) = replica.reserve_stock(&held, &operation, &record.asked, now) else {
            return false;
        };
        let node = reserved.node().clone();
        record.asked.push(node.clone());
        record.reserved = Some(reserved);
        self.stats.takes += 1;
        self.send_call(
            node,
            CallKind::Take {
                operation,
                tenant,
                key,
            },
            TAKE_TIMEOUT_MS,
        );
        true
    }

    /// A take's answer (`None` when the call got none): the taken sandbox, or on to the next node
    /// that holds stock, and to placement.
    /// After a take that was not answered the create goes on under an operation of its own, and
    /// what the take took is looked for and killed.
    pub(crate) fn take_answered(
        &mut self,
        operation: OperationId,
        node: &NodeKey,
        answer: Option<Option<SandboxId>>,
    ) {
        let now = self.clock.now();
        let Some(record) = self.creates.get_mut(&operation) else {
            return;
        };
        let replica = record.replica;
        let waits = record.outcome.is_none();
        if let Some(reserved) = record.reserved.take() {
            let answer = match answer {
                None => TakeAnswer::Unanswered,
                Some(None) => TakeAnswer::NoneLeft,
                Some(Some(_)) => TakeAnswer::Taken,
            };
            self.replicas[replica.0].take_answered(reserved, answer, now);
        }
        match answer {
            None => {
                let lost = LostTake {
                    take: operation,
                    replica,
                    since: self.clock.now(),
                    look: 0,
                };
                self.look_later(lost, node.clone());
                if waits {
                    let create = self.goes_on(operation);
                    self.place(create);
                }
            }
            Some(Some(sandbox)) if waits => {
                self.stats.taken += 1;
                self.answer(
                    operation,
                    ClientOutcome::Taken {
                        node: node.clone(),
                        sandbox,
                    },
                );
            }
            Some(None) if waits => {
                if !self.try_take(operation) {
                    self.place(operation);
                }
            }
            Some(_) => {}
        }
    }

    /// Gives the create of an unanswered take an operation of its own.
    fn goes_on(&mut self, take: OperationId) -> OperationId {
        let create = OperationId::from_uuid(Uuid::from_bytes(self.q.rng().bytes16()));
        if let Some(mut record) = self.creates.remove(&take) {
            record.operation = create;
            self.creates.insert(create, record);
            self.lost_takes.insert(take, create);
        }
        create
    }

    /// The create that began as `operation`: another where its take was not answered.
    pub(crate) fn create_of(&self, operation: OperationId) -> OperationId {
        self.lost_takes
            .get(&operation)
            .copied()
            .unwrap_or(operation)
    }

    /// Asks the node of a lost take at the next of its instants, if one is left.
    fn look_later(&mut self, lost: LostTake, node: NodeKey) {
        let Some(after) = LOST_TAKE_LOOKS_MS.get(lost.look) else {
            self.unsettled_takes.insert(lost.take);
            return;
        };
        let at = lost.since.plus(*after).max(self.clock.now());
        self.q.at(at, Event::LookForTake(lost, node));
    }

    /// Asks a node what became of a take it did not answer. The search dies with its replica.
    pub(crate) fn look_for_take(&mut self, lost: LostTake, node: NodeKey) {
        let (r, generation) = lost.replica;
        if !self.replicas[r].up || self.replicas[r].generation != generation {
            self.unsettled_takes.insert(lost.take);
            return;
        }
        self.send_call(node, CallKind::Disposition(lost), LOOK_TIMEOUT_MS);
    }

    /// What a node knows of a lost take: the sandbox it names is killed, whatever it is.
    pub(crate) fn lost_take_found(
        &mut self,
        lost: LostTake,
        node: NodeKey,
        found: Option<SandboxId>,
    ) {
        let Some(sandbox) = found else {
            let look = lost.look + 1;
            self.look_later(LostTake { look, ..lost }, node);
            return;
        };
        self.stats.takes_reaped += 1;
        self.strays.insert(sandbox);
        self.kill_sandbox(sandbox);
    }

    /// The quota's acquire and the placement step of a create.
    fn place(&mut self, operation: OperationId) {
        let Some(record) = self.creates.get(&operation) else {
            return;
        };
        let (r, generation) = record.replica;
        let t = record.tenant_index;
        if !self.replicas[r].up || self.replicas[r].generation != generation {
            let sandboxes = Vec::new();
            self.answer(operation, ClientOutcome::Lost { sandboxes });
            return;
        }
        let tenant = self.tenants[t].clone();
        let charge = match self.acquire(t, r) {
            Ok(charge) => charge,
            Err(answer) => {
                self.answer(
                    operation,
                    ClientOutcome::Refused {
                        answer,
                        sandboxes: Vec::new(),
                    },
                );
                return;
            }
        };
        let Some(record) = self.creates.get_mut(&operation) else {
            return;
        };
        record.charge = charge;
        if charge == Charge::Held {
            record.acquired_at = Some(self.clock.now());
        }
        let of_key = |key: Option<&WarmKeyText>| Start {
            tenant: tenant.id.to_string(),
            ttl_secs: TtlSecs::new(self.config.ttl_secs).map_or(300, TtlSecs::secs),
            warm_key: key.map(|k| k.as_str().to_owned()),
        };
        let (start, kind) = match (&record.stock, record.warm_key.clone()) {
            (Some(_), Some(key)) => (of_key(Some(&key)), CreateKind::Build { key }),
            (_, key) => {
                let stock = key.map(|key| StockTake {
                    take: of_key(Some(&key)).encode(),
                    key,
                });
                (of_key(None), CreateKind::Create { stock })
            }
        };
        let request = PlaceRequest {
            operation,
            tenant: tenant.id,
            arrival: record.arrival,
            not_after: record.not_after,
            queue_until: UnixMs(u64::MAX),
            request: record.request.clone(),
            meanings: Vec::new(),
            constraints: PlacementConstraints::default(),
            workload: start.encode(),
            kind,
        };
        let now = self.clock.now();
        match self.replicas[r].submit(request, now) {
            Ok(()) => {
                if let Some(record) = self.creates.get_mut(&operation) {
                    record.submitted = true;
                }
                self.wake(r);
            }
            Err(reason) => {
                self.release(t, charge, operation);
                let answer = Unplaceable::before_any_attempt(reason).public_answer();
                self.answer(
                    operation,
                    ClientOutcome::Refused {
                        answer,
                        sandboxes: Vec::new(),
                    },
                );
            }
        }
    }

    /// The approximate quota's acquire: the charge, or the refusal's answer.
    fn acquire(&mut self, t: usize, r: usize) -> Result<Charge, PublicAnswer> {
        let tenant = self.tenants[t].clone();
        if tenant.quota.mode != agentrun_scheduling::QuotaMode::Approx {
            return Ok(Charge::Nothing);
        }
        let _guard = self.runtime.enter();
        let acquired = poll_once(self.quota.acquire(
            tenant.id.as_str(),
            tenant.quota.limit,
            tenant.quota.margin,
            1,
            0,
        ));
        drop(_guard);
        match acquired {
            Some(Ok(Acquire::Granted { .. })) => {
                self.stats.quota_granted += 1;
                Ok(Charge::Held)
            }
            Some(Ok(Acquire::Full)) => {
                self.stats.quota_full += 1;
                Err(PublicCode::QuotaExceeded.answer())
            }
            Some(Ok(Acquire::Uncounted) | Err(_)) | None => {
                self.stats.quota_unanswered += 1;
                match tenant.quota.unavailable() {
                    QuotaDecision::Admit => Ok(Charge::Nothing),
                    QuotaDecision::Unavailable | QuotaDecision::Exceeded => {
                        Err(PublicAnswer::DEPENDENCY_AWAY)
                    }
                    QuotaDecision::LocalRateLimit => {
                        let now = self.clock.now();
                        let capacity = tenant.policy.local_bucket_capacity;
                        let rate = tenant.policy.local_refill_per_second.max(0.0).ceil() as u64;
                        let bucket = self
                            .local_buckets
                            .entry((r, tenant.id))
                            .or_insert_with(|| TokenBucket::new(rate.max(1), capacity, now));
                        if bucket.try_take(now) {
                            self.stats.local_admits += 1;
                            Ok(Charge::Local)
                        } else {
                            Err(PublicCode::QuotaExceeded.answer())
                        }
                    }
                }
            }
        }
    }

    /// Gives the charge of `operation` back: it was not placed, or stock took its place.
    fn release(&mut self, t: usize, charge: Charge, operation: OperationId) {
        if charge == Charge::Held {
            self.give_back(t, operation, None);
        }
    }

    /// A kill ended a sandbox of its tenant: the replica that asked for it gives the charge of the
    /// run back, however the run was admitted.
    pub(crate) fn kill_returned(&mut self, sandbox: SandboxId) {
        let Some(life) = self.lives.get(&sandbox) else {
            return;
        };
        let by_kill = matches!(life.ended, Some((_, crate::node::EndReason::Killed)));
        let (tenant, operation) = (life.tenant, life.operation);
        let t = self
            .tenants
            .iter()
            .position(|t| t.id == tenant && t.quota.mode == agentrun_scheduling::QuotaMode::Approx);
        if let (true, Some(t)) = (by_kill, t) {
            self.give_back(t, operation, Some(sandbox));
        }
    }

    /// Lowers the tenant's counter by the one charge that `operation` took, for `sandbox` where it
    /// had one.
    fn give_back(&mut self, t: usize, operation: OperationId, sandbox: Option<SandboxId>) {
        let tenant = self.tenants[t].id;
        let _guard = self.runtime.enter();
        let released = poll_once(self.quota.give_back(tenant.as_str(), 1));
        if !matches!(released, Some(Ok(_))) {
            self.stats.quota_release_failed += 1;
            return;
        }
        self.stats.quota_returned += 1;
        self.returned_past_the_count(tenant, operation, sandbox);
    }

    /// Records an attempt of `operation` at `node`.
    pub(crate) fn attempted(&mut self, operation: OperationId, node: &NodeKey) {
        if let Some(record) = self.creates.get_mut(&operation) {
            record.attempts.insert(node.clone());
        }
    }

    /// The sandbox IDs of `nodes`' attempts of `operation`.
    fn attempt_ids(
        &self,
        tenant: TenantId,
        operation: OperationId,
        nodes: &[NodeKey],
    ) -> Vec<SandboxId> {
        nodes
            .iter()
            .filter_map(|key| self.attempt_sandbox(tenant, operation, key))
            .collect()
    }

    /// The placement step answered.
    pub(crate) fn settled(&mut self, operation: OperationId, outcome: Outcome) {
        let Some(record) = self.creates.get(&operation) else {
            self.violate(
                ViolationKind::Unresolved,
                format!("operation {operation} settled with no caller"),
            );
            return;
        };
        let (tenant, t, charge) = (record.tenant, record.tenant_index, record.charge);
        if record.timed_out {
            // The caller was answered at its timeout: what was placed since is nobody's.
            if let Ok(placed) = outcome {
                self.stray(&placed.node, operation, placed.sandbox);
            }
            return;
        }
        match outcome {
            Ok(placed) if placed.born == Born::Stock => {
                // The build of the stock holds its quota.
                self.stats.taken_by_offer += 1;
                self.release(t, charge, operation);
                self.answer(
                    operation,
                    ClientOutcome::Taken {
                        node: placed.node,
                        sandbox: placed.sandbox,
                    },
                );
            }
            Ok(placed) => {
                let named = self.attempt_sandbox(tenant, operation, &placed.node);
                if named != Some(placed.sandbox) {
                    self.violate(
                        ViolationKind::PlacedTwice,
                        format!(
                            "operation {operation} was placed as {} on {}, not the sandbox its attempt names",
                            placed.sandbox, placed.node
                        ),
                    );
                }
                self.answer(
                    operation,
                    ClientOutcome::Placed {
                        node: placed.node,
                        sandbox: placed.sandbox,
                    },
                );
            }
            Err(why) => {
                let mut sandboxes = why.sandboxes.clone();
                sandboxes.extend(self.attempt_ids(tenant, operation, &why.unnamed));
                for node in &why.attempts {
                    let known = self
                        .creates
                        .get(&operation)
                        .is_some_and(|r| r.attempts.contains(node));
                    if !known {
                        self.violate(
                            ViolationKind::Unresolved,
                            format!(
                                "operation {operation} lists an attempt at {node} it never dispatched"
                            ),
                        );
                    }
                }
                if why.leaves_no_sandbox() {
                    self.release(t, charge, operation);
                }
                let outcome = if ambiguous(&why.reason) {
                    ClientOutcome::Ambiguous { sandboxes }
                } else {
                    ClientOutcome::Refused {
                        answer: why.public_answer(),
                        sandboxes,
                    }
                };
                self.answer(operation, outcome);
            }
        }
    }

    /// Answers the caller once.
    pub(crate) fn answer(&mut self, operation: OperationId, outcome: ClientOutcome) {
        let now = self.clock.now();
        self.checks.dirty = true;
        self.trace_line(|| format!("answer {operation} {outcome:?}"));
        let Some(record) = self.creates.get_mut(&operation) else {
            return;
        };
        if let Some(first) = &record.outcome {
            let detail = format!(
                "operation {operation} answered {} after {}",
                outcome.name(),
                first.name()
            );
            self.violate(ViolationKind::PlacedTwice, detail);
            return;
        }
        record.outcome = Some(outcome.clone());
        record.answered_at = Some(now);
        let dwell = record.dwell_ms;
        let arrival = record.arrival;
        let latency = now.since(arrival);
        let stock = record.stock.take();
        let waiters = std::mem::take(&mut record.waiters);
        let since_start = now.since(self.start);
        self.stats.answered(&outcome, latency, since_start);
        self.stats.trouble.answered(&outcome, arrival, now);
        self.q.trace().fold(operation.as_bytes());
        self.q.trace().fold(outcome.name().as_bytes());
        match &outcome {
            // Warm stock built for the warm controller is no caller's until a create takes it.
            ClientOutcome::Placed { sandbox, .. } | ClientOutcome::Taken { sandbox, .. }
                if stock.is_none() =>
            {
                if let Some(other) = self.given.insert(*sandbox, operation)
                    && other != operation
                {
                    self.violate(
                        ViolationKind::PlacedTwice,
                        format!("sandbox {sandbox} was given to {other} and to {operation}"),
                    );
                }
                self.q.at(now.plus(dwell), Event::ClientDelete(operation));
            }
            _ => {}
        }
        if let Some(stock) = stock {
            stock.slot.fill(stock_answer(&outcome));
        }
        for waiter in waiters {
            waiter.fill(stock_answer(&outcome));
        }
    }

    /// A caller stops waiting: the engine cancels the operation.
    pub(crate) fn client_leaves(&mut self, operation: OperationId) {
        let operation = self.create_of(operation);
        let Some(record) = self.creates.get(&operation) else {
            return;
        };
        if record.outcome.is_some() || !record.submitted {
            return;
        }
        let (r, generation) = record.replica;
        if !self.replicas[r].up || self.replicas[r].generation != generation {
            return;
        }
        self.stats.callers_left += 1;
        self.replicas[r].cancel(operation);
        self.wake(r);
    }

    /// The create's time ends at the API server: the engine ends the operation and answers what it
    /// may have left. A replica that is gone answers nothing, so its caller is refused here.
    pub(crate) fn client_timeout(&mut self, operation: OperationId) {
        let operation = self.create_of(operation);
        let Some(record) = self.creates.get_mut(&operation) else {
            return;
        };
        if record.outcome.is_some() {
            return;
        }
        let (r, generation) = record.replica;
        let submitted = record.submitted;
        self.stats.timed_out += 1;
        if submitted && self.replicas[r].up && self.replicas[r].generation == generation {
            self.replicas[r].expire(operation);
            self.wake(r);
            return;
        }
        record.timed_out = true;
        self.answer(
            operation,
            ClientOutcome::Refused {
                answer: Reason::DeadlineExceeded.public_answer(),
                sandboxes: Vec::new(),
            },
        );
    }

    /// A tenant deletes its sandbox.
    pub(crate) fn client_deletes(&mut self, operation: OperationId) {
        let Some(record) = self.creates.get(&operation) else {
            return;
        };
        let Some(ClientOutcome::Placed { sandbox, .. } | ClientOutcome::Taken { sandbox, .. }) =
            record.outcome.clone()
        else {
            return;
        };
        self.stats.deletes += 1;
        self.kill_sandbox(sandbox);
        if self.killing.contains(&sandbox) {
            self.returning.insert(sandbox);
        }
    }

    /// A replica died: its callers' requests end with it.
    pub(crate) fn lose_creates(&mut self, r: usize, generation: u64, _now: UnixMs) {
        let lost: Vec<OperationId> = self
            .creates
            .values()
            .filter(|c| c.replica == (r, generation) && c.outcome.is_none())
            .map(|c| c.operation)
            .collect();
        for operation in lost {
            let Some(record) = self.creates.get(&operation) else {
                continue;
            };
            let nodes: Vec<NodeKey> = record.attempts.iter().cloned().collect();
            let sandboxes = self.attempt_ids(record.tenant, operation, &nodes);
            self.answer(operation, ClientOutcome::Lost { sandboxes });
        }
    }

    /// The warm controller asked an API server for one stock sandbox.
    pub(crate) fn warm_create(
        &mut self,
        tenant: TenantId,
        key: WarmKeyText,
        operation: OperationId,
        slot: Slot<CallResult<WarmCreated>>,
        _admin: (usize, u64),
    ) {
        let Some(t) = self.tenants.iter().position(|x| x.id == tenant) else {
            slot.fill(Err(CallError::refused(
                "create warm stock",
                404,
                InternalErrorCode::NotFound,
                "no such tenant",
            )));
            return;
        };
        if let Some(record) = self.creates.get_mut(&operation) {
            // A repeat of one operation is idempotent: it is answered what the first is.
            match &record.outcome {
                None => record.waiters.push(slot),
                Some(outcome) => {
                    slot.fill(stock_answer(outcome));
                }
            }
            return;
        }
        let Some(r) = self.pick_replica() else {
            slot.fill(Err(CallError::transport(
                "create warm stock",
                "no API server",
            )));
            return;
        };
        let plan = self.tenants[t].plan;
        let now = self.clock.now();
        let not_after = now.plus(STOCK_BUILD_TIMEOUT_MS);
        // The API server stops waiting for a stock build as for any create.
        self.q.at(
            now.plus(STOCK_BUILD_TIMEOUT_MS + 1),
            Event::ClientTimeout(operation),
        );
        self.stats.stock_builds += 1;
        self.answer_due(operation, STOCK_BUILD_TIMEOUT_MS);
        self.creates.insert(
            operation,
            CreateRecord {
                operation,
                tenant,
                tenant_index: t,
                replica: (r, self.replicas[r].generation),
                arrival: now,
                not_after,
                request: Self::resources(plan.vcpus, plan.mem_mib),
                charge: Charge::Nothing,
                acquired_at: None,
                warm_key: Some(key),
                reserved: None,
                asked: Vec::new(),
                stock: Some(StockBuild { slot }),
                waiters: Vec::new(),
                submitted: false,
                attempts: BTreeSet::new(),
                outcome: None,
                answered_at: None,
                timed_out: false,
                dwell_ms: 0,
            },
        );
        self.place(operation);
    }
}

/// The warm controller's answer of a stock build's outcome.
fn stock_answer(outcome: &ClientOutcome) -> CallResult<WarmCreated> {
    match outcome {
        ClientOutcome::Placed { sandbox, .. } | ClientOutcome::Taken { sandbox, .. } => {
            Ok(WarmCreated {
                sandbox_id: sandbox.to_string(),
            })
        }
        ClientOutcome::Refused { answer, .. } => Err(CallError::refused(
            "create warm stock",
            answer.status.0,
            internal_code(answer.code),
            "the stock build was refused",
        )),
        ClientOutcome::Ambiguous { .. } | ClientOutcome::Lost { .. } => Err(CallError::transport(
            "create warm stock",
            "the stock build's outcome is unknown",
        )),
    }
}

/// The internal code of a public code, for a refusal the warm controller reads.
fn internal_code(code: PublicCode) -> InternalErrorCode {
    match code {
        PublicCode::QuotaExceeded => InternalErrorCode::QuotaExceeded,
        PublicCode::CapacityUnavailable => InternalErrorCode::CapacityUnavailable,
        PublicCode::SnapshotNotReady => InternalErrorCode::SnapshotNotReady,
        PublicCode::InvalidRequest => InternalErrorCode::InvalidRequest,
        PublicCode::UnsupportedCombination => InternalErrorCode::UnsupportedCombination,
        PublicCode::CreateOutcomeAmbiguous => InternalErrorCode::CreateOutcomeAmbiguous,
        _ => InternalErrorCode::Internal,
    }
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
