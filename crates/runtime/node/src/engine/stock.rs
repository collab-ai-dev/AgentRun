//! The warm index: the node's idle warm stock by tenant and key, oldest first, and what claims
//! each sandbox of it (a take, a probe, a kill) or holds it (a ready offer). Takes move stock
//! from idle to taken by a compare-and-swap under the index's lock; the index maps offers and
//! sandboxes both ways. It holds nothing durable: a restart rebuilds it from the `warm` rows.

use agentrun_identity::{OperationId, SandboxId, TenantId};
use agentrun_launch::{Charge, Resource};
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::engine::Moves;
use crate::metrics::NoWarmReason;

/// What claims a sandbox of stock: it is not idle while claimed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StockClaim {
    /// A take moved it from idle to taken.
    Take(OperationId),
    /// A probe asks its guest.
    Probe,
    /// A warm kill or the exit watch ends it.
    Kill,
}

/// A sandbox of stock as the index holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockView {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// Its tenant.
    pub tenant: TenantId,
    /// Its warm key.
    pub key: String,
    /// When it became ready, Unix milliseconds.
    pub ready_at_ms: i64,
    /// What claims it, if anything.
    pub claim: Option<StockClaim>,
    /// The operation whose ready offer holds it.
    pub held_for_offer: Option<OperationId>,
    /// Frozen stock: a local checkpoint a take restores.
    pub frozen: bool,
}

/// The stock of one tenant and key, as a state report counts it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StockCount {
    /// Idle stock no offer holds. One whose guest a probe asks is among them: it is idle again
    /// within milliseconds, or ends and is missed then. Were it missed now, a refill that comes
    /// meanwhile would build one more, which nothing ends.
    pub ready: usize,
    /// Idle stock an offer holds.
    pub held: usize,
    /// Stock being built.
    pub building: usize,
}

/// What a pick of stock found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// The sandbox moved from idle to taken.
    Taken(SandboxId),
    /// Every idle sandbox of the key is held by a probe.
    StockHeld,
    /// No idle sandbox of the key serves the take, and why.
    NoWarm(NoWarmReason),
}

#[derive(Clone, Debug)]
struct Entry {
    tenant: TenantId,
    key: String,
    ready_at_ms: i64,
    probed_at_ms: i64,
    charge: Charge,
    claim: Option<StockClaim>,
    held_for: Option<OperationId>,
    frozen: bool,
}

#[derive(Debug, Default)]
struct Inner {
    entries: AHashMap<SandboxId, Entry>,
    /// Each key's sandboxes, oldest ready first.
    order: AHashMap<(TenantId, String), Vec<SandboxId>>,
    /// Builds in flight, with their key and charge.
    building: AHashMap<SandboxId, (TenantId, String, Charge)>,
    /// Takes in flight, each with the sandbox it picked.
    takes: AHashMap<OperationId, Option<SandboxId>>,
    /// Ready offers' holds.
    offers: AHashMap<OperationId, SandboxId>,
    takes_total: u64,
    takes_peak: usize,
}

impl Inner {
    fn remove(&mut self, sandbox: &SandboxId) -> Option<Entry> {
        let entry = self.entries.remove(sandbox)?;
        let slot = (entry.tenant, entry.key.clone());
        if let Some(order) = self.order.get_mut(&slot) {
            order.retain(|held| held != sandbox);
            if order.is_empty() {
                self.order.remove(&slot);
            }
        }
        if let Some(operation) = entry.held_for {
            self.offers.remove(&operation);
        }
        Some(entry)
    }

    /// The stock that counts against the warm ceiling: idle and building.
    fn ceiling_use(&self) -> Charge {
        let idle = self
            .entries
            .values()
            .filter(|entry| !matches!(entry.claim, Some(StockClaim::Take(_))))
            .map(|entry| entry.charge);
        let building = self.building.values().map(|(_, _, charge)| *charge);
        idle.chain(building).fold(Charge::ZERO, |sum, charge| {
            sum.checked_add(&charge).unwrap_or(sum)
        })
    }
}

/// The warm index.
#[derive(Debug, Default)]
pub struct WarmStock {
    inner: Mutex<Inner>,
    /// Told of each change of what the index counts.
    moves: Moves,
    /// Rises with each such change.
    version: std::sync::atomic::AtomicU64,
}

/// A take in flight; dropping it ends the take.
#[derive(Debug)]
pub(crate) struct TakeGuard<'a> {
    stock: &'a WarmStock,
    operation: OperationId,
}

impl Drop for TakeGuard<'_> {
    fn drop(&mut self) {
        self.stock.inner.lock().takes.remove(&self.operation);
    }
}

/// A build under the warm ceiling; dropping it gives its room back unless it became stock.
#[derive(Debug)]
pub(crate) struct BuildGuard<'a> {
    stock: &'a WarmStock,
    sandbox: SandboxId,
}

impl Drop for BuildGuard<'_> {
    fn drop(&mut self) {
        let built = self.stock.inner.lock().building.remove(&self.sandbox);
        if built.is_some() {
            self.stock.moved();
        }
    }
}

impl WarmStock {
    /// An empty index.
    pub fn new() -> Self {
        WarmStock::default()
    }

    /// An empty index that tells `moves` of each change of its counts.
    pub(crate) fn telling(moves: Moves) -> Self {
        WarmStock {
            inner: Mutex::default(),
            moves,
            version: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// The number of the counts: they stand as they were read while it does.
    pub fn version(&self) -> u64 {
        self.version.load(std::sync::atomic::Ordering::Acquire)
    }

    fn moved(&self) {
        self.version
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        self.moves.note();
    }

    /// Reserves room for a build of `sandbox` under the warm ceiling: idle and building stock,
    /// this build included, stay within `fraction` of `ceiling`'s vCPUs and memory.
    pub(crate) fn reserve_build(
        &self,
        sandbox: SandboxId,
        tenant: TenantId,
        key: &str,
        charge: Charge,
        ceiling: &Charge,
        fraction: f64,
    ) -> Option<BuildGuard<'_>> {
        let mut inner = self.inner.lock();
        let used = inner.ceiling_use().checked_add(&charge)?;
        for resource in [Resource::Vcpu, Resource::Memory] {
            // Fixed at start and rounded down.
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss
            )]
            let bound = (ceiling.get(resource) as f64 * fraction.clamp(0.0, 1.0)).floor() as u64;
            if used.get(resource) > bound {
                return None;
            }
        }
        inner
            .building
            .insert(sandbox, (tenant, key.to_owned(), charge));
        drop(inner);
        self.moved();
        Some(BuildGuard {
            stock: self,
            sandbox,
        })
    }

    /// Enters a ready sandbox as idle stock, newest in its key's order.
    pub(crate) fn insert(
        &self,
        sandbox: SandboxId,
        tenant: TenantId,
        key: &str,
        ready_at_ms: i64,
        charge: Charge,
    ) {
        self.enter(sandbox, tenant, key, ready_at_ms, charge, false);
    }

    /// Enters a prepared frozen sandbox as idle stock: it is never probed and serves no offer,
    /// and it counts what its paused row is charged, no running shape.
    pub(crate) fn insert_frozen(
        &self,
        sandbox: SandboxId,
        tenant: TenantId,
        key: &str,
        ready_at_ms: i64,
        charge: Charge,
    ) {
        self.enter(sandbox, tenant, key, ready_at_ms, charge, true);
    }

    fn enter(
        &self,
        sandbox: SandboxId,
        tenant: TenantId,
        key: &str,
        ready_at_ms: i64,
        charge: Charge,
        frozen: bool,
    ) {
        let mut inner = self.inner.lock();
        inner.remove(&sandbox);
        inner.building.remove(&sandbox);
        inner.entries.insert(
            sandbox,
            Entry {
                tenant,
                key: key.to_owned(),
                ready_at_ms,
                probed_at_ms: ready_at_ms,
                charge,
                claim: None,
                held_for: None,
                frozen,
            },
        );
        // Kept oldest ready first; a restart enters the rows in any order.
        let ready: AHashMap<SandboxId, i64> = inner
            .entries
            .iter()
            .map(|(id, entry)| (*id, entry.ready_at_ms))
            .collect();
        let order = inner.order.entry((tenant, key.to_owned())).or_default();
        order.push(sandbox);
        order.sort_by_key(|held| (ready.get(held).copied().unwrap_or(i64::MAX), *held));
        drop(inner);
        self.moved();
    }

    /// Removes a sandbox from the index: taken, ended or destroyed.
    pub(crate) fn remove(&self, sandbox: &SandboxId) {
        let removed = self.inner.lock().remove(sandbox);
        if removed.is_some() {
            self.moved();
        }
    }

    /// Marks a take's operation running. A second delivery in flight is refused.
    pub(crate) fn begin_take(&self, operation: OperationId) -> Option<TakeGuard<'_>> {
        let mut inner = self.inner.lock();
        if inner.takes.contains_key(&operation) {
            return None;
        }
        inner.takes.insert(operation, None);
        inner.takes_total += 1;
        if inner.takes.len() > inner.takes_peak {
            inner.takes_peak = inner.takes.len();
            crate::metrics::METRICS
                .warm_takes_in_flight_peak
                .set(i64::try_from(inner.takes_peak).unwrap_or(i64::MAX));
        }
        Some(TakeGuard {
            stock: self,
            operation,
        })
    }

    /// Moves one idle sandbox of `tenant`'s `key` to taken by `operation`, oldest first. A take
    /// that redeems an offer names the sandbox (`only`) and considers only it. Stock another
    /// operation's offer holds is passed over.
    pub(crate) fn pick(
        &self,
        tenant: TenantId,
        key: &str,
        operation: OperationId,
        only: Option<SandboxId>,
    ) -> Pick {
        let mut inner = self.inner.lock();
        let Some(order) = inner.order.get(&(tenant, key.to_owned())).cloned() else {
            return Pick::NoWarm(if only.is_some() {
                NoWarmReason::Ended
            } else {
                NoWarmReason::NoStock
            });
        };
        let mut probed = false;
        // What passed stock over: an offer of another operation, or a claim that ends it. The
        // sandbox an offer's take names that is no longer idle has ended for it.
        let mut held = false;
        let mut ending = only.is_some();
        for sandbox in order {
            if only.is_some_and(|only| only != sandbox) {
                continue;
            }
            let Some(entry) = inner.entries.get_mut(&sandbox) else {
                continue;
            };
            match entry.claim {
                Some(StockClaim::Probe) => {
                    probed = true;
                    continue;
                }
                Some(StockClaim::Kill) => {
                    ending = true;
                    continue;
                }
                Some(StockClaim::Take(_)) => continue,
                None => {}
            }
            if entry.held_for.is_some_and(|held| held != operation) {
                held = true;
                continue;
            }
            entry.claim = Some(StockClaim::Take(operation));
            if let Some(held) = entry.held_for.take() {
                inner.offers.remove(&held);
            }
            if let Some(picked) = inner.takes.get_mut(&operation) {
                *picked = Some(sandbox);
            }
            drop(inner);
            self.moved();
            return Pick::Taken(sandbox);
        }
        if probed && only.is_none() {
            Pick::StockHeld
        } else if held {
            Pick::NoWarm(NoWarmReason::Held)
        } else if ending {
            Pick::NoWarm(NoWarmReason::Ended)
        } else {
            Pick::NoWarm(NoWarmReason::NoStock)
        }
    }

    /// Gives a taken or claimed sandbox back to idle.
    pub(crate) fn unclaim(&self, sandbox: &SandboxId) {
        let claimed = match self.inner.lock().entries.get_mut(sandbox) {
            Some(entry) => entry.claim.take(),
            None => None,
        };
        // A probe's stock is counted as idle all along.
        if claimed.is_some_and(|claim| claim != StockClaim::Probe) {
            self.moved();
        }
    }

    /// Claims `sandbox` for the node's own `claim`: no other claim and no live offer holds it.
    pub(crate) fn claim_idle(&self, sandbox: &SandboxId, claim: StockClaim) -> bool {
        let mut inner = self.inner.lock();
        let idle = (inner.entries.get_mut(sandbox))
            .filter(|entry| entry.claim.is_none() && entry.held_for.is_none());
        let Some(entry) = idle else {
            return false;
        };
        entry.claim = Some(claim);
        true
    }

    /// Claims an idle sandbox for `claim`; answers what held it where it is not idle.
    pub(crate) fn claim(
        &self,
        sandbox: &SandboxId,
        claim: StockClaim,
    ) -> Result<(), Option<StockClaim>> {
        let mut inner = self.inner.lock();
        let Some(entry) = inner.entries.get_mut(sandbox) else {
            return Err(None);
        };
        if let Some(held) = entry.claim {
            return Err(Some(held));
        }
        entry.claim = Some(claim);
        Ok(())
    }

    /// The operation whose offer holds `sandbox`.
    pub(crate) fn held_for(&self, sandbox: &SandboxId) -> Option<OperationId> {
        self.inner
            .lock()
            .entries
            .get(sandbox)
            .and_then(|entry| entry.held_for)
    }

    /// Holds the first idle sandbox of `tenant`'s `key` that no offer holds for `operation`'s
    /// ready offer; asking again for `operation` answers the same sandbox.
    pub fn hold_for_offer(
        &self,
        tenant: TenantId,
        key: &str,
        operation: OperationId,
    ) -> Option<SandboxId> {
        let mut inner = self.inner.lock();
        if let Some(held) = inner.offers.get(&operation) {
            return Some(*held);
        }
        let order = inner.order.get(&(tenant, key.to_owned()))?.clone();
        for sandbox in order {
            let Some(entry) = inner.entries.get_mut(&sandbox) else {
                continue;
            };
            if entry.claim.is_none() && entry.held_for.is_none() && !entry.frozen {
                entry.held_for = Some(operation);
                inner.offers.insert(operation, sandbox);
                drop(inner);
                self.moved();
                return Some(sandbox);
            }
        }
        None
    }

    /// Ends the hold of `operation`'s offer, if one holds stock.
    pub fn release_offer(&self, operation: &OperationId) -> Option<SandboxId> {
        let mut inner = self.inner.lock();
        let sandbox = inner.offers.remove(operation)?;
        if let Some(entry) = inner.entries.get_mut(&sandbox) {
            entry.held_for = None;
        }
        drop(inner);
        self.moved();
        Some(sandbox)
    }

    /// The sandbox `operation`'s offer holds.
    pub fn offer_sandbox(&self, operation: &OperationId) -> Option<SandboxId> {
        self.inner.lock().offers.get(operation).copied()
    }

    /// Whether the stock of `tenant`'s `key` is frozen, so that a take of it restores a guest.
    pub(crate) fn is_frozen(&self, tenant: TenantId, key: &str) -> bool {
        let inner = self.inner.lock();
        (inner.order.get(&(tenant, key.to_owned())))
            .and_then(|order| order.iter().next())
            .and_then(|first| inner.entries.get(first))
            .is_some_and(|entry| entry.frozen)
    }

    /// The running stock that a round of the probe may ask.
    pub(crate) fn idle(&self) -> usize {
        (self.inner.lock().entries.values())
            .filter(|entry| !entry.frozen)
            .count()
    }

    /// Idle stock due for a probe at `now_ms` (not probed for `period_ms`), oldest probe first,
    /// at most `most`. What a live offer holds is promised, and is due once the offer ended.
    pub(crate) fn due_for_probe(&self, now_ms: i64, period_ms: i64, most: usize) -> Vec<SandboxId> {
        let inner = self.inner.lock();
        let mut due: Vec<(i64, SandboxId)> = inner
            .entries
            .iter()
            .filter(|(_, entry)| {
                entry.claim.is_none()
                    && entry.held_for.is_none()
                    && !entry.frozen
                    && now_ms.saturating_sub(entry.probed_at_ms) >= period_ms
            })
            .map(|(sandbox, entry)| (entry.probed_at_ms, *sandbox))
            .collect();
        due.sort();
        due.into_iter().take(most).map(|(_, id)| id).collect()
    }

    /// Records a probe of `sandbox` at `now_ms` and gives its claim back.
    pub(crate) fn probed(&self, sandbox: &SandboxId, now_ms: i64) {
        if let Some(entry) = self.inner.lock().entries.get_mut(sandbox) {
            entry.probed_at_ms = now_ms;
            if entry.claim == Some(StockClaim::Probe) {
                entry.claim = None;
            }
        }
    }

    /// Every sandbox of stock.
    pub fn list(&self) -> Vec<StockView> {
        let inner = self.inner.lock();
        let mut views: Vec<StockView> = inner
            .entries
            .iter()
            .map(|(sandbox, entry)| StockView {
                sandbox_id: *sandbox,
                tenant: entry.tenant,
                key: entry.key.clone(),
                ready_at_ms: entry.ready_at_ms,
                claim: entry.claim,
                held_for_offer: entry.held_for,
                frozen: entry.frozen,
            })
            .collect();
        views.sort_by_key(|view| (view.ready_at_ms, view.sandbox_id));
        views
    }

    /// The stock of each tenant and key.
    pub fn counts(&self) -> Vec<((TenantId, String), StockCount)> {
        let inner = self.inner.lock();
        let mut counts: AHashMap<(TenantId, String), StockCount> = AHashMap::new();
        for entry in inner.entries.values() {
            let count = counts.entry((entry.tenant, entry.key.clone())).or_default();
            match (entry.claim, entry.held_for) {
                (None | Some(StockClaim::Probe), None) => count.ready += 1,
                (None, Some(_)) => count.held += 1,
                _ => {}
            }
        }
        for (tenant, key, _) in inner.building.values() {
            counts.entry((*tenant, key.clone())).or_default().building += 1;
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by(|a, b| a.0.cmp(&b.0));
        counts
    }

    /// Whether a take of `operation` runs, and the sandbox it picked last.
    pub fn taking(&self, operation: &OperationId) -> Option<Option<SandboxId>> {
        self.inner.lock().takes.get(operation).copied()
    }

    /// The takes in flight now.
    pub fn takes_in_flight(&self) -> usize {
        self.inner.lock().takes.len()
    }

    /// The takes since the start, and the most in flight at once.
    pub fn takes(&self) -> (u64, usize) {
        let inner = self.inner.lock();
        (inner.takes_total, inner.takes_peak)
    }
}

#[cfg(test)]
#[path = "stock.test.rs"]
mod tests;
