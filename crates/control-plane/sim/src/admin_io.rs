//! What the admin workers of a run do between their polls: their loops' ticks, the calls they
//! made (probes on held streams, template pushes, the warm controller's routes) carried with
//! their delays and answered, and each node's fact stream feeding their views.

use agentrun_cp_admin::CallError;
use agentrun_cp_admin::facts::{
    Dialled, Drain, NodeIdentity, Probe, RosterSandbox, RosterState, WarmHolding,
};
use agentrun_identity::{InstanceId, NodeId, OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models::{
    InternalErrorCode, NodeContactQuery, NodeHeard, NodesHeard, TemplateTargetAck, WarmResolution,
    WarmResolutionState, WarmStockKillOutcome, WarmStockKillResult, WarmStockKilled, WarmStockList,
    WarmStockListed,
};
use agentrun_scheduling::{NodeKey, WarmKeyText};

use crate::admin::{AdminLoop, AdminRequest, StreamFrame};
use crate::event::{AdminAnswer, Event};
use crate::node::{Life, SandboxState, WarmKill};
use crate::sim::{Simulation, Stream, millis};

impl Simulation {
    /// Polls every admin worker's woken tasks and takes the calls they made.
    pub(crate) fn pump_admins(&mut self) {
        for a in 0..self.admins.len() {
            if !self.admins[a].up {
                continue;
            }
            let held = {
                let _guard = self.runtime.enter();
                self.admins[a].run()
            };
            if !held {
                self.violate(
                    crate::invariants::ViolationKind::Engine,
                    format!("admin worker {a} woke itself past its poll budget"),
                );
            }
            let requests = self.admins[a].io().take();
            let generation = self.admins[a].generation;
            for request in requests {
                self.admin_request(a, generation, request);
            }
        }
    }

    pub(crate) fn admin_tick(&mut self, a: usize, generation: u64, which: AdminLoop) {
        if !self.admins[a].up || self.admins[a].generation != generation {
            return;
        }
        let period = millis(which.period(self.admins[a].settings()));
        let now = self.clock.now();
        self.q.at(
            now.plus(period.max(1)),
            Event::AdminTick {
                admin: a,
                generation,
                which,
            },
        );
        if self.admins[a].tick(which) {
            self.stats.admin_rounds += 1;
        }
    }

    fn answer_admin(&mut self, a: usize, generation: u64, delay: u64, answer: AdminAnswer) {
        let now = self.clock.now();
        self.q.at(
            now.plus(delay),
            Event::AdminAnswer {
                admin: a,
                generation,
                answer: Box::new(answer),
            },
        );
    }

    fn admin_request(&mut self, a: usize, generation: u64, request: AdminRequest) {
        let rtt = 2 * self.latency();
        let call_timeout = millis(self.admins[a].settings().call_timeout);
        let start_timeout = millis(self.admins[a].settings().start_timeout);
        let now = self.clock.now();
        match request {
            AdminRequest::Probe {
                node,
                timeout,
                slot,
            } => {
                self.stats.probes += 1;
                let reachable = self.node_of_id(&node.node_id).is_some_and(|n| {
                    self.nodes[n].reachable()
                        && self.nodes[n].incarnation.uuid() == node.instance_uid
                });
                let (delay, probe) = if reachable && !self.admin_deaf(a) {
                    let at = i64::try_from(now.plus(rtt).0).unwrap_or(i64::MAX);
                    (rtt, Probe::Answered { at_ms: at })
                } else {
                    self.stats.probes_unanswered += 1;
                    (millis(timeout), Probe::Unreachable)
                };
                self.answer_admin(a, generation, delay, AdminAnswer::Probe(slot, probe));
            }
            AdminRequest::Dial { node, within, slot } => {
                self.stats.probes += 1;
                // Whatever runs at the address answers, this incarnation or the next.
                let is_there =
                    (self.node_of_id(&node.node_id)).is_some_and(|n| self.nodes[n].reachable());
                let (delay, dialled) = if is_there && !self.admin_deaf(a) {
                    (rtt, Dialled::Answered)
                } else {
                    self.stats.probes_unanswered += 1;
                    (millis(within), Dialled::Silent)
                };
                self.answer_admin(a, generation, delay, AdminAnswer::Dial(slot, dialled));
            }
            AdminRequest::Heard {
                query,
                within,
                slot,
            } => {
                let answers = self.nodes_heard(&query);
                let delay = if answers.iter().all(Result::is_ok) {
                    rtt
                } else {
                    millis(within)
                };
                self.answer_admin(a, generation, delay, AdminAnswer::Heard(slot, answers));
            }
            AdminRequest::PushTargets { node, push, slot } => {
                let reachable = self.node_of_id(&node.node_id).is_some_and(|n| {
                    self.nodes[n].reachable()
                        && self.nodes[n].incarnation.uuid() == node.instance_uid
                });
                let (delay, answer) = if reachable {
                    (
                        rtt,
                        Ok(TemplateTargetAck {
                            accepted_fence: push.fence,
                            accepted_revision: push.revision,
                            refused: Vec::new(),
                        }),
                    )
                } else {
                    (
                        call_timeout,
                        Err(CallError::transport("push template targets", "no answer")),
                    )
                };
                self.answer_admin(a, generation, delay, AdminAnswer::Push(slot, answer));
            }
            AdminRequest::CancelCreate { slot, .. } => {
                slot.fill(Err(CallError::refused(
                    "cancel a create",
                    404,
                    InternalErrorCode::NotFound,
                    "the simulated node holds no fork child",
                )));
            }
            AdminRequest::WarmResolve { request, slot } => {
                let key = self
                    .tenants
                    .iter()
                    .find(|t| {
                        t.id.as_str() == request.tenant_id
                            && t.warm_source.as_ref() == Some(&request.source)
                    })
                    .and_then(|t| t.warm_key.clone());
                let is_refused = (self.q.rng()).chance(self.config.faults.source_refused_ppm);
                let answer = match key {
                    Some(_) if is_refused => WarmResolution {
                        state: WarmResolutionState::SnapshotNotReady,
                        key: None,
                        message: "the template is not ready".to_owned(),
                    },
                    Some(key) => WarmResolution {
                        state: WarmResolutionState::Ready,
                        key: Some(key.as_str().to_owned()),
                        message: String::new(),
                    },
                    None => WarmResolution {
                        state: WarmResolutionState::TemplateUnavailable,
                        key: None,
                        message: "no such source".to_owned(),
                    },
                };
                self.answer_admin(a, generation, rtt, AdminAnswer::Resolve(slot, Ok(answer)));
            }
            AdminRequest::WarmList { request, slot } => {
                let answer = self.warm_list(&request.tenant_id, &request.key);
                self.answer_admin(a, generation, rtt, AdminAnswer::List(slot, answer));
            }
            AdminRequest::WarmKill { request, slot } => {
                let answer = self.warm_kill(&request.tenant_id, &request.sandbox_ids);
                self.answer_admin(a, generation, rtt, AdminAnswer::Kill(slot, answer));
            }
            AdminRequest::WarmCreate { request, slot } => {
                let tenant = TenantId::parse(&request.tenant_id).ok();
                let key = WarmKeyText::parse(&request.key).ok();
                let operation =
                    OperationId::from_uuid(Uuid::from_bytes(*request.operation_id.as_bytes()));
                match (tenant, key) {
                    (Some(tenant), Some(key)) => {
                        // The worker's call runs out at its start timeout, whatever the API
                        // server is still doing: the create is then in doubt.
                        self.answer_admin(
                            a,
                            generation,
                            start_timeout,
                            AdminAnswer::Created(
                                slot.clone(),
                                Err(CallError::transport(
                                    "create warm stock",
                                    "no answer within the start timeout",
                                )),
                            ),
                        );
                        let delay = self.latency();
                        self.q.at(
                            now.plus(delay),
                            Event::WarmCreate {
                                tenant,
                                key,
                                operation,
                                slot,
                                admin: (a, generation),
                            },
                        );
                    }
                    _ => {
                        slot.fill(Err(CallError::refused(
                            "create warm stock",
                            400,
                            InternalErrorCode::InvalidRequest,
                            "the tenant or key does not parse",
                        )));
                    }
                }
            }
        }
    }

    pub(crate) fn admin_answer(&mut self, a: usize, generation: u64, answer: AdminAnswer) {
        if !self.admins[a].up || self.admins[a].generation != generation {
            return;
        }
        match answer {
            AdminAnswer::Probe(slot, probe) => {
                slot.fill(probe);
            }
            AdminAnswer::Dial(slot, dialled) => {
                slot.fill(dialled);
            }
            AdminAnswer::Heard(slot, answers) => {
                slot.fill(answers);
            }
            AdminAnswer::Push(slot, answer) => {
                slot.fill(answer);
            }
            AdminAnswer::Resolve(slot, answer) => {
                slot.fill(answer);
            }
            AdminAnswer::List(slot, answer) => {
                slot.fill(answer);
            }
            AdminAnswer::Kill(slot, answer) => {
                slot.fill(answer);
            }
            AdminAnswer::Created(slot, answer) => {
                slot.fill(answer);
            }
        }
    }

    /// How long ago each API server heard the nodes of `query`; one that is down says nothing.
    fn nodes_heard(
        &self,
        query: &NodeContactQuery,
    ) -> Vec<agentrun_cp_admin::CallResult<NodesHeard>> {
        let now = self.clock.now();
        let answer = |replica: &crate::replica::Replica| {
            if !replica.up {
                return Err(CallError::transport("ask who heard a node", "no answer"));
            }
            let nodes = query.instances.iter().map(|instance| {
                let node = NodeId::parse(&instance.node_id).ok();
                let heard = node.and_then(|node| {
                    let incarnation = InstanceId::from_uuid(instance.instance_uid);
                    (replica.view()).last_heard(&NodeKey::new(node, incarnation))
                });
                NodeHeard {
                    instance: instance.clone(),
                    silent_ms: heard.map(|heard| now.since(heard.at)),
                }
            });
            Ok(NodesHeard {
                nodes: nodes.collect(),
            })
        };
        self.replicas.iter().map(answer).collect()
    }

    /// The idle stock of `(tenant, key)` on the nodes an API server reaches.
    fn warm_list(
        &mut self,
        tenant: &str,
        key: &str,
    ) -> agentrun_cp_admin::CallResult<WarmStockList> {
        let Ok(tenant) = TenantId::parse(tenant) else {
            return Err(CallError::refused(
                "list warm stock",
                400,
                InternalErrorCode::InvalidRequest,
                "the tenant does not parse",
            ));
        };
        let now = self.clock.now();
        let mut sandboxes = Vec::new();
        for node in self.nodes.iter().filter(|n| n.reachable()) {
            for (id, age) in node.idle_stock(tenant, key, now) {
                sandboxes.push(WarmStockListed {
                    sandbox_id: id.to_string(),
                    node: node.node_id.to_string(),
                    ready_age_secs: age,
                    held_for_offer: false,
                });
            }
        }
        let open = |stock: &&WarmStockListed| {
            let node = self.nodes.iter().find(|n| n.node_id.as_str() == stock.node);
            node.is_some_and(|node| !node.draining())
        };
        let held = u64::try_from(sandboxes.iter().filter(open).count()).unwrap_or(u64::MAX);
        self.warm_listed(tenant, key, held);
        Ok(WarmStockList {
            sandboxes,
            truncated: false,
        })
    }

    /// Kills named idle stock, each only while it is still unclaimed idle stock.
    fn warm_kill(
        &mut self,
        tenant: &str,
        ids: &[String],
    ) -> agentrun_cp_admin::CallResult<WarmStockKilled> {
        let Ok(tenant) = TenantId::parse(tenant) else {
            return Err(CallError::refused(
                "kill warm stock",
                400,
                InternalErrorCode::InvalidRequest,
                "the tenant does not parse",
            ));
        };
        let now = self.clock.now();
        let mut results = Vec::with_capacity(ids.len());
        for id in ids {
            let parsed = SandboxId::parse(id).ok();
            let node = parsed.and_then(|s| self.node_of_tag(s.tag()));
            let outcome = match (parsed, node) {
                (Some(sandbox), Some(n)) if self.nodes[n].reachable() => {
                    let of = self.nodes[n].warm_key_of(&sandbox).filter(|_| {
                        // What drains serves nobody, so it may go below the count.
                        !self.nodes[n].draining()
                    });
                    let before = self.nodes[n].capacity_revision();
                    let (kill, outs) = self.nodes[n].kill_idle(tenant, &sandbox, now);
                    self.node_outs(n, outs);
                    if self.nodes[n].capacity_revision() != before {
                        self.report_soon(n);
                    }
                    match kill {
                        WarmKill::Killed => {
                            self.stats.stock_killed += 1;
                            if let Some(key) = of {
                                self.warm_ended(tenant, &key);
                            }
                            WarmStockKillOutcome::Killed
                        }
                        WarmKill::Taken => WarmStockKillOutcome::Taken,
                        WarmKill::HeldForOffer => WarmStockKillOutcome::HeldForOffer,
                        WarmKill::NotFound => WarmStockKillOutcome::NotFound,
                    }
                }
                (Some(_), Some(_)) => WarmStockKillOutcome::Unavailable,
                _ => WarmStockKillOutcome::NotFound,
            };
            results.push(WarmStockKillResult {
                sandbox_id: id.clone(),
                outcome,
            });
        }
        Ok(WarmStockKilled { results })
    }

    /// The frame node `n` sends each admin worker's stream now.
    fn stream_frame(&self, n: usize) -> StreamFrame {
        let node = &self.nodes[n];
        let now = self.clock.now();
        let mut roster = Vec::new();
        let mut warm: std::collections::BTreeMap<(TenantId, String), WarmHolding> =
            std::collections::BTreeMap::new();
        for s in node.sandboxes() {
            roster.push(RosterSandbox {
                sandbox_id: s.id.to_string(),
                tenant_id: s.tenant.to_string(),
                tenancy: 0,
                execution: None,
                state: match s.state {
                    SandboxState::Creating => RosterState::Creating,
                    SandboxState::Running => RosterState::Running,
                    SandboxState::Idle => RosterState::Warm,
                },
                expires_at_ms: s
                    .expires_at
                    .map(|at| i64::try_from(at.0).unwrap_or(i64::MAX)),
                own_tag: true,
            });
            if let Some(key) = &s.warm_key
                && s.state != SandboxState::Running
            {
                let holding = warm
                    .entry((s.tenant, key.as_str().to_owned()))
                    .or_insert_with(|| WarmHolding {
                        tenant_id: s.tenant.to_string(),
                        key: key.as_str().to_owned(),
                        ready: 0,
                        creating: 0,
                        oldest_ready_age_secs: None,
                    });
                match s.state {
                    SandboxState::Idle => {
                        holding.ready += 1;
                        let age = s.ready_at.map_or(0, |at| now.since(at) / 1_000);
                        holding.oldest_ready_age_secs =
                            Some(holding.oldest_ready_age_secs.map_or(age, |o| o.max(age)));
                    }
                    SandboxState::Creating => holding.creating += 1,
                    SandboxState::Running => {}
                }
            }
        }
        StreamFrame {
            at_ms: self.clock.now_i64(),
            roster,
            warm: warm.into_values().collect(),
            drain: if node.draining() {
                Drain::Draining
            } else {
                Drain::Open
            },
            beat_ms: i64::try_from(node.spec.beat_secs * 1_000).unwrap_or(i64::MAX),
        }
    }

    /// Node `n` sends a frame on every admin worker's stream that watches it.
    pub(crate) fn admin_frames(&mut self, n: usize) {
        if self.nodes[n].life != Life::Up {
            return;
        }
        let identity = NodeIdentity {
            node_id: self.nodes[n].node_id.to_string(),
            instance_uid: self.nodes[n].incarnation.uuid(),
        };
        let incarnation = self.nodes[n].incarnation;
        let watching: Vec<(usize, u64)> = self
            .admins
            .iter()
            .filter(|a| a.up && !self.admin_deaf(a.index))
            .filter(|a| a.facts().watched().contains(&identity))
            .map(|a| (a.index, a.generation))
            .collect();
        if watching.is_empty() {
            return;
        }
        let frame = self.stream_frame(n);
        for (a, generation) in watching {
            let at = self.stream_at(Stream::ToAdmin { node: n, admin: a });
            self.q.at(
                at,
                Event::AdminFrame {
                    admin: a,
                    generation,
                    node: n,
                    incarnation,
                    frame: Box::new(frame.clone()),
                },
            );
        }
    }

    pub(crate) fn admin_frame(
        &mut self,
        a: usize,
        generation: u64,
        n: usize,
        incarnation: agentrun_identity::InstanceId,
        mut frame: StreamFrame,
    ) {
        if !self.admins[a].up || self.admins[a].generation != generation {
            return;
        }
        frame.at_ms = self.clock.now_i64();
        let identity = NodeIdentity {
            node_id: self.nodes[n].node_id.to_string(),
            instance_uid: incarnation.uuid(),
        };
        self.admins[a].facts().deliver(&identity, frame);
    }
}
