//! Charges and releases of the capacity ledger in any order never take a total below zero or
//! above the ceiling, every total is the sum of what it holds, a refused decision changes
//! nothing, and every release is idempotent.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{BackendId, BackendKind, NodeTag, OperationId, SandboxId, TenantId, Uuid};
use agentrun_launch::{
    AdmissionId, AdmitConditions, CapacityLedger, Charge, LedgerView, OfferKind, StepAdmission,
};
use proptest::prelude::*;

const SANDBOXES: usize = 6;
const OPERATIONS: usize = 4;
const VMMS: usize = 3;

fn sandbox(index: usize) -> SandboxId {
    // Two tenants, so per-tenant sums are checked across more than one.
    let tenant = TenantId::from_value(1 + (index % 2) as u64).unwrap();
    SandboxId::new(tenant, index as u128 + 1, NodeTag::from_value(9).unwrap())
}

fn operation(index: usize) -> OperationId {
    let mut bytes = [0u8; 16];
    bytes[15] = index as u8 + 1;
    OperationId::from_uuid(Uuid::from_bytes(bytes))
}

fn vmm(index: usize) -> BackendId {
    BackendId::new(BackendKind::CloudHypervisor, 7, index as u64 + 1).unwrap()
}

fn charge() -> impl Strategy<Value = Charge> {
    (0u64..=2, 0u64..=4_000, 0u64..=4_096, 0u64..=8_192, 0u64..=1)
        .prop_map(|(s, v, m, d, n)| Charge::new(s, v, m, d, n))
}

#[derive(Clone, Debug)]
enum Op {
    AdmitStart(usize, Charge, bool),
    Accept(usize, Charge),
    ReleaseAccepted(usize),
    AdmitAccepted(usize, usize, Option<Charge>),
    Commit(usize),
    Abandon(usize),
    ReserveOffer(usize, Charge, bool),
    ReleaseOffer(usize),
    ReleaseAllOffers,
    AcceptOffer(usize),
    AdmitWithHold(usize, usize, Charge),
    AdmitStep(usize, Charge),
    Shrink(usize, u8, Option<usize>),
    ReleaseRow(usize, Option<usize>),
    ReleaseExited(usize),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (0..SANDBOXES, charge(), any::<bool>()).prop_map(|(s, c, f)| Op::AdmitStart(s, c, f)),
        3 => (0usize..16).prop_map(Op::Commit),
        1 => (0usize..16).prop_map(Op::Abandon),
        2 => (0..OPERATIONS, charge(), any::<bool>()).prop_map(|(o, c, h)| Op::ReserveOffer(o, c, h)),
        1 => (0..OPERATIONS).prop_map(Op::ReleaseOffer),
        1 => Just(Op::ReleaseAllOffers),
        2 => (0..OPERATIONS).prop_map(Op::AcceptOffer),
        2 => (0..OPERATIONS, charge()).prop_map(|(o, c)| Op::Accept(o, c)),
        1 => (0..OPERATIONS).prop_map(Op::ReleaseAccepted),
        3 => (0..OPERATIONS, 0..SANDBOXES, proptest::option::of(charge()))
            .prop_map(|(o, s, c)| Op::AdmitAccepted(o, s, c)),
        1 => (0..OPERATIONS, 0..SANDBOXES, charge()).prop_map(|(o, s, c)| Op::AdmitWithHold(o, s, c)),
        2 => (0..SANDBOXES, charge()).prop_map(|(s, c)| Op::AdmitStep(s, c)),
        2 => (0..SANDBOXES, any::<u8>(), proptest::option::of(0..VMMS))
            .prop_map(|(s, k, v)| Op::Shrink(s, k, v)),
        2 => (0..SANDBOXES, proptest::option::of(0..VMMS)).prop_map(|(s, v)| Op::ReleaseRow(s, v)),
        1 => (0..VMMS).prop_map(Op::ReleaseExited),
    ]
}

/// The tenant whose creates `operation` names: the one of the sandboxes of its index's parity.
fn tenant_of(index: usize) -> TenantId {
    sandbox(index).tenant()
}

fn sum(charges: impl IntoIterator<Item = Charge>) -> Charge {
    charges.into_iter().fold(Charge::ZERO, |total, charge| {
        total.checked_add(&charge).unwrap()
    })
}

/// Every total is the sum of what it holds, the tenants' sums are the room held, and all of
/// them fit the ceiling.
fn check(ledger: &CapacityLedger, admissions: &[AdmissionId]) {
    let view = ledger.view();
    let rows = (0..SANDBOXES).filter_map(|i| ledger.row_charge(&sandbox(i)));
    assert_eq!(view.committed, sum(rows));
    let tenants = ledger.tenants().map(|(tenant, held)| {
        assert!(!held.is_zero(), "{tenant} is kept and holds nothing");
        *held
    });
    assert_eq!(Some(sum(tenants)), view.held());
    for tenant in [tenant_of(0), tenant_of(1)] {
        // At least its rows and its accepted creates.
        let rows = (0..SANDBOXES)
            .filter(|i| tenant_of(*i) == tenant)
            .filter_map(|i| ledger.row_charge(&sandbox(i)));
        let accepted = (0..OPERATIONS)
            .filter(|i| tenant_of(*i) == tenant)
            .filter_map(|i| ledger.accepted(&operation(i)));
        assert!(sum(rows.chain(accepted)).fits_within(&ledger.tenant_charge(&tenant)));
    }
    let accepted = (0..OPERATIONS).filter_map(|i| ledger.accepted(&operation(i)));
    assert_eq!(view.accepted, sum(accepted));
    let offers = (0..OPERATIONS).filter_map(|i| ledger.offer(&operation(i)).map(|(c, _)| c));
    assert_eq!(view.offered, sum(offers));
    let in_flight = admissions.iter().filter_map(|id| ledger.in_flight(*id));
    assert_eq!(view.admitting, sum(in_flight));
    let exiting = (0..VMMS).filter_map(|i| ledger.exiting(&vmm(i)));
    assert_eq!(view.exiting, sum(exiting));
    let used = view.used().expect("the totals do not overflow");
    assert!(
        used.fits_within(&view.ceiling),
        "{used:?} exceeds {:?}",
        view.ceiling
    );
    assert!(view.held_and_offered_fit());
}

fn shrink(current: Charge, key: u8) -> Charge {
    // Keep each quantity or cut it, by the bits of `key`.
    let mut out = current;
    for (bit, resource) in agentrun_launch::Resource::ALL.into_iter().enumerate() {
        if key & (1 << bit) != 0 {
            out = out.with(resource, current.get(resource) / 2);
        }
    }
    out
}

fn run(ops: Vec<Op>) {
    let ceiling = Charge::new(4, 8_000, 8_192, 16_384, 2);
    let mut ledger = CapacityLedger::new(ceiling);
    let mut admissions: Vec<AdmissionId> = Vec::new();
    let conditions = |fenced: bool| AdmitConditions {
        fence_closed: fenced,
        data_full: false,
    };
    for op in ops {
        let before: LedgerView = ledger.view();
        match op {
            Op::AdmitStart(s, c, fenced) => {
                // A start of a charged row is the store's replay: it never reaches the ledger.
                if ledger.row_charge(&sandbox(s)).is_some() {
                    continue;
                }
                match ledger.admit_start(sandbox(s), c, conditions(fenced)) {
                    Ok(id) => admissions.push(id),
                    Err(_) => assert_eq!(ledger.view(), before),
                }
            }
            Op::Commit(i) => {
                if let Some(id) = admissions.get(i).copied()
                    && ledger.commit(id).is_err()
                {
                    assert_eq!(ledger.view(), before);
                    // The store gives the room back.
                    ledger.abandon(id);
                }
            }
            Op::Abandon(i) => {
                if let Some(id) = admissions.get(i).copied() {
                    let first = ledger.abandon(id);
                    let after = ledger.view();
                    assert_eq!(ledger.abandon(id), None);
                    assert_eq!(ledger.view(), after);
                    if first.is_none() {
                        assert_eq!(after, before);
                    }
                }
            }
            Op::ReserveOffer(o, c, hold) => {
                let kind = if hold {
                    OfferKind::InboundHold
                } else {
                    OfferKind::Ready
                };
                if ledger
                    .reserve_offer(operation(o), c, kind, conditions(false))
                    .is_err()
                {
                    assert_eq!(ledger.view(), before);
                }
            }
            Op::ReleaseOffer(o) => {
                ledger.release_offer(&operation(o));
                let after = ledger.view();
                assert_eq!(ledger.release_offer(&operation(o)), None);
                assert_eq!(ledger.view(), after);
            }
            Op::ReleaseAllOffers => {
                ledger.release_all_offers();
                assert_eq!(ledger.release_all_offers(), Charge::ZERO);
            }
            Op::AcceptOffer(o) => match ledger.accept_offer(operation(o), tenant_of(o)) {
                Ok(room) => {
                    assert_eq!(ledger.offer(&operation(o)), None);
                    assert_eq!(ledger.accepted(&operation(o)), Some(room));
                    assert_eq!(ledger.view().used(), before.used());
                }
                Err(_) => assert_eq!(ledger.view(), before),
            },
            Op::Accept(o, c) => {
                let accepted = ledger.accept(operation(o), tenant_of(o), c, conditions(false));
                if accepted.is_err() {
                    assert_eq!(ledger.view(), before);
                }
            }
            Op::ReleaseAccepted(o) => {
                ledger.release_accepted(&operation(o));
                let after = ledger.view();
                assert_eq!(ledger.release_accepted(&operation(o)), None);
                assert_eq!(ledger.view(), after);
            }
            Op::AdmitAccepted(o, s, c) => {
                // The sandbox of a create is one of the create's tenant.
                if ledger.row_charge(&sandbox(s)).is_some() || tenant_of(s) != tenant_of(o) {
                    continue;
                }
                let room = ledger.accepted(&operation(o));
                let charge = c.or(room).unwrap_or(Charge::ZERO);
                match ledger.admit_accepted(&operation(o), sandbox(s), charge) {
                    Ok(id) => admissions.push(id),
                    Err(_) => {
                        assert_eq!(ledger.view(), before);
                        // The room accepted always serves the create it was accepted for.
                        assert!(room.is_none_or(|room| !charge.fits_within(&room)));
                    }
                }
            }
            Op::AdmitWithHold(o, s, c) => {
                if ledger.row_charge(&sandbox(s)).is_some() {
                    continue;
                }
                match ledger.admit_with_hold(operation(o), sandbox(s), c, conditions(false)) {
                    Ok(id) => admissions.push(id),
                    Err(_) => assert_eq!(ledger.view(), before),
                }
            }
            Op::AdmitStep(s, target) => {
                match ledger.admit_step(sandbox(s), target, conditions(false)) {
                    Ok(StepAdmission::Admitted(id)) => admissions.push(id),
                    Ok(StepAdmission::NotNeeded) => {
                        assert_eq!(ledger.view(), before);
                        ledger.set_row_charge(sandbox(s), target, None).unwrap();
                    }
                    Err(_) => assert_eq!(ledger.view(), before),
                }
            }
            Op::Shrink(s, key, exiting) => {
                if let Some(current) = ledger.row_charge(&sandbox(s)) {
                    let target = shrink(current, key);
                    ledger
                        .set_row_charge(sandbox(s), target, exiting.map(vmm))
                        .unwrap();
                    assert_eq!(ledger.row_charge(&sandbox(s)), Some(target));
                }
            }
            Op::ReleaseRow(s, exiting) => {
                ledger.release_row(&sandbox(s), exiting.map(vmm)).unwrap();
                let after = ledger.view();
                assert_eq!(
                    ledger.release_row(&sandbox(s), exiting.map(vmm)).unwrap(),
                    None
                );
                assert_eq!(ledger.view(), after);
                assert_eq!(ledger.row_charge(&sandbox(s)), None);
            }
            Op::ReleaseExited(v) => {
                ledger.release_exited(&vmm(v));
                let after = ledger.view();
                assert_eq!(ledger.release_exited(&vmm(v)), None);
                assert_eq!(ledger.view(), after);
            }
        }
        check(&ledger, &admissions);
    }

    // Releasing everything, in any order, comes back to an empty ledger.
    for id in &admissions {
        ledger.abandon(*id);
    }
    ledger.release_all_offers();
    for i in 0..OPERATIONS {
        ledger.release_accepted(&operation(i));
    }
    for i in 0..SANDBOXES {
        ledger
            .release_row(&sandbox(i), Some(vmm(i % VMMS)))
            .unwrap();
    }
    for i in 0..VMMS {
        ledger.release_exited(&vmm(i));
    }
    let view = ledger.view();
    assert_eq!(view.used(), Some(Charge::ZERO));
    assert_eq!((view.rows, view.offers, view.in_flight), (0, 0, 0));
    assert_eq!(view.accepts, 0);
    assert_eq!(ledger.tenants().count(), 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn charges_and_releases_in_any_order_keep_every_total_exact_and_bounded(
        ops in proptest::collection::vec(op(), 1..80)
    ) {
        run(ops);
    }
}

#[test]
fn a_fixed_sequence_of_every_kind_of_change() {
    run(vec![
        Op::AdmitStart(0, Charge::new(1, 2_000, 2_000, 4_000, 1), false),
        Op::Commit(0),
        Op::ReserveOffer(0, Charge::new(1, 2_000, 2_000, 4_000, 1), false),
        Op::ReserveOffer(1, Charge::new(1, 1_000, 1_000, 1_000, 0), true),
        Op::AcceptOffer(0),
        Op::AdmitAccepted(0, 4, None),
        Op::AdmitWithHold(1, 2, Charge::new(1, 1_000, 1_500, 1_000, 0)),
        Op::Commit(1),
        Op::Commit(2),
        Op::AdmitStep(0, Charge::new(0, 0, 0, 4_000, 0)),
        Op::Shrink(1, 0xff, Some(0)),
        Op::ReleaseRow(2, Some(1)),
        Op::AdmitStep(0, Charge::new(1, 2_000, 2_000, 4_000, 1)),
        Op::Commit(3),
        Op::ReleaseExited(0),
        Op::ReleaseExited(1),
        Op::ReleaseAllOffers,
    ]);
}
