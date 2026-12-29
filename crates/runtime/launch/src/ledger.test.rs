use agentrun_identity::{BackendKind, NodeTag, Uuid};

use super::*;
use crate::charge::Resource;
use crate::error::LaunchError;

fn tenant(n: u64) -> TenantId {
    TenantId::from_value(n).unwrap()
}

fn sandbox(tenant_n: u64, n: u128) -> SandboxId {
    SandboxId::new(tenant(tenant_n), n, NodeTag::from_value(7).unwrap())
}

fn operation(n: u8) -> OperationId {
    let mut bytes = [0u8; 16];
    bytes[15] = n;
    OperationId::from_uuid(Uuid::from_bytes(bytes))
}

fn vmm(n: u64) -> BackendId {
    BackendId::new(BackendKind::Firecracker, 1, n).unwrap()
}

fn guest() -> Charge {
    Charge::new(1, 2_000, 2_872, 4_096, 1)
}

fn ceiling_of(n: u64) -> Charge {
    Charge::new(n, 2_000 * n, 2_872 * n, 4_096 * n, n)
}

#[test]
fn a_start_takes_room_in_flight_then_commits_it_as_the_rows_charge() {
    let mut ledger = CapacityLedger::new(ceiling_of(2));
    let a = sandbox(1, 1);
    let admission = ledger
        .admit_start(a, guest(), AdmitConditions::OPEN)
        .unwrap();
    let view = ledger.view();
    assert_eq!(view.admitting, guest());
    assert_eq!(view.committed, Charge::ZERO);
    assert_eq!(ledger.in_flight(admission), Some(guest()));

    ledger.commit(admission).unwrap();
    let view = ledger.view();
    assert_eq!(view.admitting, Charge::ZERO);
    assert_eq!(view.committed, guest());
    assert_eq!(ledger.row_charge(&a), Some(guest()));
    assert_eq!(ledger.tenant_charge(&tenant(1)), guest());
    assert_eq!(ledger.in_flight(admission), None);
    assert!(matches!(
        ledger.commit(admission),
        Err(LaunchError::UnknownAdmission { .. })
    ));
}

#[test]
fn a_start_fits_exactly_at_the_ceiling_and_one_more_is_refused_with_its_shortfall() {
    let mut ledger = CapacityLedger::new(ceiling_of(2));
    for n in 0..2 {
        let id = ledger
            .admit_start(sandbox(1, n), guest(), AdmitConditions::OPEN)
            .unwrap();
        ledger.commit(id).unwrap();
    }
    assert_eq!(ledger.view().free(), Charge::ZERO);
    assert!(ledger.view().any_ceiling_reached());
    assert!(!ledger.view().any_ceiling_reached_beside(&guest()));
    let refusal = ledger
        .admit_start(sandbox(1, 3), guest(), AdmitConditions::OPEN)
        .unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::CapacityUnavailable);
    assert_eq!(
        refusal.detail(),
        "LEDGER_SHORT: sandboxes short: asked 1, left 0"
    );
    assert_eq!(ledger.view().in_flight, 0);
}

#[test]
fn the_shortfall_names_the_resource_that_is_short() {
    let ceiling = Charge::new(10, 10_000, 3_000, 100_000, 10);
    let mut ledger = CapacityLedger::new(ceiling);
    ledger
        .admit_start(sandbox(1, 1), guest(), AdmitConditions::OPEN)
        .unwrap();
    let refusal = ledger
        .admit_start(sandbox(1, 2), guest(), AdmitConditions::OPEN)
        .unwrap_err();
    assert_eq!(
        refusal.detail(),
        "LEDGER_SHORT: memory short: asked 2872 MiB, left 128 MiB"
    );
}

#[test]
fn a_closed_fence_and_a_full_data_filesystem_refuse_before_room() {
    let mut ledger = CapacityLedger::new(ceiling_of(4));
    let fenced = AdmitConditions {
        fence_closed: true,
        data_full: true,
    };
    let refusal = ledger
        .admit_start(sandbox(1, 1), guest(), fenced)
        .unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::NodeDraining);
    let full = AdmitConditions {
        fence_closed: false,
        data_full: true,
    };
    let refusal = ledger
        .admit_start(sandbox(1, 1), guest(), full)
        .unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::CapacityUnavailable);
    assert!(refusal.detail().starts_with("DATA_FULL"));
    let refusal = ledger
        .reserve_offer(operation(1), guest(), OfferKind::Ready, fenced)
        .unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::NodeDraining);
    assert_eq!(ledger.view(), CapacityLedger::new(ceiling_of(4)).view());
}

#[test]
fn every_kind_of_room_counts_against_every_decision() {
    let mut ledger = CapacityLedger::new(ceiling_of(4));
    // One committed and exiting after a kill, one offered, one in flight.
    let a = sandbox(1, 1);
    let id = ledger
        .admit_start(a, guest(), AdmitConditions::OPEN)
        .unwrap();
    ledger.commit(id).unwrap();
    ledger.release_row(&a, Some(vmm(1))).unwrap();
    ledger
        .reserve_offer(
            operation(1),
            guest(),
            OfferKind::Ready,
            AdmitConditions::OPEN,
        )
        .unwrap();
    ledger
        .admit_start(sandbox(1, 2), guest(), AdmitConditions::OPEN)
        .unwrap();
    let committed = ledger
        .admit_start(sandbox(1, 3), guest(), AdmitConditions::OPEN)
        .unwrap();
    ledger.commit(committed).unwrap();
    let view = ledger.view();
    assert_eq!(view.exiting, guest());
    assert_eq!(view.offered, guest());
    assert_eq!(view.admitting, guest());
    assert_eq!(view.committed, guest());
    assert!(
        ledger
            .admit_start(sandbox(1, 4), guest(), AdmitConditions::OPEN)
            .is_err()
    );
    // The exiting VMM's release gives its room back.
    assert_eq!(ledger.release_exited(&vmm(1)), Some(guest()));
    assert_eq!(ledger.release_exited(&vmm(1)), None);
    assert!(
        ledger
            .admit_start(sandbox(1, 4), guest(), AdmitConditions::OPEN)
            .is_ok()
    );
}

#[test]
fn abandoning_a_start_gives_its_room_back_once() {
    let mut ledger = CapacityLedger::new(ceiling_of(1));
    let id = ledger
        .admit_start(sandbox(1, 1), guest(), AdmitConditions::OPEN)
        .unwrap();
    assert_eq!(ledger.abandon(id), Some(guest()));
    assert_eq!(ledger.abandon(id), None);
    assert_eq!(ledger.view().admitting, Charge::ZERO);
    assert!(
        ledger
            .admit_start(sandbox(1, 2), guest(), AdmitConditions::OPEN)
            .is_ok()
    );
}

fn offered(ledger: &mut CapacityLedger, n: u8, kind: OfferKind) {
    ledger
        .reserve_offer(operation(n), guest(), kind, AdmitConditions::OPEN)
        .unwrap();
}

#[test]
fn an_offer_holds_its_room_until_redeemed_and_is_never_refused_for_it() {
    let mut ledger = CapacityLedger::new(ceiling_of(1));
    offered(&mut ledger, 1, OfferKind::Ready);
    // No other decision spends the offered room, and no tenant holds it.
    assert!(
        ledger
            .admit_start(sandbox(1, 9), guest(), AdmitConditions::OPEN)
            .is_err()
    );
    assert_eq!(ledger.tenant_charge(&tenant(1)), Charge::ZERO);
    assert_eq!(ledger.accept_offer(operation(1), tenant(1)), Ok(guest()));
    let view = ledger.view();
    assert_eq!((view.offered, view.accepted), (Charge::ZERO, guest()));
    assert_eq!((view.offers, view.accepts), (0, 1));
    assert_eq!(ledger.offer(&operation(1)), None);
    assert_eq!(ledger.tenant_charge(&tenant(1)), guest());
    // A release that races the redeem finds no offer.
    assert_eq!(ledger.release_offer(&operation(1)), None);
    let id = ledger
        .admit_accepted(&operation(1), sandbox(1, 1), guest())
        .unwrap();
    let view = ledger.view();
    assert_eq!((view.accepted, view.admitting), (Charge::ZERO, guest()));
    ledger.commit(id).unwrap();
    assert_eq!(ledger.view().committed, guest());
    assert_eq!(ledger.tenant_charge(&tenant(1)), guest());
}

#[test]
fn only_a_live_ready_offer_is_redeemed_and_only_once() {
    let mut ledger = CapacityLedger::new(ceiling_of(3));
    let missing = ledger.accept_offer(operation(1), tenant(1)).unwrap_err();
    assert_eq!(missing.code(), RefusalCode::OfferInvalidOrExpired);
    offered(&mut ledger, 2, OfferKind::InboundHold);
    let hold = ledger.accept_offer(operation(2), tenant(1)).unwrap_err();
    assert_eq!(hold.code(), RefusalCode::OfferInvalidOrExpired);
    assert_eq!(
        ledger.offer(&operation(2)),
        Some((guest(), OfferKind::InboundHold))
    );
    offered(&mut ledger, 1, OfferKind::Ready);
    ledger.accept_offer(operation(1), tenant(1)).unwrap();
    offered(&mut ledger, 1, OfferKind::Ready);
    let before = ledger.view();
    let twice = ledger.accept_offer(operation(1), tenant(1)).unwrap_err();
    assert_eq!(twice.code(), RefusalCode::DuplicateConflict);
    assert_eq!(ledger.view(), before);
}

#[test]
fn an_accepted_create_holds_its_room_for_its_tenant_until_its_row_or_its_end() {
    let mut ledger = CapacityLedger::new(ceiling_of(1));
    ledger
        .accept(operation(1), tenant(1), guest(), AdmitConditions::OPEN)
        .unwrap();
    assert_eq!(ledger.view().held(), Some(guest()));
    assert_eq!(ledger.tenant_charge(&tenant(1)), guest());
    // The room is promised: nothing else is accepted, offered or started in it.
    let refusal = ledger
        .accept(operation(2), tenant(2), guest(), AdmitConditions::OPEN)
        .unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::CapacityUnavailable);
    let twice = ledger
        .accept(operation(1), tenant(1), guest(), AdmitConditions::OPEN)
        .unwrap_err();
    assert_eq!(twice.code(), RefusalCode::DuplicateConflict);
    assert_eq!(ledger.release_accepted(&operation(1)), Some(guest()));
    assert_eq!(ledger.release_accepted(&operation(1)), None);
    assert_eq!(ledger.view().used(), Some(Charge::ZERO));
    assert_eq!(ledger.tenants().count(), 0);
    let refusal = ledger
        .admit_accepted(&operation(1), sandbox(1, 1), guest())
        .unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::OfferInvalidOrExpired);
}

#[test]
fn a_start_charged_more_than_was_accepted_is_checked_for_the_rest() {
    let mut ledger = CapacityLedger::new(ceiling_of(2).with(Resource::Disk, 10_000));
    let more = guest().with(Resource::Disk, 6_000);
    ledger
        .accept(operation(1), tenant(1), guest(), AdmitConditions::OPEN)
        .unwrap();
    let id = ledger
        .admit_start(sandbox(1, 9), guest(), AdmitConditions::OPEN)
        .unwrap();
    // 1,808 MiB of disk are left beside the two: the rest of the start's disk is not there.
    let before = ledger.view();
    let refusal = ledger
        .admit_accepted(&operation(1), sandbox(1, 1), more)
        .unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::CapacityUnavailable);
    assert_eq!(ledger.view(), before);
    ledger.abandon(id);
    ledger
        .admit_accepted(&operation(1), sandbox(1, 1), more)
        .unwrap();
    assert_eq!(ledger.tenant_charge(&tenant(1)), more);
    // One charged less gives the difference back at once.
    let less = guest().with(Resource::Disk, 1_000);
    let mut ledger = CapacityLedger::new(ceiling_of(1));
    ledger
        .accept(operation(1), tenant(1), guest(), AdmitConditions::OPEN)
        .unwrap();
    ledger
        .admit_accepted(&operation(1), sandbox(1, 1), less)
        .unwrap();
    assert_eq!(ledger.view().used(), Some(less));
}

#[test]
fn one_live_offer_an_operation() {
    let mut ledger = CapacityLedger::new(ceiling_of(4));
    ledger
        .reserve_offer(
            operation(1),
            guest(),
            OfferKind::Ready,
            AdmitConditions::OPEN,
        )
        .unwrap();
    // Asking again with the same room answers the live one.
    ledger
        .reserve_offer(
            operation(1),
            guest(),
            OfferKind::Ready,
            AdmitConditions::OPEN,
        )
        .unwrap();
    assert_eq!(ledger.view().offered, guest());
    assert_eq!(ledger.view().offers, 1);
    let refusal = ledger
        .reserve_offer(
            operation(1),
            guest().with(Resource::Vcpu, 1),
            OfferKind::Ready,
            AdmitConditions::OPEN,
        )
        .unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::DuplicateConflict);
    assert_eq!(ledger.release_offer(&operation(1)), Some(guest()));
    assert_eq!(ledger.release_offer(&operation(1)), None);
    assert_eq!(ledger.view().offered, Charge::ZERO);
}

#[test]
fn a_drain_gives_back_every_offer_and_hold() {
    let mut ledger = CapacityLedger::new(ceiling_of(4));
    ledger
        .reserve_offer(
            operation(1),
            guest(),
            OfferKind::Ready,
            AdmitConditions::OPEN,
        )
        .unwrap();
    ledger
        .reserve_offer(
            operation(2),
            guest(),
            OfferKind::InboundHold,
            AdmitConditions::OPEN,
        )
        .unwrap();
    let released = ledger.release_all_offers();
    assert_eq!(released, guest().checked_add(&guest()).unwrap());
    assert_eq!(ledger.view().offered, Charge::ZERO);
    assert_eq!(ledger.view().offers, 0);
}

#[test]
fn a_restore_under_its_hold_spends_the_holds_room() {
    let mut ledger = CapacityLedger::new(ceiling_of(1));
    ledger
        .reserve_offer(
            operation(1),
            guest(),
            OfferKind::InboundHold,
            AdmitConditions::OPEN,
        )
        .unwrap();
    // The node is full with the hold: a plain start is refused, the restore under the hold is
    // not.
    assert!(
        ledger
            .admit_start(sandbox(1, 9), guest(), AdmitConditions::OPEN)
            .is_err()
    );
    let id = ledger
        .admit_with_hold(operation(1), sandbox(1, 1), guest(), AdmitConditions::OPEN)
        .unwrap();
    assert_eq!(ledger.offer(&operation(1)), None);
    assert_eq!(ledger.view().offered, Charge::ZERO);
    assert_eq!(ledger.view().admitting, guest());
    ledger.commit(id).unwrap();
}

#[test]
fn a_refused_restore_under_its_hold_leaves_the_hold() {
    let mut ledger = CapacityLedger::new(ceiling_of(2));
    let small = Charge::new(1, 1_000, 1_000, 1_000, 1);
    ledger
        .reserve_offer(
            operation(1),
            small,
            OfferKind::InboundHold,
            AdmitConditions::OPEN,
        )
        .unwrap();
    let id = ledger
        .admit_start(sandbox(1, 5), guest(), AdmitConditions::OPEN)
        .unwrap();
    ledger.commit(id).unwrap();
    // The restore asks more than the hold and the free room together.
    let large = Charge::new(1, 4_000, 4_000, 4_000, 1);
    let before = ledger.view();
    let refusal = ledger
        .admit_with_hold(operation(1), sandbox(1, 1), large, AdmitConditions::OPEN)
        .unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::CapacityUnavailable);
    assert_eq!(ledger.view(), before);
    assert_eq!(
        ledger.offer(&operation(1)),
        Some((small, OfferKind::InboundHold))
    );
}

#[test]
fn a_restore_whose_hold_has_gone_is_checked_as_any_start() {
    let mut ledger = CapacityLedger::new(ceiling_of(1));
    let id = ledger
        .admit_with_hold(operation(1), sandbox(1, 1), guest(), AdmitConditions::OPEN)
        .unwrap();
    ledger.commit(id).unwrap();
    assert!(
        ledger
            .admit_with_hold(operation(2), sandbox(1, 2), guest(), AdmitConditions::OPEN)
            .is_err()
    );
    // A ready offer under the same operation is not a hold: it is not freed.
    ledger.release_row(&sandbox(1, 1), None).unwrap();
    ledger
        .reserve_offer(
            operation(3),
            guest(),
            OfferKind::Ready,
            AdmitConditions::OPEN,
        )
        .unwrap();
    assert!(
        ledger
            .admit_with_hold(operation(3), sandbox(1, 3), guest(), AdmitConditions::OPEN)
            .is_err()
    );
    assert_eq!(
        ledger.offer(&operation(3)),
        Some((guest(), OfferKind::Ready))
    );
}

#[test]
fn a_pause_keeps_what_its_row_gave_up_charged_until_its_vmm_exited() {
    let mut ledger = CapacityLedger::new(ceiling_of(1));
    let a = sandbox(1, 1);
    let id = ledger
        .admit_start(a, guest(), AdmitConditions::OPEN)
        .unwrap();
    ledger.commit(id).unwrap();
    let paused = Charge::new(0, 0, 0, 4_096, 0);
    assert_eq!(
        ledger.admit_step(a, paused, AdmitConditions::OPEN).unwrap(),
        StepAdmission::NotNeeded
    );
    ledger.set_row_charge(a, paused, Some(vmm(1))).unwrap();
    let view = ledger.view();
    assert_eq!(view.committed, paused);
    assert_eq!(view.exiting, guest().saturating_sub(&paused));
    assert_eq!(ledger.tenant_charge(&tenant(1)), guest());
    // Placement offers nothing the launch would refuse: the room is still taken.
    assert!(
        ledger
            .admit_start(
                sandbox(1, 2),
                Charge::new(1, 1, 1, 0, 1),
                AdmitConditions::OPEN
            )
            .is_err()
    );
    ledger.release_exited(&vmm(1)).unwrap();
    assert_eq!(ledger.view().exiting, Charge::ZERO);
    assert_eq!(ledger.tenant_charge(&tenant(1)), paused);
}

#[test]
fn a_resume_is_admitted_for_what_it_adds() {
    let mut ledger = CapacityLedger::new(ceiling_of(1));
    let a = sandbox(1, 1);
    let paused = Charge::new(0, 0, 0, 4_096, 0);
    let mut ledger_with_row = CapacityLedger::rebuild(ceiling_of(1), [(a, paused)]).unwrap();
    let step = ledger_with_row
        .admit_step(a, guest(), AdmitConditions::OPEN)
        .unwrap();
    let StepAdmission::Admitted(id) = step else {
        panic!("a resume charges more");
    };
    assert_eq!(
        ledger_with_row.in_flight(id),
        Some(guest().saturating_sub(&paused))
    );
    ledger_with_row.commit(id).unwrap();
    assert_eq!(ledger_with_row.row_charge(&a), Some(guest()));
    assert_eq!(ledger_with_row.view().committed, guest());
    assert_eq!(ledger_with_row.view().admitting, Charge::ZERO);

    // A step of a row the ledger does not hold is refused.
    let refusal = ledger
        .admit_step(a, guest(), AdmitConditions::OPEN)
        .unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::InvalidRequest);
}

#[test]
fn a_step_that_adds_more_than_is_left_is_refused_and_changes_nothing() {
    let a = sandbox(1, 1);
    let ceiling = Charge::new(1, 2_000, 3_000, 4_096, 1);
    let mut ledger = CapacityLedger::rebuild(ceiling, [(a, guest())]).unwrap();
    let grown = guest().with(Resource::Memory, 3_001);
    let before = ledger.view();
    let refusal = ledger
        .admit_step(a, grown, AdmitConditions::OPEN)
        .unwrap_err();
    assert_eq!(
        refusal.detail(),
        "LEDGER_SHORT: memory short: asked 129 MiB, left 128 MiB"
    );
    assert_eq!(ledger.view(), before);
    let fits = guest().with(Resource::Memory, 3_000);
    let StepAdmission::Admitted(id) = ledger.admit_step(a, fits, AdmitConditions::OPEN).unwrap()
    else {
        panic!("a grow charges more");
    };
    ledger.commit(id).unwrap();
    assert_eq!(ledger.row_charge(&a), Some(fits));
}

#[test]
fn a_mixed_step_releases_what_it_gives_up_at_its_commit() {
    let a = sandbox(1, 1);
    let mut ledger = CapacityLedger::rebuild(ceiling_of(2), [(a, guest())]).unwrap();
    let target = Charge::new(1, 4_000, 1_000, 4_096, 1);
    let StepAdmission::Admitted(id) = ledger.admit_step(a, target, AdmitConditions::OPEN).unwrap()
    else {
        panic!("the step adds vCPU");
    };
    assert_eq!(ledger.in_flight(id), Some(Charge::new(0, 2_000, 0, 0, 0)));
    ledger.commit(id).unwrap();
    assert_eq!(ledger.view().committed, target);
    assert_eq!(ledger.view().admitting, Charge::ZERO);
}

#[test]
fn a_step_commit_refuses_a_row_that_changed_under_it() {
    let a = sandbox(1, 1);
    let mut ledger = CapacityLedger::rebuild(ceiling_of(2), [(a, guest())]).unwrap();
    let grown = guest().with(Resource::Memory, 3_000);
    let StepAdmission::Admitted(id) = ledger.admit_step(a, grown, AdmitConditions::OPEN).unwrap()
    else {
        panic!("a grow charges more");
    };
    ledger
        .set_row_charge(a, Charge::new(0, 0, 0, 4_096, 0), None)
        .unwrap();
    assert!(matches!(
        ledger.commit(id),
        Err(LaunchError::UnadmittedIncrease { .. })
    ));
    assert_eq!(ledger.abandon(id), Some(Charge::new(0, 0, 128, 0, 0)));
}

#[test]
fn set_row_charge_never_increases() {
    let a = sandbox(1, 1);
    let mut ledger = CapacityLedger::rebuild(ceiling_of(2), [(a, guest())]).unwrap();
    assert!(matches!(
        ledger.set_row_charge(a, guest().with(Resource::Disk, 5_000), None),
        Err(LaunchError::UnadmittedIncrease { .. })
    ));
    assert!(matches!(
        ledger.set_row_charge(sandbox(1, 2), Charge::ZERO, None),
        Err(LaunchError::UnknownRow { .. })
    ));
    // The same charge is a no-op, and nothing is kept for an exiting VMM.
    ledger.set_row_charge(a, guest(), Some(vmm(1))).unwrap();
    assert_eq!(ledger.exiting(&vmm(1)), None);
}

#[test]
fn releasing_a_row_is_idempotent_and_keeps_per_tenant_sums() {
    let a = sandbox(1, 1);
    let b = sandbox(1, 2);
    let c = sandbox(2, 1);
    let mut ledger =
        CapacityLedger::rebuild(ceiling_of(4), [(a, guest()), (b, guest()), (c, guest())]).unwrap();
    assert_eq!(
        ledger.tenant_charge(&tenant(1)),
        guest().checked_add(&guest()).unwrap()
    );
    assert_eq!(ledger.tenants().count(), 2);
    assert_eq!(ledger.release_row(&a, None).unwrap(), Some(guest()));
    assert_eq!(ledger.release_row(&a, None).unwrap(), None);
    assert_eq!(ledger.tenant_charge(&tenant(1)), guest());
    ledger.release_row(&b, Some(vmm(2))).unwrap();
    // The tenant holds what its VMM keeps until that has exited.
    assert_eq!(ledger.tenant_charge(&tenant(1)), guest());
    assert_eq!(ledger.exiting(&vmm(2)), Some(guest()));
    // A second kill of the same VMM's rows adds to what it keeps.
    ledger.release_row(&c, Some(vmm(2))).unwrap();
    assert_eq!(
        ledger.exiting(&vmm(2)),
        Some(guest().checked_add(&guest()).unwrap())
    );
    assert_eq!(ledger.view().committed, Charge::ZERO);
    assert_eq!(ledger.tenants().count(), 2);
    ledger.release_exited(&vmm(2)).unwrap();
    assert_eq!(ledger.tenants().count(), 0);
}

#[test]
fn a_rebuild_refuses_a_row_twice_and_may_exceed_a_shrunk_ceiling() {
    let a = sandbox(1, 1);
    assert!(matches!(
        CapacityLedger::rebuild(ceiling_of(4), [(a, guest()), (a, guest())]),
        Err(LaunchError::DuplicateRow { .. })
    ));
    let ledger =
        CapacityLedger::rebuild(ceiling_of(1), [(a, guest()), (sandbox(1, 2), guest())]).unwrap();
    let view = ledger.view();
    assert!(!view.held_and_offered_fit());
    assert_eq!(view.free(), Charge::ZERO);
    assert!(view.any_ceiling_reached());
}

#[test]
fn a_commit_of_a_start_for_a_charged_row_is_refused() {
    let a = sandbox(1, 1);
    let mut ledger = CapacityLedger::rebuild(ceiling_of(4), [(a, guest())]).unwrap();
    let id = ledger
        .admit_start(a, guest(), AdmitConditions::OPEN)
        .unwrap();
    assert!(matches!(
        ledger.commit(id),
        Err(LaunchError::DuplicateRow { .. })
    ));
    assert_eq!(ledger.abandon(id), Some(guest()));
}

#[test]
fn a_plane_that_is_off_is_not_a_reached_ceiling() {
    let ceiling = Charge::new(2, 4_000, 6_000, 9_000, 0);
    let mut ledger = CapacityLedger::new(ceiling);
    assert!(!ledger.view().any_ceiling_reached());
    let no_slot = guest().with(Resource::NetworkSlots, 0);
    let id = ledger
        .admit_start(sandbox(1, 1), no_slot, AdmitConditions::OPEN)
        .unwrap();
    ledger.commit(id).unwrap();
    assert!(!ledger.view().any_ceiling_reached());
    // A start that holds a slot is refused for it.
    let refusal = ledger
        .admit_start(sandbox(1, 2), guest(), AdmitConditions::OPEN)
        .unwrap_err();
    assert!(
        refusal.detail().contains("network slots short"),
        "{refusal}"
    );
}

#[test]
fn a_vmm_that_runs_its_guest_again_gives_its_row_the_room_it_kept() {
    let mut ledger = CapacityLedger::new(ceiling_of(1));
    let a = sandbox(1, 1);
    let id = ledger
        .admit_start(a, guest(), AdmitConditions::OPEN)
        .unwrap();
    ledger.commit(id).unwrap();
    let paused = Charge::new(0, 0, 0, 4_096, 0);
    ledger.set_row_charge(a, paused, Some(vmm(1))).unwrap();
    assert!(ledger.readmit_exiting(&vmm(2), a, guest()).is_none());
    assert!(ledger.readmit_exiting(&vmm(1), a, paused).is_none());
    let more = guest().checked_add(&guest()).unwrap();
    assert!(ledger.readmit_exiting(&vmm(1), a, more).is_none());
    assert_eq!(
        ledger.view().exiting,
        guest().saturating_sub(&paused),
        "a refusal changes nothing"
    );
    let admission = ledger.readmit_exiting(&vmm(1), a, guest()).unwrap();
    // The room is held throughout: no start fits beside it.
    let one = Charge::new(1, 1, 1, 0, 1);
    assert!(
        ledger
            .admit_start(sandbox(1, 2), one, AdmitConditions::OPEN)
            .is_err()
    );
    ledger.commit(admission).unwrap();
    let view = ledger.view();
    assert_eq!(view.committed, guest());
    assert_eq!((view.exiting, view.admitting), (Charge::ZERO, Charge::ZERO));
}

#[test]
fn what_an_ended_sandbox_left_on_the_disk_is_not_sold_again() {
    let mut ledger = CapacityLedger::new(ceiling_of(2));
    let disk = |mib| Charge::new(0, 0, 0, mib, 0);
    let ended = sandbox(1, 1);
    ledger.set_left(ended, disk(4_096)).unwrap();
    assert_eq!(ledger.view().left, disk(4_096));
    assert_eq!(ledger.tenant_charge(&tenant(1)), disk(4_096));
    // One more guest has the other half of the disk, and a second one has none.
    let admission = ledger
        .admit_start(sandbox(2, 2), guest(), AdmitConditions::OPEN)
        .unwrap();
    ledger.commit(admission).unwrap();
    assert!(ledger.view().held_and_offered_fit());
    ledger
        .admit_start(sandbox(2, 3), guest(), AdmitConditions::OPEN)
        .unwrap_err();
    // It is what the files take now, and never what they took before beside it.
    ledger.set_left(ended, disk(1_024)).unwrap();
    assert_eq!(ledger.view().left, disk(1_024));
    ledger.set_left(ended, Charge::ZERO).unwrap();
    ledger.set_left(ended, Charge::ZERO).unwrap();
    assert_eq!(ledger.view().left, Charge::ZERO);
    assert_eq!(ledger.tenant_charge(&tenant(1)), Charge::ZERO);
    assert_eq!(ledger.view().held(), Some(guest()));
    ledger
        .set_left(ended, disk(u64::MAX))
        .and_then(|()| ledger.set_left(sandbox(1, 4), disk(1)))
        .unwrap_err();
    assert_eq!(ledger.view().left, disk(u64::MAX));
}
