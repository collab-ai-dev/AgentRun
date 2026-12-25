//! Every order of the steps that can meet in a round of the warm controller: its calls arrive and
//! are answered one by one, and between any two of them a caller takes stock, a node is lost or
//! misses a beat, the worker dies, an answer is lost or a call arrives long after its caller gave
//! it up. The controller, its tenure and the profiles it reads are the production code; the API
//! servers and the nodes are a model of what they promise.
//!
//! What holds after each step: a key has no more stock than its profile asks for and what a
//! renewal or a call of unknown outcome may add; a kill names only stock that a list of the same
//! round showed; one operation stays one request; no more calls run at once than the setting says.
//! Once the steps are over, the rounds that follow bring every key to exactly its count and then
//! send nothing more.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_admin::config::Settings;
use agentrun_cp_admin::facts::{Drain, FactView, NodeIdentity, WarmHolding};
use agentrun_cp_admin::{CallError, CallResult};
use agentrun_cp_derived::MemoryBackend;
use agentrun_cp_sim::admin::{AdminLoop, AdminParts, AdminProcess, AdminRequest, StreamFrame};
use agentrun_cp_sim::quota::QuotaLog;
use agentrun_cp_sim::rng::SimRng;
use agentrun_cp_sim::schedules::every_order;
use agentrun_cp_sim::store::SimStore;
use agentrun_cp_sim::time::SimClock;
use agentrun_identity::{NodeTag, ProcessEpoch, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models::*;
use agentrun_scheduling::UnixMs;

const TENANT: &str = "t0a1b2c3";
const KEY: &str = "boot-t0a1b2c3-1x512";
const NODES: usize = 2;
/// The rounds in which a cell comes to rest once nothing goes wrong any more.
const ROUNDS_TO_REST: usize = 18;
/// The round after the steps in which the last late calls arrive.
const LATE_ROUND: usize = 6;

/// Where a run begins and what may go wrong in it.
#[derive(Clone, Copy, Debug)]
struct Start {
    /// The profile's count.
    count: usize,
    /// The idle stock at the start.
    stock: usize,
    /// How long the stock has been idle, in seconds.
    age_secs: i64,
    /// The tenant's sandboxes that run at the start, and how many sandboxes it may have.
    running: usize,
    limit: usize,
}

impl Start {
    fn new(count: usize, stock: usize) -> Self {
        Start {
            count,
            stock,
            age_secs: 0,
            running: 0,
            limit: usize::MAX,
        }
    }
}

/// A step of one actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The oldest call of the controller goes on: it arrives, or its answer does. With none under
    /// way the next round begins.
    Oldest,
    /// The newest call goes on, past those before it.
    Newest,
    /// A caller takes the oldest stock, and nobody makes another.
    Take,
    /// The nodes report now, between their beats.
    Report,
    /// The next beat of the first node is lost.
    Mute,
    /// The first node is lost with all that runs there.
    Lose,
    /// The first node is cut off: nobody hears it or reaches it, and its stock lives on.
    Cut,
    /// The first node is heard again, with what it holds.
    Return,
    /// The worker dies. What it sent and has not arrived arrives late.
    Die,
    /// The oldest call that arrived has its answer lost.
    DropAnswer,
    /// The oldest call that has not arrived is given up by its caller, and arrives late.
    Delay,
    /// A call that is late arrives.
    Late,
    /// A sandbox of a caller ends.
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Creating,
    Idle,
    Running,
}

#[derive(Clone, Debug)]
struct Sandbox {
    id: String,
    node: usize,
    state: State,
    since_ms: i64,
}

/// What a call that arrived will be answered.
#[derive(Debug)]
enum Answer {
    Resolve(CallResult<WarmResolution>),
    Create(CallResult<WarmCreated>),
    List(CallResult<WarmStockList>),
    Kill(CallResult<WarmStockKilled>),
}

#[derive(Debug)]
struct Call {
    request: AdminRequest,
    answer: Option<Answer>,
}

/// How often each thing happened that the runs are for.
#[derive(Clone, Debug, Default)]
struct Seen {
    runs: usize,
    deaths_amid_calls: usize,
    answers_lost: usize,
    landed_late: usize,
    replayed: usize,
    refused_by_quota: usize,
    renewed: usize,
    killed: usize,
    kills_that_came_late: usize,
    nodes_lost: usize,
    returned_with_stock: usize,
    most_calls: usize,
}

struct Cell<'a> {
    start: Start,
    clock: SimClock,
    store: SimStore,
    worker: Option<AdminProcess>,
    starts: u64,
    calls: VecDeque<Call>,
    late: Vec<AdminRequest>,
    sandboxes: Vec<Sandbox>,
    /// What each operation asked for, and the sandbox it made.
    operations: BTreeMap<Uuid, (WarmCreateRequest, String)>,
    up: [bool; NODES],
    is_muted: bool,
    is_cut: bool,
    /// What the lists of this round showed.
    listed: BTreeSet<String>,
    /// Stock went another way since the last list, so what the list says is too much.
    is_disturbed: bool,
    /// Creates whose caller does not know, or never learns, that they made stock.
    unknown: usize,
    /// How many calls of the last round changed something.
    changed: usize,
    seen: &'a mut Seen,
}

fn uuid(n: u128) -> Uuid {
    Uuid::from_bytes((0x0190_0000_0000_7000_8000_0000_0000_0000 + n).to_be_bytes())
}

fn tag(n: usize) -> NodeTag {
    NodeTag::from_value(1 + n as u64).unwrap()
}

fn node(n: usize) -> NodeRecord {
    NodeRecord {
        instance: NodeInstanceKey {
            node_id: format!("node-{n}"),
            instance_uid: uuid(100 + n as u128),
        },
        node_tag: tag(n).to_string(),
        control_address: format!("https://node-{n}.internal:2670"),
        fact_address: Some(format!("https://node-{n}.internal:2671")),
        admitted: true,
        beat_interval_secs: 5,
        ..NodeRecord::default()
    }
}

fn source() -> WarmSource {
    WarmSource::BootStart(BootStart {
        kind: boot_start::Kind::Boot,
        template: format!("{TENANT}/base"),
        vcpus: Some(1),
        mem_mib: Some(512),
        vcpus_resize: None,
        mem_resize: None,
    })
}

impl<'a> Cell<'a> {
    fn new(start: Start, seen: &'a mut Seen) -> Self {
        let clock = SimClock::new();
        let store = SimStore::open(clock.clone(), SimRng::new(1)).unwrap();
        store
            .register_tenant("acme", TenantId::parse(TENANT).unwrap())
            .unwrap();
        for n in 0..NODES {
            store.register_node(&node(n)).unwrap();
        }
        let profile = StoreWarmProfileSet {
            source: source(),
            count: start.count as u32,
            frozen_count: None,
            network: None,
            budget: u64::from(u32::MAX),
        };
        store.put_profile(TENANT, "pool", &profile).unwrap();
        clock.advance_to(UnixMs(clock.now().0 + 10_000_000));
        let mut cell = Cell {
            start,
            clock,
            store,
            worker: None,
            starts: 0,
            calls: VecDeque::new(),
            late: Vec::new(),
            sandboxes: Vec::new(),
            operations: BTreeMap::new(),
            up: [true; NODES],
            is_muted: false,
            is_cut: false,
            listed: BTreeSet::new(),
            is_disturbed: false,
            unknown: 0,
            changed: 0,
            seen,
        };
        for n in 0..start.stock + start.running {
            let state = if n < start.stock {
                State::Idle
            } else {
                State::Running
            };
            let id = cell.sandbox_id(n as u128, n % NODES);
            let since_ms = cell.clock.now_i64() - start.age_secs * 1_000;
            cell.sandboxes.push(Sandbox {
                id,
                node: n % NODES,
                state,
                since_ms,
            });
        }
        cell
    }

    fn sandbox_id(&self, n: u128, node: usize) -> String {
        let tenant = TenantId::parse(TENANT).unwrap();
        SandboxId::from_uuid(tenant, uuid(1_000 + n), tag(node)).to_string()
    }

    fn stock(&self) -> impl Iterator<Item = &Sandbox> {
        let is_stock = |sandbox: &&Sandbox| sandbox.state != State::Running;
        self.sandboxes.iter().filter(is_stock)
    }

    fn is_reached(&self, n: usize) -> bool {
        self.up[n] && !(self.is_cut && n == 0)
    }

    /// The count that the tenant's quota leaves room for.
    fn wanted(&self) -> usize {
        let running = self.sandboxes.len() - self.stock().count();
        let room = self.start.limit.saturating_sub(running);
        self.start.count.min(room)
    }

    /// What node `n` says of itself now.
    fn frame(&self, n: usize) -> StreamFrame {
        let now = self.clock.now_i64();
        let mut holding = WarmHolding {
            tenant_id: TENANT.to_owned(),
            key: KEY.to_owned(),
            ready: 0,
            creating: 0,
            oldest_ready_age_secs: None,
        };
        for sandbox in self.stock().filter(|sandbox| sandbox.node == n) {
            if sandbox.state == State::Creating {
                holding.creating += 1;
                continue;
            }
            holding.ready += 1;
            let age = u64::try_from((now - sandbox.since_ms) / 1_000).unwrap();
            holding.oldest_ready_age_secs = holding.oldest_ready_age_secs.max(Some(age));
        }
        let warm = if holding.ready + holding.creating > 0 {
            vec![holding]
        } else {
            Vec::new()
        };
        StreamFrame {
            at_ms: now,
            roster: Vec::new(),
            warm,
            drain: Drain::Open,
            beat_ms: 5_000,
        }
    }

    fn report(&mut self) {
        let is_muted = std::mem::take(&mut self.is_muted);
        let Some(worker) = &self.worker else { return };
        for n in 0..NODES {
            if self.is_reached(n) && !(is_muted && n == 0) {
                let of = NodeIdentity::of(&node(n));
                worker.facts().deliver(&of, self.frame(n));
            }
        }
    }

    fn worker(&mut self) -> AdminProcess {
        self.starts += 1;
        // The tenure of the worker before runs out first.
        self.clock.advance_to(UnixMs(self.clock.now().0 + 20_000));
        let mut settings = Settings::default();
        // The first round of a holder asks its questions apart; with one profile there is one.
        settings.warm.resolve_spread = Duration::ZERO;
        let parts = AdminParts {
            settings,
            store: self.store.clone(),
            derived: Arc::new(MemoryBackend::new(self.clock.now_i64())),
            clock: self.clock.clone(),
            warm: true,
            quota_log: QuotaLog::default(),
        };
        let epoch = ProcessEpoch::from_uuid(uuid(10_000 + u128::from(self.starts)));
        let worker = AdminProcess::start(0, self.starts, epoch, parts).unwrap();
        let records: Vec<NodeRecord> = (0..NODES).map(node).collect();
        worker.facts().watch(&records);
        worker
    }

    fn begin_round(&mut self) {
        if self.worker.is_none() {
            let worker = self.worker();
            self.worker = Some(worker);
        } else {
            self.clock.advance_to(UnixMs(self.clock.now().0 + 10_000));
        }
        self.listed.clear();
        self.changed = 0;
        self.report();
        let worker = self.worker.as_mut().unwrap();
        for which in [AdminLoop::Tenure, AdminLoop::Warm] {
            assert!(worker.tick(which), "the last round has not ended");
            assert!(worker.run(), "the worker wakes itself without end");
        }
        assert!(worker.tenure().is_some(), "the worker holds no tenure");
        self.collect();
    }

    /// Takes the calls that the worker made.
    fn collect(&mut self) {
        let Some(worker) = &mut self.worker else {
            return;
        };
        assert!(worker.run(), "the worker wakes itself without end");
        let calls = worker.io().take().into_iter().map(|request| Call {
            request,
            answer: None,
        });
        self.calls.extend(calls);
        let most = Settings::default().warm.max_in_flight;
        assert!(self.calls.len() <= most, "{} calls", self.calls.len());
        self.seen.most_calls = self.seen.most_calls.max(self.calls.len());
    }

    /// The call at `at` goes on by one step.
    fn advance(&mut self, at: usize) {
        if self.calls[at].answer.is_none() {
            let mut call = self.calls.remove(at).unwrap();
            call.answer = Some(self.arrive(&call.request, true));
            self.calls.insert(at, call);
            return;
        }
        let call = self.calls.remove(at).unwrap();
        self.answer(call);
        self.collect();
    }

    fn answer(&mut self, call: Call) {
        let filled = match (call.request, call.answer.unwrap()) {
            (AdminRequest::WarmResolve { slot, .. }, Answer::Resolve(answer)) => slot.fill(answer),
            (AdminRequest::WarmCreate { slot, .. }, Answer::Create(answer)) => {
                if let Ok(created) = &answer {
                    self.boots(&created.sandbox_id);
                }
                slot.fill(answer)
            }
            (AdminRequest::WarmList { slot, .. }, Answer::List(answer)) => {
                if let Ok(list) = &answer {
                    let ids = list.sandboxes.iter().map(|stock| stock.sandbox_id.clone());
                    self.listed.extend(ids);
                }
                slot.fill(answer)
            }
            (AdminRequest::WarmKill { slot, .. }, Answer::Kill(answer)) => slot.fill(answer),
            (request, answer) => panic!("{request:?} is not answered by {answer:?}"),
        };
        assert!(filled, "a call is answered once");
    }

    /// The guest of a sandbox is up.
    fn boots(&mut self, id: &str) {
        let now = self.clock.now_i64();
        for sandbox in &mut self.sandboxes {
            if sandbox.id == id && sandbox.state == State::Creating {
                (sandbox.state, sandbox.since_ms) = (State::Idle, now);
            }
        }
    }

    /// The API servers do what `request` asks; `is_heard` says whether its caller still waits.
    fn arrive(&mut self, request: &AdminRequest, is_heard: bool) -> Answer {
        match request {
            AdminRequest::WarmResolve { .. } => Answer::Resolve(Ok(WarmResolution {
                state: WarmResolutionState::Ready,
                key: Some(KEY.to_owned()),
                message: String::new(),
            })),
            AdminRequest::WarmCreate { request, .. } => {
                Answer::Create(self.create(request, is_heard))
            }
            AdminRequest::WarmList { .. } => {
                self.is_disturbed = false;
                Answer::List(Ok(self.list()))
            }
            AdminRequest::WarmKill { request, .. } => {
                self.is_disturbed |= !is_heard;
                Answer::Kill(Ok(self.kill(request)))
            }
            other => panic!("the warm controller does not call {other:?}"),
        }
    }

    fn create(&mut self, request: &WarmCreateRequest, is_heard: bool) -> CallResult<WarmCreated> {
        if let Some((first, sandbox_id)) = self.operations.get(&request.operation_id) {
            assert_eq!(first, request, "one operation, two requests");
            self.seen.replayed += 1;
            return Ok(WarmCreated {
                sandbox_id: sandbox_id.clone(),
            });
        }
        if self.sandboxes.len() >= self.start.limit {
            self.seen.refused_by_quota += 1;
            return Err(CallError::refused(
                "create warm stock",
                429,
                InternalErrorCode::QuotaExceeded,
                "the tenant has all it may have",
            ));
        }
        let on = |n: usize| self.sandboxes.iter().filter(|s| s.node == n).count();
        let up = (0..NODES).filter(|n| self.is_reached(*n));
        let node = up.min_by_key(|n| (on(*n), *n)).unwrap();
        let id = self.sandbox_id(100 + self.operations.len() as u128, node);
        self.sandboxes.push(Sandbox {
            id: id.clone(),
            node,
            // Nobody waits for one that came late, and its guest boots all the same.
            state: if is_heard {
                State::Creating
            } else {
                State::Idle
            },
            since_ms: self.clock.now_i64(),
        });
        self.changed += 1;
        let stock = self.stock().count();
        self.seen.renewed += usize::from(is_heard && stock > self.start.count);
        let made = (request.clone(), id.clone());
        self.operations.insert(request.operation_id, made);
        Ok(WarmCreated { sandbox_id: id })
    }

    fn list(&self) -> WarmStockList {
        let now = self.clock.now_i64();
        let idle = self.stock().filter(|stock| stock.state == State::Idle);
        let sandboxes = idle
            .filter(|stock| self.is_reached(stock.node))
            .map(|stock| WarmStockListed {
                sandbox_id: stock.id.clone(),
                node: format!("node-{}", stock.node),
                ready_age_secs: u64::try_from((now - stock.since_ms) / 1_000).unwrap(),
                held_for_offer: false,
            });
        WarmStockList {
            sandboxes: sandboxes.collect(),
            truncated: false,
        }
    }

    fn kill(&mut self, request: &WarmStockKillRequest) -> WarmStockKilled {
        let results = request.sandbox_ids.iter().map(|id| {
            let at = self.sandboxes.iter().position(|sandbox| sandbox.id == *id);
            let outcome = match at.map(|at| self.sandboxes[at].state) {
                None => WarmStockKillOutcome::NotFound,
                Some(_) if !self.is_reached(self.sandboxes[at.unwrap()].node) => {
                    WarmStockKillOutcome::Busy
                }
                Some(State::Running) => WarmStockKillOutcome::Taken,
                Some(State::Creating) => WarmStockKillOutcome::Busy,
                Some(State::Idle) => {
                    self.sandboxes.remove(at.unwrap());
                    self.seen.killed += 1;
                    self.changed += 1;
                    WarmStockKillOutcome::Killed
                }
            };
            self.seen.kills_that_came_late += usize::from(outcome == WarmStockKillOutcome::Taken);
            WarmStockKillResult {
                sandbox_id: id.clone(),
                outcome,
            }
        });
        let results = results.collect();
        // Stock is never ended to be renewed: its replacement is there first.
        let left = self.stock().count();
        assert!(self.is_disturbed || left >= self.wanted(), "{left} left");
        WarmStockKilled { results }
    }

    fn step(&mut self, step: Step) {
        match step {
            Step::Oldest | Step::Newest if self.calls.is_empty() => {
                if step == Step::Oldest {
                    self.begin_round();
                }
            }
            Step::Oldest => self.advance(0),
            Step::Newest => self.advance(self.calls.len() - 1),
            Step::Take => {
                let is_cut = self.is_cut;
                let idle = self
                    .sandboxes
                    .iter_mut()
                    .filter(|s| s.state == State::Idle && !(is_cut && s.node == 0));
                if let Some(stock) = idle.min_by_key(|stock| stock.since_ms) {
                    stock.state = State::Running;
                }
                self.is_disturbed = true;
            }
            Step::Report => self.report(),
            Step::Mute => self.is_muted = true,
            Step::Lose => {
                self.up[0] = false;
                self.is_disturbed = true;
                self.sandboxes.retain(|sandbox| sandbox.node != 0);
                self.seen.nodes_lost += 1;
                if let Some(worker) = &self.worker {
                    worker.facts().ended(&NodeIdentity::of(&node(0)));
                }
            }
            Step::Cut => {
                self.is_cut = true;
                self.is_disturbed = true;
                // Its stock is made again elsewhere, and is there all the same.
                self.unknown += self.stock().filter(|stock| stock.node == 0).count();
                if let Some(worker) = &self.worker {
                    worker.facts().ended(&NodeIdentity::of(&node(0)));
                }
            }
            Step::Return => {
                let holds = self.stock().any(|stock| stock.node == 0);
                self.seen.returned_with_stock += usize::from(self.is_cut && holds);
                self.is_cut = false;
            }
            Step::Die => {
                let Some(mut worker) = self.worker.take() else {
                    return;
                };
                self.seen.deaths_amid_calls += usize::from(!self.calls.is_empty());
                worker.crash();
                for call in std::mem::take(&mut self.calls) {
                    match call.answer {
                        None => self.late.push(call.request),
                        Some(answer) => self.unheard(&answer),
                    }
                }
            }
            Step::DropAnswer => {
                let Some(at) = self.calls.iter().position(|call| call.answer.is_some()) else {
                    return;
                };
                let call = self.calls.remove(at).unwrap();
                self.seen.answers_lost += 1;
                self.unheard(call.answer.as_ref().unwrap());
                self.give_up(call.request);
            }
            Step::Delay => {
                let Some(at) = self.calls.iter().position(|call| call.answer.is_none()) else {
                    return;
                };
                let call = self.calls.remove(at).unwrap();
                if let AdminRequest::WarmCreate { request, .. } = &call.request {
                    let request = request.clone();
                    let slot = agentrun_cp_sim::exec::Slot::new();
                    self.late.push(AdminRequest::WarmCreate { request, slot });
                }
                self.give_up(call.request);
            }
            Step::Late => {
                if self.late.is_empty() {
                    return;
                }
                let request = self.late.remove(0);
                let before = self.sandboxes.len();
                self.arrive(&request, false);
                if self.sandboxes.len() > before {
                    self.seen.landed_late += 1;
                    self.unknown += 1;
                }
            }
            Step::End => {
                let running = |sandbox: &Sandbox| sandbox.state == State::Running;
                if let Some(at) = self.sandboxes.iter().position(running) {
                    self.sandboxes.remove(at);
                }
            }
        }
        self.check();
    }

    /// Nobody hears `answer`: the stock that it names boots all the same.
    fn unheard(&mut self, answer: &Answer) {
        if let Answer::Create(Ok(created)) = answer {
            let id = created.sandbox_id.clone();
            self.boots(&id);
            self.unknown += 1;
        }
    }

    /// The caller of `request` hears nothing in its time.
    fn give_up(&mut self, request: AdminRequest) {
        let silent = || CallError::transport("a warm call", "no answer in time");
        match request {
            AdminRequest::WarmResolve { slot, .. } => slot.fill(Err(silent())),
            AdminRequest::WarmCreate { slot, .. } => slot.fill(Err(silent())),
            AdminRequest::WarmList { slot, .. } => slot.fill(Err(silent())),
            AdminRequest::WarmKill { slot, .. } => slot.fill(Err(silent())),
            other => panic!("the warm controller does not call {other:?}"),
        };
        self.collect();
    }

    fn check(&self) {
        // One is renewed at a time.
        let renewal = usize::from(self.start.age_secs > 0);
        let most = self.start.count + renewal + self.unknown;
        let stock = self.stock().count();
        assert!(stock <= most, "{stock} of at most {most}");
        for call in &self.calls {
            if let AdminRequest::WarmKill { request, .. } = &call.request {
                let is_listed = |id: &String| self.listed.contains(id);
                assert!(request.sandbox_ids.iter().all(is_listed), "{request:?}");
            }
        }
    }

    /// Lets the cell come to rest, and checks that it does so at the profile's count.
    fn rest(&mut self) {
        self.is_muted = false;
        let mut quiet = 0;
        for round in 0..LATE_ROUND + ROUNDS_TO_REST {
            // What is late still comes once the controller has acted again.
            while round == LATE_ROUND && !self.late.is_empty() {
                self.step(Step::Late);
            }
            if round == LATE_ROUND {
                self.step(Step::Return);
            }
            while !self.calls.is_empty() {
                self.advance(0);
                self.check();
            }
            quiet = if self.changed == 0 { quiet + 1 } else { 0 };
            self.begin_round();
        }
        while !self.calls.is_empty() {
            self.advance(0);
        }
        assert!(quiet >= 3, "the cell does not come to rest");
        let idle = self.stock().filter(|stock| stock.state == State::Idle);
        assert_eq!(idle.count(), self.wanted(), "{:?}", self.sandboxes);
        assert_eq!(self.stock().count(), self.wanted());
        let oldest = self.stock().map(|stock| stock.since_ms).min();
        let max_age = Settings::default().warm.max_idle_age.as_millis() as i64;
        let age = oldest.map_or(0, |since| self.clock.now_i64() - since);
        assert!(age < max_age, "stock of {age} ms is never renewed");
    }
}

/// Runs `start` through every merge of the actors' steps, of which there are `orders`: another
/// count is another walk than the one that is meant.
fn walk(start: Start, actors: &[(Step, usize)], orders: usize, seen: &mut Seen) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap();
    let _guard = runtime.enter();
    let lengths: Vec<usize> = actors.iter().map(|(_, steps)| *steps).collect();
    let runs = every_order(&lengths, 6_000, |order| {
        let steps: Vec<Step> = order.iter().map(|actor| actors[*actor].0).collect();
        let run = std::panic::AssertUnwindSafe(|| {
            let mut cell = Cell::new(start, seen);
            for step in &steps {
                cell.step(*step);
            }
            cell.rest();
        });
        if let Err(why) = std::panic::catch_unwind(run) {
            eprintln!("{start:?} breaks in this order: {steps:?}");
            std::panic::resume_unwind(why);
        }
    });
    let runs = runs.expect("the walk is small enough to be whole");
    assert_eq!(runs, orders, "{start:?}");
    seen.runs += runs;
}

#[test]
fn stock_that_is_taken_during_a_round_is_made_again_once() {
    let mut seen = Seen::default();
    let actors = [(Step::Oldest, 7), (Step::Report, 2), (Step::Take, 2)];
    walk(Start::new(2, 2), &actors, 1_980, &mut seen);
    let actors = [(Step::Oldest, 6), (Step::Newest, 3), (Step::Take, 1)];
    walk(Start::new(3, 0), &actors, 840, &mut seen);
    // More creates are due than calls may run at once.
    let actors = [(Step::Oldest, 12), (Step::Newest, 2)];
    walk(Start::new(12, 0), &actors, 91, &mut seen);
    eprintln!("{seen:?}");
    assert_eq!(seen.most_calls, Settings::default().warm.max_in_flight);
}

#[test]
fn a_worker_that_dies_amid_a_round_leaves_its_calls_to_the_next() {
    let mut seen = Seen::default();
    let actors = [
        (Step::Oldest, 7),
        (Step::Take, 1),
        (Step::Die, 1),
        (Step::Late, 1),
    ];
    walk(Start::new(2, 1), &actors, 720, &mut seen);
    eprintln!("{seen:?}");
    assert!(seen.deaths_amid_calls > 0, "{seen:?}");
    assert!(seen.landed_late > 0, "{seen:?}");
    assert!(seen.killed > 0, "what came late is one too many: {seen:?}");
}

#[test]
fn a_lost_node_s_stock_is_made_elsewhere() {
    let mut seen = Seen::default();
    let actors = [
        (Step::Oldest, 8),
        (Step::Take, 1),
        (Step::Lose, 1),
        (Step::Mute, 1),
    ];
    walk(Start::new(2, 2), &actors, 990, &mut seen);
    eprintln!("{seen:?}");
    assert!(seen.nodes_lost > 0, "{seen:?}");
}

#[test]
fn a_node_that_returns_with_its_stock_leaves_the_count() {
    let mut seen = Seen::default();
    let actors = [
        (Step::Oldest, 7),
        (Step::Cut, 1),
        (Step::Return, 1),
        (Step::Take, 1),
    ];
    walk(Start::new(2, 2), &actors, 720, &mut seen);
    eprintln!("{seen:?}");
    assert!(seen.returned_with_stock > 0 && seen.killed > 0, "{seen:?}");
}

#[test]
fn a_tenant_at_its_quota_gets_its_stock_when_it_has_room() {
    let mut seen = Seen::default();
    let start = Start {
        running: 2,
        limit: 3,
        ..Start::new(2, 0)
    };
    let actors = [(Step::Oldest, 9), (Step::Report, 1), (Step::End, 2)];
    walk(start, &actors, 660, &mut seen);
    eprintln!("{seen:?}");
    assert!(seen.refused_by_quota > 0, "{seen:?}");
}

#[test]
fn old_stock_is_renewed_and_never_missed() {
    let mut seen = Seen::default();
    let start = Start {
        age_secs: 3_700,
        ..Start::new(2, 2)
    };
    let actors = [(Step::Oldest, 9), (Step::Take, 1), (Step::Mute, 1)];
    walk(start, &actors, 110, &mut seen);
    let actors = [(Step::Oldest, 9), (Step::Report, 1), (Step::Take, 1)];
    walk(start, &actors, 110, &mut seen);
    eprintln!("{seen:?}");
    assert!(seen.renewed > 0 && seen.killed > 0, "{seen:?}");
    assert!(seen.kills_that_came_late > 0, "{seen:?}");
}

#[test]
fn a_create_whose_answer_is_lost_makes_one_sandbox() {
    let mut seen = Seen::default();
    let actors = [
        (Step::Oldest, 7),
        (Step::DropAnswer, 1),
        (Step::Delay, 1),
        (Step::Late, 1),
    ];
    walk(Start::new(2, 0), &actors, 720, &mut seen);
    eprintln!("{seen:?}");
    assert!(seen.answers_lost > 0, "{seen:?}");
    assert!(seen.replayed > 0, "{seen:?}");
    assert!(seen.landed_late > 0, "{seen:?}");
}
