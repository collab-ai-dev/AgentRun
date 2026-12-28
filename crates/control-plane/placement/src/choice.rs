//! The choice of one dispatch: which nodes a granted create goes to, and how.
//!
//! An [`Order`] is complete: the create, its grant, the node list of its round and the pressure
//! of its shape. The choice reads it beside the in-flight account and the fault board, changes
//! only those two, and waits for nothing. The worker runs it in the dispatch's own task, so a
//! round costs the same whatever a choice costs; a driver with one thread runs it at the round's
//! own instant.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agentrun_identity::{
    ContentDigest, OperationId, SandboxId, SchedulerInstanceId, Uuid, WaitTicketId,
};
use agentrun_placement_wire::convert;
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{
    AdmissionGeneration, AdmissionGrant, AttemptSummary, Candidate, Gate, Mechanism,
    MechanismInput, NodeKey, PlacementSettings, Pressure, Selection, Selector, Standing, UnixMs,
    Unplaced, WaitTicket, WaitTicketParts, mechanism, reach,
};
use snafu::ResultExt;

use crate::board::{FaultBoard, Trial};
use crate::claims::InFlightClaims;
use crate::create::Create;
use crate::engine::{DispatchResult, Effect, Reason, Unsent};
use crate::error::{Result, SchedulingSnafu, WireSnafu};
use crate::metrics::{PLACEMENT_METRICS, Requeue};
use crate::redeem::Redeem;
use crate::sample::{Lookup, Probe, assess_node, sample};
use crate::takes::TakeBoard;
use crate::view::NodeList;

/// One grant on its way out: everything its choice reads that the round knew.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    /// The dispatch the answers belong to.
    pub(crate) dispatch: u64,
    pub(crate) grant: AdmissionGrant,
    pub(crate) create: Arc<Create>,
    /// The nodes the operation tried.
    pub(crate) tried: BTreeSet<NodeKey>,
    /// The nodes that had no place for its ticket, and until when each takes none.
    pub(crate) busy: BTreeMap<NodeKey, UnixMs>,
    /// What its attempts showed so far.
    pub(crate) summary: AttemptSummary,
    pub(crate) nodes: NodeList,
    /// The pressure of its shape in its round.
    pub(crate) pressure: Pressure,
    /// Nothing says that room for its shape is scarce.
    pub(crate) calm: bool,
    pub(crate) settings: PlacementSettings,
    pub(crate) scheduler: SchedulerInstanceId,
}

/// What was chosen.
#[derive(Debug)]
pub struct Choice {
    /// What the engine is told, before anything leaves.
    pub told: DispatchResult,
    /// What is sent then; none where nothing is.
    pub then: Option<Effect>,
}

/// A node picked for a dispatch, and its trial where it is tripped.
type Picked = (NodeKey, Option<Trial>);

impl Order {
    /// The operation.
    pub fn operation(&self) -> OperationId {
        self.grant.operation()
    }

    /// Chooses at `now`. A direct create claims its room before anyone else can choose.
    pub fn choose(
        self,
        board: &FaultBoard,
        claims: &InFlightClaims,
        takes: &TakeBoard,
        now: UnixMs,
    ) -> Choice {
        let taken = self.create.stock_key().map(|key| takes.taken(key));
        let probe = Probe {
            demand: self.create.demand(self.grant.domain()),
            tried: &self.tried,
            carried: self.create.carried(),
            look: self.grant.generation().get(),
            taken: taken.as_ref(),
        };
        let lookup = Lookup {
            board,
            claims,
            settings: &self.settings,
            now,
        };
        let (vcpus, memory_mib) = (self.create.vcpus(), self.create.memory_mib());
        let reach = reach(self.pressure, vcpus, memory_mib, &self.settings);
        let sample = sample(&self.nodes, &probe, &lookup, reach, self.summary);
        let (mut immediate, feasible) = match sample.selection {
            Selection::Candidates {
                immediate,
                feasible,
            } => (immediate, feasible),
            Selection::Unsupported => return self.nothing(Unsent::Fail(Reason::Unsupported)),
            Selection::Requeue => return self.nothing(Unsent::Requeue(Requeue::NoRoom)),
            Selection::AwaitingTrial => return self.nothing(Unsent::Requeue(Requeue::Trial)),
            // This grant sent nothing, whatever an earlier attempt left.
            Selection::Unplaced(why) => {
                return self.nothing(Unsent::Fail(Reason::Unplaced(why)));
            }
        };
        // Builds of stock rank the cell beside each other and choose one at a time: each reads the
        // picks before it at the few nodes it kept, and its own is made before the next one reads.
        let picks = self.create.stock_key().map(|_| claims.picks());
        if picks.is_some() {
            immediate = self.ranked_again(&immediate, &probe, &lookup);
        }
        let input = MechanismInput {
            pressure: self.pressure,
            immediate: immediate.len(),
            vcpus,
            memory_mib,
            stock_build: picks.is_some(),
            calm: self.calm,
        };
        let sent = match mechanism(&input, &self.settings) {
            Mechanism::Declined => return self.nothing(Unsent::Declined),
            Mechanism::AwaitCapacity => return self.nothing(Unsent::Requeue(Requeue::NoRoom)),
            Mechanism::Tickets { fanout, room_first } => {
                let order = ticket_order(&feasible, &immediate, room_first);
                self.wait_at(order, fanout as usize, board, now)
            }
            Mechanism::Direct => {
                let picks = pick(immediate.iter(), 1, board, now);
                if let Some(node) = picks.first() {
                    self.direct(node, picks, claims, now)
                } else if input.stock_build {
                    return self.nothing(Unsent::Declined);
                } else if self.settings.offers_enabled {
                    self.wait_at(feasible.iter(), 1, board, now)
                } else {
                    return self.nothing(Unsent::Requeue(Requeue::Trial));
                }
            }
        };
        sent.unwrap_or_else(|error| {
            // It ends this create and no other of the round.
            PLACEMENT_METRICS.dispatch_errors_total.inc();
            tracing::warn!(operation = %self.operation(), ?error, "a create could not be dispatched");
            self.nothing(Unsent::Fail(Reason::Unplaced(Unplaced::Internal)))
        })
    }

    /// Those of `kept` that still have room now, ranked by what their nodes are now.
    fn ranked_again(
        &self,
        kept: &[Candidate],
        probe: &Probe<'_>,
        lookup: &Lookup<'_>,
    ) -> Vec<Candidate> {
        let mut selector = Selector::new();
        for node in kept.iter().filter_map(|kept| self.nodes.get(kept.node())) {
            let assessment = assess_node(node, probe, lookup);
            selector.offer(&probe.demand.operation, &node.key, assessment);
        }
        match selector.finish(self.summary) {
            Selection::Candidates { immediate, .. } => immediate,
            _ => Vec::new(),
        }
    }

    fn nothing(&self, why: Unsent) -> Choice {
        Choice {
            told: DispatchResult::Unsent {
                operation: self.operation(),
                dispatch: self.dispatch,
                why,
                trials: Vec::new(),
            },
            then: None,
        }
    }

    fn direct(
        &self,
        node: NodeKey,
        picks: Picks<'_>,
        claims: &InFlightClaims,
        now: UnixMs,
    ) -> Result<Choice> {
        let (operation, dispatch) = (self.operation(), self.dispatch);
        let constraints = convert::wire_constraints(&self.create.constraints).context(WireSnafu)?;
        let request = wire::TryCreateRequest {
            version: None,
            operation_id: operation.to_string(),
            node_id: node.node_id.to_string(),
            instance_uid: node.incarnation.to_string(),
            generation: self.grant.generation().get(),
            not_after_unix_ms: self.grant.not_after().0,
            domain_id: self.grant.domain().to_string(),
            resource_request: Some(agentrun_fact_wire::convert::wire_resource_vector(
                &self.create.request,
            )),
            workload: self.create.workload.clone(),
            meanings: self
                .create
                .meanings
                .iter()
                .map(convert::wire_meaning)
                .collect(),
            constraints: Some(constraints),
            scheduler_instance_id: self.scheduler.to_string(),
            budget_ms: self.grant.budget_ms(now),
        };
        let sandbox = self.sandbox_at(&node);
        // The last step: whatever fails before it leaves no claim behind.
        claims.claim(
            &node,
            operation,
            Arc::new(self.create.request.clone()),
            self.create.stock_key().cloned(),
            now,
        );
        claims.takes_mounts(&node, operation, &self.create.constraints.mounts, 1);
        Ok(Choice {
            told: DispatchResult::Sending {
                operation,
                dispatch,
                node: node.clone(),
                sandbox,
                trial: picks.into_trials().pop(),
            },
            then: Some(Effect::TryCreate {
                operation,
                dispatch,
                node,
                request: Box::new(request),
            }),
        })
    }

    /// The sandbox an attempt at `node` names, from the tag of the node's inventory.
    fn sandbox_at(&self, node: &NodeKey) -> Option<SandboxId> {
        Some(SandboxId::create_attempt(
            self.create.tenant,
            self.operation(),
            node.incarnation,
            self.nodes.get(node)?.tag,
        ))
    }

    /// Tickets at the first `most` of `candidates` that have a place for one: a node that had none
    /// is left alone for as long as it asked, so the create comes to the nodes behind it.
    fn wait_at<'a>(
        &self,
        candidates: impl Iterator<Item = &'a Candidate>,
        most: usize,
        board: &FaultBoard,
        now: UnixMs,
    ) -> Result<Choice> {
        let has_none = |node| self.busy.get(node).is_some_and(|until| now < *until);
        let mut passed = false;
        let places = candidates.filter(|candidate| {
            let none = has_none(candidate.node());
            passed |= none;
            !none
        });
        let picks = pick(places, most, board, now);
        if picks.first().is_none() && passed {
            return Ok(self.nothing(Unsent::Requeue(Requeue::Refused)));
        }
        self.tickets(picks, now)
    }

    fn tickets(&self, picks: Picks<'_>, now: UnixMs) -> Result<Choice> {
        if picks.first().is_none() {
            return Ok(self.nothing(Unsent::Requeue(Requeue::Trial)));
        }
        // Everything that can fail is built before anything is told: a create that cannot be
        // sent holds no trial and no place among its shape's waits.
        let (tickets, redeem) = self.ticket_parts(&picks.picked, now)?;
        let (operation, dispatch) = (self.operation(), self.dispatch);
        let trials = picks.into_trials();
        Ok(Choice {
            told: DispatchResult::Waiting {
                operation,
                dispatch,
                trials: trials.clone(),
            },
            then: Some(Effect::Tickets {
                operation,
                dispatch,
                tickets,
                trials,
                redeem: Arc::new(redeem),
                reprobe_ms: self.settings.ticket_reprobe_ms,
            }),
        })
    }

    fn ticket_parts(&self, picked: &[Picked], now: UnixMs) -> Result<(Vec<WaitTicket>, Redeem)> {
        let (operation, create, grant) = (self.operation(), &self.create, &self.grant);
        let tickets = picked
            .iter()
            .map(|(node, _)| {
                WaitTicket::new(WaitTicketParts {
                    ticket_id: ticket_id(operation, grant.generation(), node),
                    operation,
                    node: node.clone(),
                    scheduler: self.scheduler,
                    tenant: create.tenant,
                    domain: grant.domain().clone(),
                    generation: grant.generation(),
                    not_after: grant.not_after(),
                    arrival: create.arrival,
                    request: create.request.clone(),
                    meanings: create.meanings.clone(),
                    constraints: create.constraints.clone(),
                    warm_key: create.stock().map(|stock| stock.key.clone()),
                })
                .context(SchedulingSnafu)
            })
            .collect::<Result<Vec<_>>>()?;
        let create_request = wire::CreateWithOfferRequest {
            version: None,
            offer: None,
            resource_request: Some(agentrun_fact_wire::convert::wire_resource_vector(
                &create.request,
            )),
            workload: create.workload.clone(),
            meanings: create.meanings.iter().map(convert::wire_meaning).collect(),
            constraints: Some(convert::wire_constraints(&create.constraints).context(WireSnafu)?),
            budget_ms: grant.budget_ms(now),
            not_after_unix_ms: grant.not_after().0,
            scheduler_instance_id: self.scheduler.to_string(),
        };
        let redeem = Redeem {
            operation,
            create: create_request,
            take: create.stock().map(|stock| stock.take.clone()),
        };
        Ok((tickets, redeem))
    }
}

impl Choice {
    /// Takes the choice back where nothing of it was told or sent: its claim ends and its trials
    /// are free again. Answers what the engine is told instead.
    pub fn withdraw(self, why: Requeue, claims: &InFlightClaims) -> DispatchResult {
        let unsent = |operation, dispatch, trials| DispatchResult::Unsent {
            operation,
            dispatch,
            why: Unsent::Requeue(why),
            trials,
        };
        match self.told {
            DispatchResult::Sending {
                operation,
                dispatch,
                node,
                trial,
                ..
            } => {
                claims.release(&node, operation);
                unsent(operation, dispatch, trial.into_iter().collect())
            }
            DispatchResult::Waiting {
                operation,
                dispatch,
                trials,
            } => unsent(operation, dispatch, trials),
            told => told,
        }
    }
}

/// The candidates of wait tickets in the order they are asked.
fn ticket_order<'a>(
    feasible: &'a [Candidate],
    immediate: &'a [Candidate],
    room_first: bool,
) -> Box<dyn Iterator<Item = &'a Candidate> + 'a> {
    if room_first {
        Box::new(
            immediate.iter().chain(
                feasible
                    .iter()
                    .filter(|candidate| candidate.standing != Standing::Immediate),
            ),
        )
    } else {
        Box::new(feasible.iter())
    }
}

/// The first `most` of `candidates` that are not tripped, or the trial of one that is: a node
/// whose trial another create holds is skipped.
fn pick<'a, 'b>(
    candidates: impl Iterator<Item = &'a Candidate>,
    most: usize,
    board: &'b FaultBoard,
    now: UnixMs,
) -> Picks<'b> {
    let mut picks = Picks {
        picked: Vec::with_capacity(most.min(8)),
        board,
        now,
    };
    for candidate in candidates {
        if picks.picked.len() >= most {
            break;
        }
        let node = candidate.node();
        if picks.picked.iter().any(|(taken, _)| taken == node) {
            continue;
        }
        match board.gate(node, now) {
            Gate::Open => picks.picked.push((node.clone(), None)),
            Gate::Trial => {
                if let Some(trial) = board.take_trial(node, now) {
                    picks.picked.push((node.clone(), Some(trial)));
                }
            }
            Gate::Shut => {}
        }
    }
    picks
}

/// The nodes one dispatch goes to. The trials among them end with it, however it ends, unless the
/// dispatch starts and takes them over: a trial nobody ends keeps its node shut.
struct Picks<'a> {
    picked: Vec<Picked>,
    board: &'a FaultBoard,
    now: UnixMs,
}

impl Picks<'_> {
    fn first(&self) -> Option<NodeKey> {
        self.picked.first().map(|(node, _)| node.clone())
    }

    /// The trials, whose ends are the taker's from here on.
    fn into_trials(mut self) -> Vec<Trial> {
        std::mem::take(&mut self.picked)
            .into_iter()
            .filter_map(|(_, trial)| trial)
            .collect()
    }
}

impl Drop for Picks<'_> {
    fn drop(&mut self) {
        for trial in self.picked.iter().filter_map(|(_, trial)| trial.as_ref()) {
            self.board.end_trial(trial, self.now);
        }
    }
}

fn ticket_id(
    operation: OperationId,
    generation: AdmissionGeneration,
    node: &NodeKey,
) -> WaitTicketId {
    let mut seed = Vec::with_capacity(64);
    seed.extend_from_slice(operation.as_bytes());
    seed.extend_from_slice(&generation.get().to_le_bytes());
    seed.extend_from_slice(node.node_id.as_str().as_bytes());
    seed.extend_from_slice(node.incarnation.as_bytes());
    let digest = ContentDigest::of_bytes(&seed);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    WaitTicketId::from_uuid(Uuid::from_bytes(bytes))
}

#[cfg(test)]
#[path = "choice.test.rs"]
mod tests;
