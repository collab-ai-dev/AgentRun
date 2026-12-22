//! The capacity ledger's arithmetic: one ledger for every path that starts a guest.
//!
//! The ledger keeps four kinds of room against one ceiling:
//!
//! - **committed**: the sum of every live row's charge, in total and per tenant;
//! - **offered**: room promised to live ready offers and inbound holds, at most one an operation;
//! - **admitting**: room of admissions decided and not committed yet;
//! - **exiting**: for each VMM a kill or pause ended that is still exiting, what its row gave up.
//!
//! Every decision checks that all four plus what it asks fit the ceiling. A refused decision
//! leaves the ledger unchanged, and every release is idempotent. The ledger holds no lock and
//! runs no statement: the store holds it under its own lock, below its writers.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt;

use agentrun_identity::{BackendId, OperationId, SandboxId, TenantId};
use snafu::OptionExt;

use crate::charge::Charge;
use crate::error::{
    DuplicateRowSnafu, OverflowSnafu, Result, UnadmittedIncreaseSnafu, UnknownAdmissionSnafu,
    UnknownRowSnafu,
};
use crate::refusal::{Refusal, RefusalCode};

/// The detail prefix of a ledger refusal for want of room.
pub const LEDGER_SHORT: &str = "LEDGER_SHORT";

/// An admission decided and not committed yet: room in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdmissionId(u64);

impl AdmissionId {
    /// The admission's number, unique within one ledger.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for AdmissionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// What an admission's commit makes of its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum InFlightKind {
    /// A start: the room becomes the row's charge.
    Start,
    /// A step that charges more: the row's charge becomes `target`, and what the step gave up
    /// beside what it added is released.
    Step { target: Charge },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct InFlight {
    sandbox: SandboxId,
    room: Charge,
    kind: InFlightKind,
}

/// Whether an offer is a ready offer or a migration's inbound hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OfferKind {
    /// A ready offer of a wait ticket.
    Ready,
    /// A migration target's hold of room for the restore that will follow.
    InboundHold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Offer {
    room: Charge,
    kind: OfferKind,
}

/// What the store knows, under the ledger, beside the ledger's own room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AdmitConditions {
    /// Whether the admission fence is closed, for any of its reasons.
    pub fence_closed: bool,
    /// Whether a filesystem of node data is full.
    pub data_full: bool,
}

impl AdmitConditions {
    /// The fence open and no filesystem full.
    pub const OPEN: AdmitConditions = AdmitConditions {
        fence_closed: false,
        data_full: false,
    };
}

/// What a step needs of the ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StepAdmission {
    /// The step charges more of some resource: its added room is in flight until it commits.
    Admitted(AdmissionId),
    /// The step charges the same or less: it is not admitted; it sets the row's charge with
    /// [`CapacityLedger::set_row_charge`].
    NotNeeded,
}

/// A snapshot of the ledger's totals, which the store publishes after each change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LedgerView {
    /// The ceiling of each resource.
    pub ceiling: Charge,
    /// The sum of every live row's charge.
    pub committed: Charge,
    /// Room promised to live offers and inbound holds.
    pub offered: Charge,
    /// Room of admissions in flight.
    pub admitting: Charge,
    /// Room kept for VMMs still exiting.
    pub exiting: Charge,
    /// The number of rows charged.
    pub rows: usize,
    /// The number of live offers and holds.
    pub offers: usize,
    /// The number of admissions in flight.
    pub in_flight: usize,
}

impl LedgerView {
    /// Everything the ledger holds against its ceiling.
    pub fn used(&self) -> Option<Charge> {
        self.committed
            .checked_add(&self.offered)?
            .checked_add(&self.admitting)?
            .checked_add(&self.exiting)
    }

    /// What the ceiling has left, each resource at least 0.
    pub fn free(&self) -> Charge {
        match self.used() {
            Some(used) => self.ceiling.saturating_sub(&used),
            None => Charge::ZERO,
        }
    }

    /// The placement actor's check after every turn: committed plus offered fits the ceiling.
    pub fn committed_and_offered_fit(&self) -> bool {
        self.committed
            .checked_add(&self.offered)
            .is_some_and(|sum| sum.fits_within(&self.ceiling))
    }

    /// Whether some resource the node sells has reached its ceiling: the ledger's reading of
    /// host pressure, which is then critical. A resource with a ceiling of 0 (a plane that is
    /// off) is not counted.
    pub fn any_ceiling_reached(&self) -> bool {
        let used = self.used();
        crate::charge::Resource::ALL.into_iter().any(|resource| {
            let ceiling = self.ceiling.get(resource);
            ceiling > 0 && used.is_none_or(|used| used.get(resource) >= ceiling)
        })
    }
}

/// The capacity ledger.
#[derive(Clone, Debug)]
pub struct CapacityLedger {
    ceiling: Charge,
    rows: BTreeMap<SandboxId, Charge>,
    tenants: BTreeMap<TenantId, Charge>,
    committed: Charge,
    offers: BTreeMap<OperationId, Offer>,
    offered: Charge,
    in_flight: BTreeMap<AdmissionId, InFlight>,
    admitting: Charge,
    exiting_vmms: BTreeMap<BackendId, Charge>,
    exiting: Charge,
    next_admission: u64,
}

impl CapacityLedger {
    /// An empty ledger with this ceiling.
    pub fn new(ceiling: Charge) -> Self {
        CapacityLedger {
            ceiling,
            rows: BTreeMap::new(),
            tenants: BTreeMap::new(),
            committed: Charge::ZERO,
            offers: BTreeMap::new(),
            offered: Charge::ZERO,
            in_flight: BTreeMap::new(),
            admitting: Charge::ZERO,
            exiting_vmms: BTreeMap::new(),
            exiting: Charge::ZERO,
            next_admission: 1,
        }
    }

    /// The ledger rebuilt from the store's rows at open: each live row's charge. A ledger
    /// rebuilt over a ceiling that shrank may hold more than it; it then admits nothing that adds
    /// until enough is released.
    pub fn rebuild(
        ceiling: Charge,
        rows: impl IntoIterator<Item = (SandboxId, Charge)>,
    ) -> Result<Self> {
        let mut ledger = CapacityLedger::new(ceiling);
        for (sandbox, charge) in rows {
            if ledger.rows.contains_key(&sandbox) {
                return DuplicateRowSnafu {
                    sandbox: sandbox.to_string(),
                }
                .fail();
            }
            ledger.add_committed(sandbox, &charge)?;
        }
        Ok(ledger)
    }

    /// The ceiling.
    pub const fn ceiling(&self) -> Charge {
        self.ceiling
    }

    /// The totals, as the store publishes them.
    pub fn view(&self) -> LedgerView {
        LedgerView {
            ceiling: self.ceiling,
            committed: self.committed,
            offered: self.offered,
            admitting: self.admitting,
            exiting: self.exiting,
            rows: self.rows.len(),
            offers: self.offers.len(),
            in_flight: self.in_flight.len(),
        }
    }

    /// The charge of a row, if it is charged.
    pub fn row_charge(&self, sandbox: &SandboxId) -> Option<Charge> {
        self.rows.get(sandbox).copied()
    }

    /// The sum of a tenant's rows.
    pub fn tenant_charge(&self, tenant: &TenantId) -> Charge {
        self.tenants.get(tenant).copied().unwrap_or(Charge::ZERO)
    }

    /// Every tenant with a charge, and its sum.
    pub fn tenants(&self) -> impl Iterator<Item = (&TenantId, &Charge)> {
        self.tenants.iter()
    }

    /// The room an offer or hold of `operation` holds, if it is live.
    pub fn offer(&self, operation: &OperationId) -> Option<(Charge, OfferKind)> {
        self.offers
            .get(operation)
            .map(|offer| (offer.room, offer.kind))
    }

    /// The room an admission holds in flight, if it is in flight.
    pub fn in_flight(&self, admission: AdmissionId) -> Option<Charge> {
        self.in_flight.get(&admission).map(|entry| entry.room)
    }

    /// What a still-exiting VMM keeps charged, if anything.
    pub fn exiting(&self, vmm: &BackendId) -> Option<Charge> {
        self.exiting_vmms.get(vmm).copied()
    }

    /// Everything the ledger holds against its ceiling.
    fn used(&self) -> Option<Charge> {
        self.committed
            .checked_add(&self.offered)?
            .checked_add(&self.admitting)?
            .checked_add(&self.exiting)
    }

    /// Refuses unless `demand` fits the ceiling beside everything held, less `freed` (room the
    /// same decision gives back first, such as an inbound hold).
    fn check_room(
        &self,
        demand: &Charge,
        freed: &Charge,
        conditions: AdmitConditions,
    ) -> Result<(), Refusal> {
        if conditions.fence_closed {
            return Err(Refusal::new(
                RefusalCode::NodeDraining,
                "the admission fence is closed",
            ));
        }
        if conditions.data_full {
            return Err(Refusal::capacity(
                "DATA_FULL: a filesystem of node data is full",
            ));
        }
        let used = self
            .used()
            .map(|used| used.saturating_sub(freed))
            .unwrap_or(self.ceiling);
        let left = self.ceiling.saturating_sub(&used);
        match demand.shortfall(&left) {
            None => Ok(()),
            Some(shortfall) => Err(Refusal::capacity(format!("{LEDGER_SHORT}: {shortfall}"))),
        }
    }

    fn mint_admission(&mut self) -> AdmissionId {
        let id = AdmissionId(self.next_admission);
        self.next_admission += 1;
        id
    }

    fn add_in_flight(&mut self, entry: InFlight) -> std::result::Result<AdmissionId, Refusal> {
        let admitting = self.admitting.checked_add(&entry.room).ok_or_else(|| {
            Refusal::capacity(format!("{LEDGER_SHORT}: the room in flight overflows"))
        })?;
        self.admitting = admitting;
        let id = self.mint_admission();
        self.in_flight.insert(id, entry);
        Ok(id)
    }

    /// Step 3 of a start that writes a row: refuses while the fence is closed or a filesystem of
    /// node data is full, checks that committed plus everything promised plus `charge` fits the
    /// ceiling, and takes `charge` as room in flight.
    pub fn admit_start(
        &mut self,
        sandbox: SandboxId,
        charge: Charge,
        conditions: AdmitConditions,
    ) -> std::result::Result<AdmissionId, Refusal> {
        self.check_room(&charge, &Charge::ZERO, conditions)?;
        self.add_in_flight(InFlight {
            sandbox,
            room: charge,
            kind: InFlightKind::Start,
        })
    }

    /// A create that redeems a ready offer: its charge must equal the offer's, and the offer's
    /// room moves into room in flight with no check of the ceiling, so a release that races it
    /// finds no offer. A valid offer is never refused for the room it protects.
    pub fn redeem_offer(
        &mut self,
        operation: OperationId,
        sandbox: SandboxId,
        charge: Charge,
    ) -> std::result::Result<AdmissionId, Refusal> {
        let Some(offer) = self.offers.get(&operation).copied() else {
            return Err(Refusal::new(
                RefusalCode::OfferInvalidOrExpired,
                "no live offer for the operation",
            ));
        };
        if offer.kind != OfferKind::Ready {
            return Err(Refusal::new(
                RefusalCode::OfferInvalidOrExpired,
                "the operation holds an inbound hold, not a ready offer",
            ));
        }
        if offer.room != charge {
            return Err(Refusal::new(
                RefusalCode::InvalidRequest,
                format!(
                    "the create's charge ({charge}) differs from its offer's ({})",
                    offer.room
                ),
            ));
        }
        let admitting = self.admitting.checked_add(&charge).ok_or_else(|| {
            Refusal::capacity(format!("{LEDGER_SHORT}: the room in flight overflows"))
        })?;
        self.offers.remove(&operation);
        self.offered = self.offered.saturating_sub(&offer.room);
        self.admitting = admitting;
        let id = self.mint_admission();
        self.in_flight.insert(
            id,
            InFlight {
                sandbox,
                room: charge,
                kind: InFlightKind::Start,
            },
        );
        Ok(id)
    }

    /// A restore a migration brought, admitted under its target's inbound hold: the hold's room
    /// is freed and the start checked under the same hold of the ledger, so no other decision
    /// spends the room between the two. A refused start leaves the hold in place. A restore
    /// whose hold has gone is checked as any start.
    pub fn admit_with_hold(
        &mut self,
        hold: OperationId,
        sandbox: SandboxId,
        charge: Charge,
        conditions: AdmitConditions,
    ) -> std::result::Result<AdmissionId, Refusal> {
        let held = match self.offers.get(&hold) {
            Some(offer) if offer.kind == OfferKind::InboundHold => Some(offer.room),
            _ => None,
        };
        let freed = held.unwrap_or(Charge::ZERO);
        self.check_room(&charge, &freed, conditions)?;
        let admitting = self.admitting.checked_add(&charge).ok_or_else(|| {
            Refusal::capacity(format!("{LEDGER_SHORT}: the room in flight overflows"))
        })?;
        if let Some(room) = held {
            self.offers.remove(&hold);
            self.offered = self.offered.saturating_sub(&room);
        }
        self.admitting = admitting;
        let id = self.mint_admission();
        self.in_flight.insert(
            id,
            InFlight {
                sandbox,
                room: charge,
                kind: InFlightKind::Start,
            },
        );
        Ok(id)
    }

    /// Promises `room` to a ready offer or an inbound hold of `operation`. A node holds at most
    /// one live offer for an operation: asking again with the same room and kind answers the
    /// live one; asking with another refuses `duplicate_conflict`.
    pub fn reserve_offer(
        &mut self,
        operation: OperationId,
        room: Charge,
        kind: OfferKind,
        conditions: AdmitConditions,
    ) -> std::result::Result<(), Refusal> {
        if let Some(live) = self.offers.get(&operation) {
            if live.room == room && live.kind == kind {
                return Ok(());
            }
            return Err(Refusal::new(
                RefusalCode::DuplicateConflict,
                "the operation holds another offer",
            ));
        }
        self.check_room(&room, &Charge::ZERO, conditions)?;
        let offered = self.offered.checked_add(&room).ok_or_else(|| {
            Refusal::capacity(format!("{LEDGER_SHORT}: the offered room overflows"))
        })?;
        self.offered = offered;
        self.offers.insert(operation, Offer { room, kind });
        Ok(())
    }

    /// Releases an offer or hold (declined, expired, drained, released): the room it held, or
    /// `None` when none is live. Idempotent.
    pub fn release_offer(&mut self, operation: &OperationId) -> Option<Charge> {
        let offer = self.offers.remove(operation)?;
        self.offered = self.offered.saturating_sub(&offer.room);
        Some(offer.room)
    }

    /// Releases every offer and hold, as a rising drain does: the room they held.
    pub fn release_all_offers(&mut self) -> Charge {
        let offered = self.offered;
        self.offers.clear();
        self.offered = Charge::ZERO;
        offered
    }

    /// Step 5 of a start, or the end of a step that charged more: the room in flight becomes
    /// the row's charge.
    pub fn commit(&mut self, admission: AdmissionId) -> Result<()> {
        let entry = self
            .in_flight
            .get(&admission)
            .copied()
            .context(UnknownAdmissionSnafu {
                admission: admission.get(),
            })?;
        match entry.kind {
            InFlightKind::Start => {
                if self.rows.contains_key(&entry.sandbox) {
                    return DuplicateRowSnafu {
                        sandbox: entry.sandbox.to_string(),
                    }
                    .fail();
                }
                self.add_committed(entry.sandbox, &entry.room)?;
            }
            InFlightKind::Step { target } => {
                let current = self
                    .rows
                    .get(&entry.sandbox)
                    .copied()
                    .context(UnknownRowSnafu {
                        sandbox: entry.sandbox.to_string(),
                    })?;
                // The row changed since the step was admitted: what it would add now is more
                // than the room in flight holds.
                if !target.saturating_sub(&current).fits_within(&entry.room) {
                    return UnadmittedIncreaseSnafu {
                        sandbox: entry.sandbox.to_string(),
                    }
                    .fail();
                }
                self.replace_committed(entry.sandbox, &current, &target)?;
            }
        }
        self.in_flight.remove(&admission);
        self.admitting = self.admitting.saturating_sub(&entry.room);
        Ok(())
    }

    /// A start or step that fails before its commit gives its room in flight back: the room,
    /// or `None` when the admission is not in flight. Idempotent.
    pub fn abandon(&mut self, admission: AdmissionId) -> Option<Charge> {
        let entry = self.in_flight.remove(&admission)?;
        self.admitting = self.admitting.saturating_sub(&entry.room);
        Some(entry.room)
    }

    /// A step of a charged row (a resume, a grow, a pause, a shrink). A step that charges more
    /// of some resource is admitted again for what it adds; one that charges the same or less
    /// is not.
    pub fn admit_step(
        &mut self,
        sandbox: SandboxId,
        target: Charge,
        conditions: AdmitConditions,
    ) -> std::result::Result<StepAdmission, Refusal> {
        let Some(current) = self.rows.get(&sandbox).copied() else {
            return Err(Refusal::new(
                RefusalCode::InvalidRequest,
                "the sandbox has no charge on the ledger",
            ));
        };
        let added = target.saturating_sub(&current);
        if added.is_zero() {
            return Ok(StepAdmission::NotNeeded);
        }
        self.check_room(&added, &Charge::ZERO, conditions)?;
        self.add_in_flight(InFlight {
            sandbox,
            room: added,
            kind: InFlightKind::Step { target },
        })
        .map(StepAdmission::Admitted)
    }

    /// Sets a row's charge to `target`, which charges the same or less of every resource. What
    /// the row gives up stays charged to `exiting` while that VMM is still exiting, until
    /// [`CapacityLedger::release_exited`]; with no VMM exiting it is released at once.
    pub fn set_row_charge(
        &mut self,
        sandbox: SandboxId,
        target: Charge,
        exiting: Option<BackendId>,
    ) -> Result<()> {
        let current = self.rows.get(&sandbox).copied().context(UnknownRowSnafu {
            sandbox: sandbox.to_string(),
        })?;
        if !target.fits_within(&current) {
            return UnadmittedIncreaseSnafu {
                sandbox: sandbox.to_string(),
            }
            .fail();
        }
        let given_up = current.saturating_sub(&target);
        if let Some(vmm) = exiting {
            self.add_exiting(vmm, &given_up)?;
        }
        self.replace_committed(sandbox, &current, &target)
    }

    /// Releases a row that ended: its charge, or `None` when the row is not charged. Where its
    /// VMM is still exiting, the charge stays under that VMM until it exited. Idempotent.
    pub fn release_row(
        &mut self,
        sandbox: &SandboxId,
        exiting: Option<BackendId>,
    ) -> Result<Option<Charge>> {
        let Some(charge) = self.rows.get(sandbox).copied() else {
            return Ok(None);
        };
        if let Some(vmm) = exiting {
            self.add_exiting(vmm, &charge)?;
        }
        self.rows.remove(sandbox);
        self.committed = self.committed.saturating_sub(&charge);
        let tenant = sandbox.tenant();
        if let Entry::Occupied(mut entry) = self.tenants.entry(tenant) {
            let left = entry.get().saturating_sub(&charge);
            if left.is_zero() {
                entry.remove();
            } else {
                *entry.get_mut() = left;
            }
        }
        Ok(Some(charge))
    }

    /// The release after a VMM exited: what it kept charged, or `None` when it kept nothing.
    /// Idempotent.
    pub fn release_exited(&mut self, vmm: &BackendId) -> Option<Charge> {
        let charge = self.exiting_vmms.remove(vmm)?;
        self.exiting = self.exiting.saturating_sub(&charge);
        Some(charge)
    }

    /// A VMM kept charged to its exit runs its row's guest again: what it kept becomes the room
    /// in flight of the row's step to `target`, with no check of the ceiling, so nothing takes
    /// the room in between. `None`, with nothing changed, when the VMM keeps less than the step
    /// adds.
    pub fn readmit_exiting(
        &mut self,
        vmm: &BackendId,
        sandbox: SandboxId,
        target: Charge,
    ) -> Option<AdmissionId> {
        let kept = self.exiting_vmms.get(vmm).copied()?;
        let current = self.rows.get(&sandbox).copied()?;
        let added = target.saturating_sub(&current);
        if added.is_zero() || !added.fits_within(&kept) {
            return None;
        }
        let admission = self
            .add_in_flight(InFlight {
                sandbox,
                room: added,
                kind: InFlightKind::Step { target },
            })
            .ok()?;
        self.release_exited(vmm);
        Some(admission)
    }

    fn add_exiting(&mut self, vmm: BackendId, charge: &Charge) -> Result<()> {
        if charge.is_zero() {
            return Ok(());
        }
        let total = self.exiting.checked_add(charge).context(OverflowSnafu {
            what: "exiting room",
        })?;
        let kept = self
            .exiting_vmms
            .get(&vmm)
            .copied()
            .unwrap_or(Charge::ZERO)
            .checked_add(charge)
            .context(OverflowSnafu {
                what: "exiting room",
            })?;
        self.exiting = total;
        self.exiting_vmms.insert(vmm, kept);
        Ok(())
    }

    fn add_committed(&mut self, sandbox: SandboxId, charge: &Charge) -> Result<()> {
        let committed = self.committed.checked_add(charge).context(OverflowSnafu {
            what: "committed room",
        })?;
        let tenant = sandbox.tenant();
        let tenant_total =
            self.tenant_charge(&tenant)
                .checked_add(charge)
                .context(OverflowSnafu {
                    what: "tenant's committed room",
                })?;
        self.committed = committed;
        if !tenant_total.is_zero() {
            self.tenants.insert(tenant, tenant_total);
        }
        self.rows.insert(sandbox, *charge);
        Ok(())
    }

    fn replace_committed(
        &mut self,
        sandbox: SandboxId,
        current: &Charge,
        target: &Charge,
    ) -> Result<()> {
        let tenant = sandbox.tenant();
        let committed = self
            .committed
            .saturating_sub(current)
            .checked_add(target)
            .context(OverflowSnafu {
                what: "committed room",
            })?;
        let tenant_total = self
            .tenant_charge(&tenant)
            .saturating_sub(current)
            .checked_add(target)
            .context(OverflowSnafu {
                what: "tenant's committed room",
            })?;
        self.committed = committed;
        if tenant_total.is_zero() {
            self.tenants.remove(&tenant);
        } else {
            self.tenants.insert(tenant, tenant_total);
        }
        self.rows.insert(sandbox, *target);
        Ok(())
    }
}

#[cfg(test)]
#[path = "ledger.test.rs"]
mod tests;
