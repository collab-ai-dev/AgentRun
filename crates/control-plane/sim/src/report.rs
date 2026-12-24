//! A run's report: what happened, what broke, and the digest two runs of one seed share.

use std::collections::BTreeMap;
use std::fmt;

use agentrun_identity::TenantId;
use agentrun_scheduling::{FairShare, ResourceVector, Weight};
use serde::Serialize;

use crate::client::ClientOutcome;
use crate::event::Event;
use crate::invariants::Violation;
use crate::node::Life;
use crate::sim::{Phase, Simulation, millis};
use crate::trouble::Trouble;
use crate::workload::Reports;

/// Counts of what a run did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Stats {
    /// Events the interleaving ran.
    pub events: u64,
    /// Creates that arrived.
    pub arrivals: u64,
    /// The fewest live nodes a running replica saw at a turn, none where none turned.
    pub live_nodes_lowest: Option<u64>,
    /// The most answers, events and queued creates one replica's engine found at a turn.
    pub backlog_largest: u64,
    /// The most node states that waited for one replica's engine.
    pub facts_waiting_largest: u64,
    /// Creates no API server took (none ran).
    pub unserved: u64,
    /// Answers by outcome.
    pub outcomes: BTreeMap<String, u64>,
    /// Answer latencies of placed creates, in milliseconds, bucketed by power of two.
    pub placed_latency_ms: BTreeMap<u64, u64>,
    /// Sandboxes nodes admitted.
    pub admitted: u64,
    /// Sandboxes nodes admitted, by tenant.
    pub admitted_by_tenant: BTreeMap<TenantId, u64>,
    /// Sandboxes that reached their expiry.
    pub expired: u64,
    /// Direct creates sent.
    pub direct_creates: u64,
    /// Ticket dispatches.
    pub ticket_dispatches: u64,
    /// The pressure that replicas read when they sent a create on, by its name.
    pub pressure_readings: BTreeMap<&'static str, u64>,
    /// Offers that creates redeemed.
    pub offers_redeemed: u64,
    /// Creates placed, by the second of their answer.
    pub placed_at_secs: BTreeMap<u64, u64>,
    /// Sandboxes nodes admitted, by the node's place.
    pub admitted_by_node: BTreeMap<usize, u64>,
    /// States of nodes that did not reach a replica.
    pub states_missed: u64,
    /// Queries sent.
    pub queries: u64,
    /// Cancels sent.
    pub cancels: u64,
    /// Strays reported.
    pub strays: u64,
    /// Takes tried.
    pub takes: u64,
    /// Takes that took stock.
    pub taken: u64,
    /// Creates a wait ticket's offer of idle stock served.
    pub taken_by_offer: u64,
    /// Sandboxes a take not answered took, reaped by ID.
    pub takes_reaped: u64,
    /// Warm stock builds.
    pub stock_builds: u64,
    /// Warm stock killed by the warm controller.
    pub stock_killed: u64,
    /// Deletes by tenants.
    pub deletes: u64,
    /// Callers that left early.
    pub callers_left: u64,
    /// Creates the API server timed out.
    pub timed_out: u64,
    /// Requests lost on the way.
    pub lost_requests: u64,
    /// Replies lost on the way back.
    pub lost_replies: u64,
    /// Calls that ran out of time.
    pub call_timeouts: u64,
    /// Rounds the engines ran.
    pub rounds: u64,
    /// Resyncs asked after a gap.
    pub resyncs: u64,
    /// Channels that ended.
    pub channels_ended: u64,
    /// Membership reads the store refused.
    pub membership_unread: u64,
    /// Registrations the store refused.
    pub registrations_refused: u64,
    /// Quota acquires granted.
    pub quota_granted: u64,
    /// Quota acquires refused full.
    pub quota_full: u64,
    /// Quota acquires the derived state did not answer.
    pub quota_unanswered: u64,
    /// Creates admitted from a local bucket.
    pub local_admits: u64,
    /// Charges whose release failed.
    pub quota_release_failed: u64,
    /// Charges that went back to a tenant's counter.
    pub quota_returned: u64,
    /// Counters that were compared with what they may count at most.
    pub quota_counters_checked: u64,
    /// Reconciles applied.
    pub reconciles: u64,
    /// Admin loop bodies started.
    pub admin_rounds: u64,
    /// Probes sent.
    pub probes: u64,
    /// Probes that found a node unreachable.
    pub probes_unanswered: u64,
    /// Tombstones written.
    pub tombstones: u64,
    /// Faults started.
    pub faults: u64,
    /// Silences.
    pub silences: u64,
    /// Crashes.
    pub crashes: u64,
    /// Second sandboxes of a create left running because the replica that knew of them crashed
    /// before their node could be told: each lives until its expiry.
    pub orphans_of_dead_replicas: u64,
    /// Nodes that left for good.
    pub leaves: u64,
    /// What nodes that failed every create cost.
    pub trouble: Trouble,
}

impl Stats {
    /// Counts an answer.
    pub(crate) fn answered(&mut self, outcome: &ClientOutcome, latency_ms: u64, at_ms: u64) {
        *self.outcomes.entry(outcome.name()).or_default() += 1;
        if matches!(
            outcome,
            ClientOutcome::Placed { .. } | ClientOutcome::Taken { .. }
        ) {
            let bucket = latency_ms.max(1).next_power_of_two();
            *self.placed_latency_ms.entry(bucket).or_default() += 1;
            *self.placed_at_secs.entry(at_ms / 1_000).or_default() += 1;
        }
    }
}

/// The spread of backlogged tenants' weighted dominant shares, sampled every second of the load.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FairnessSampler {
    /// Samples taken with at least two backlogged tenants.
    pub samples: u64,
    /// The sum of each tenant's weighted dominant share over its backlogged samples, in parts
    /// per million.
    pub share_sums: BTreeMap<String, u64>,
    /// How many samples each tenant was backlogged in.
    pub backlogged: BTreeMap<String, u64>,
    /// The largest spread between two backlogged tenants' weighted shares, in parts per million.
    pub max_spread_ppm: u64,
    /// The sum of spreads, in parts per million.
    pub spread_sum_ppm: u64,
}

impl FairnessSampler {
    /// Each tenant's mean weighted share while backlogged, in parts per million.
    pub fn means(&self) -> BTreeMap<String, u64> {
        self.share_sums
            .iter()
            .map(|(t, sum)| {
                let n = self.backlogged.get(t).copied().unwrap_or(1).max(1);
                (t.clone(), sum / n)
            })
            .collect()
    }
}

fn ppm(share: &FairShare) -> u64 {
    let r = share.weighted();
    let den = r.denominator().max(1);
    u64::try_from(r.numerator().saturating_mul(1_000_000) / den).unwrap_or(u64::MAX)
}

impl Simulation {
    /// Idle warm stock on the nodes that run, by tenant and key.
    pub(crate) fn warm_idle(&self) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        for node in self.nodes.iter().filter(|n| n.runs()) {
            for s in node.sandboxes() {
                if let (crate::node::SandboxState::Idle, Some(key)) = (s.state, &s.warm_key) {
                    *out.entry(format!("{}/{}", s.tenant, key.as_str()))
                        .or_default() += 1;
                }
            }
        }
        out
    }

    /// Samples the weighted dominant shares of the tenants every replica has work queued for,
    /// from what the nodes hold.
    pub(crate) fn sample(&mut self) {
        let now = self.clock.now();
        if now < self.end {
            self.q.at(now.plus(1_000), Event::Sample);
        }
        if self.phase != Phase::Load || now.since(self.start) < 10_000 {
            return;
        }
        let mut capacity = ResourceVector::new();
        let mut usage: BTreeMap<TenantId, ResourceVector> = BTreeMap::new();
        for node in self
            .nodes
            .iter()
            .filter(|n| n.life == Life::Up && !n.draining())
        {
            capacity = capacity
                .checked_add(&node.spec.allocatable())
                .unwrap_or(capacity);
            for s in node.sandboxes() {
                let held = usage.entry(s.tenant).or_default();
                *held = held
                    .checked_add(&s.request)
                    .unwrap_or_else(|_| held.clone());
            }
        }
        let up: Vec<usize> = (0..self.replicas.len())
            .filter(|r| self.replicas[*r].up)
            .collect();
        let mut shares = Vec::new();
        for tenant in &self.tenants {
            let backlogged = !up.is_empty()
                && up
                    .iter()
                    .all(|r| self.replicas[*r].engine().fairness().load(tenant.id).queued > 0);
            if !backlogged {
                continue;
            }
            let held = usage.get(&tenant.id).cloned().unwrap_or_default();
            let share = FairShare::of(
                &held,
                &capacity,
                Weight::new(tenant.plan.weight).unwrap_or_default(),
            );
            shares.push((tenant.id.to_string(), ppm(&share)));
        }
        if shares.len() < 2 {
            return;
        }
        let max = shares.iter().map(|(_, s)| *s).max().unwrap_or(0);
        let min = shares.iter().map(|(_, s)| *s).min().unwrap_or(0);
        let f = &mut self.fairness;
        f.samples += 1;
        f.max_spread_ppm = f.max_spread_ppm.max(max - min);
        f.spread_sum_ppm += max - min;
        for (tenant, share) in shares {
            *f.share_sums.entry(tenant.clone()).or_default() += share;
            *f.backlogged.entry(tenant).or_default() += 1;
        }
    }
}

/// A run's report.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    /// The workload.
    pub workload: String,
    /// The seed.
    pub seed: u64,
    /// Simulated time, in milliseconds.
    pub simulated_ms: u64,
    /// The digest of everything the run did, in order.
    pub digest: String,
    /// Steps folded into the digest.
    pub steps: u64,
    /// Nodes up, silent and down at the end.
    pub nodes_up_silent_down: (usize, usize, usize),
    /// When its nodes reported.
    pub reports: Reports,
    /// What the run did.
    pub stats: Stats,
    /// The fairness samples.
    pub fairness: FairnessSampler,
    /// Store calls, refusals and lost replies.
    pub store_calls: (u64, u64, u64),
    /// Broken invariants, the first of them whole.
    pub violations: Vec<ViolationReport>,
    /// All broken invariants, counted.
    pub violation_count: u64,
    /// The largest quota excess no reconcile excuses, by tenant.
    pub quota_excess: BTreeMap<String, u64>,
    /// The most sandboxes the quota check excused at once.
    pub quota_excused_max: u64,
    /// Idle warm stock at the end, by tenant and key.
    pub warm_idle: BTreeMap<String, u64>,
    /// Sandboxes running at the end on nodes that run.
    pub running_at_end: u64,
    /// Each fence the cell tenure was held at, with its holder.
    pub tenures: BTreeMap<u64, String>,
}

/// A broken invariant, as a report carries it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ViolationReport {
    /// When, in milliseconds since the start.
    pub at_ms: u64,
    /// What broke.
    pub kind: String,
    /// The details.
    pub detail: String,
}

impl Report {
    /// The report of a finished run.
    pub(crate) fn of(sim: &Simulation) -> Report {
        let log = sim.store.log();
        Report {
            workload: sim.config.workload.name().to_owned(),
            seed: sim.config.seed,
            simulated_ms: millis(sim.clock.elapsed()),
            digest: format!("{:016x}", sim.q.digest()),
            steps: sim.stats.events,
            nodes_up_silent_down: sim.node_lives(),
            reports: sim.config.reports,
            stats: sim.stats.clone(),
            fairness: sim.fairness.clone(),
            store_calls: (log.calls, log.refused, log.lost),
            violations: sim
                .violations
                .iter()
                .map(|v: &Violation| ViolationReport {
                    at_ms: v.at.since(sim.start),
                    kind: v.kind.name().to_owned(),
                    detail: v.detail.clone(),
                })
                .collect(),
            violation_count: sim.violation_count,
            quota_excess: sim
                .checks
                .quota_excess
                .iter()
                .map(|(t, e)| (t.to_string(), *e))
                .collect(),
            quota_excused_max: sim.checks.quota_excused,
            warm_idle: sim.warm_idle(),
            running_at_end: sim
                .nodes
                .iter()
                .filter(|n| n.runs())
                .map(|n| n.sandboxes().count() as u64)
                .sum(),
            tenures: log
                .tenures
                .iter()
                .map(|(fence, holder, _)| (*fence, holder.clone()))
                .collect(),
        }
    }

    /// Whether every invariant held.
    pub fn passed(&self) -> bool {
        self.violation_count == 0
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "workload {} seed {} simulated {} ms digest {} steps {}",
            self.workload, self.seed, self.simulated_ms, self.digest, self.steps
        )?;
        writeln!(
            f,
            "arrivals {} admitted {} expired {} strays {} rounds {} direct {} tickets {} queries {} cancels {}",
            self.stats.arrivals,
            self.stats.admitted,
            self.stats.expired,
            self.stats.strays,
            self.stats.rounds,
            self.stats.direct_creates,
            self.stats.ticket_dispatches,
            self.stats.queries,
            self.stats.cancels
        )?;
        writeln!(
            f,
            "live nodes lowest {}; backlog largest {}; states waiting largest {}; reports {}",
            self.stats
                .live_nodes_lowest
                .map_or_else(|| "none".to_owned(), |n| n.to_string()),
            self.stats.backlog_largest,
            self.stats.facts_waiting_largest,
            match self.reports {
                Reports::OnChange => "on change",
                Reports::AtBeat => "at the beat",
            }
        )?;
        writeln!(f, "outcomes:")?;
        for (outcome, n) in &self.stats.outcomes {
            writeln!(f, "  {outcome:<40} {n}")?;
        }
        writeln!(
            f,
            "faults {} (silences {} crashes {} leaves {}); lost requests {} replies {}; call timeouts {}; orphans of dead replicas {}",
            self.stats.faults,
            self.stats.silences,
            self.stats.crashes,
            self.stats.leaves,
            self.stats.lost_requests,
            self.stats.lost_replies,
            self.stats.call_timeouts,
            self.stats.orphans_of_dead_replicas
        )?;
        let trouble = &self.stats.trouble;
        if trouble.attempts > 0 {
            writeln!(
                f,
                "failing nodes: attempts {} recovered after {:?} ms, answered after {} ms, outcomes {:?}",
                trouble.attempts,
                trouble.recovered_after_ms,
                trouble.answered_after_ms,
                trouble.outcomes
            )?;
        }
        writeln!(
            f,
            "store calls {} refused {} lost {}; tombstones {}; reconciles {}; probes {} unanswered {}",
            self.store_calls.0,
            self.store_calls.1,
            self.store_calls.2,
            self.stats.tombstones,
            self.stats.reconciles,
            self.stats.probes,
            self.stats.probes_unanswered
        )?;
        writeln!(
            f,
            "quota granted {} returned {} full {} unanswered {} local {}; counters checked {}; excess past margin {:?}; excused at most {}",
            self.stats.quota_granted,
            self.stats.quota_returned,
            self.stats.quota_full,
            self.stats.quota_unanswered,
            self.stats.local_admits,
            self.stats.quota_counters_checked,
            self.quota_excess,
            self.quota_excused_max
        )?;
        writeln!(
            f,
            "warm: takes {} taken {} by offer {} reaped {} builds {} killed {}; idle at the end {:?}",
            self.stats.takes,
            self.stats.taken,
            self.stats.taken_by_offer,
            self.stats.takes_reaped,
            self.stats.stock_builds,
            self.stats.stock_killed,
            self.warm_idle
        )?;
        if self.fairness.samples > 0 {
            writeln!(
                f,
                "fairness: {} samples, mean weighted shares (ppm) {:?}, spread max {} mean {}",
                self.fairness.samples,
                self.fairness.means(),
                self.fairness.max_spread_ppm,
                self.fairness.spread_sum_ppm / self.fairness.samples.max(1)
            )?;
        }
        writeln!(
            f,
            "nodes up/silent/down at the end: {:?}; tenure fences {:?}",
            self.nodes_up_silent_down,
            self.tenures.keys().collect::<Vec<_>>()
        )?;
        if self.violation_count == 0 {
            writeln!(f, "invariants: every one held")?;
        } else {
            writeln!(f, "invariants: {} violations", self.violation_count)?;
            for v in &self.violations {
                writeln!(f, "  +{} ms [{}] {}", v.at_ms, v.kind, v.detail)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
