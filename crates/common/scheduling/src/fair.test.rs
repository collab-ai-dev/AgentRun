use agentrun_identity::Uuid;
use proptest::prelude::*;

use super::*;
use crate::fairness::{Share, Weight};

fn vector(entries: &[(&str, u64)]) -> ResourceVector {
    ResourceVector::of(entries).unwrap()
}

fn tenant(index: usize) -> TenantId {
    TenantId::parse(["aaaaaaaa", "bbbbbbbb", "cccccccc", "dddddddd", "eeeeeeee"][index]).unwrap()
}

fn operation(n: u64) -> OperationId {
    let mut bytes = [0u8; 16];
    bytes[8..].copy_from_slice(&n.to_be_bytes());
    OperationId::from_uuid(Uuid::from_bytes(bytes))
}

fn create(n: u64, who: usize, arrival: u64, cpu: u64, mem: u64) -> QueuedCreate {
    QueuedCreate {
        operation: operation(n),
        tenant: tenant(who),
        arrival: UnixMs(arrival),
        not_after: UnixMs(arrival + 60_000),
        domain: DomainId::default_domain(),
        request: vector(&[("vcpu", cpu), ("memory", mem)]),
    }
}

fn big_room() -> ResourceVector {
    vector(&[("vcpu", u64::MAX), ("memory", u64::MAX)])
}

fn scheduler() -> FairScheduler {
    let mut fair = FairScheduler::new();
    fair.set_capacity(vector(&[("vcpu", 100), ("memory", 100)]))
        .unwrap();
    fair
}

fn decide(fair: &FairScheduler, room: &ResourceVector) -> Option<Decision> {
    let filed = fair.decide(room).unwrap();
    assert_eq!(filed, fair.decide_by_scan(room).unwrap());
    assert_eq!(filed, the_rule(fair, room));
    filed
}

#[test]
fn the_lowest_weighted_dominant_share_goes_first() {
    let mut fair = scheduler();
    fair.observe(tenant(0), vector(&[("vcpu", 30)]), 3).unwrap();
    fair.observe(tenant(1), vector(&[("memory", 20)]), 2)
        .unwrap();
    fair.enqueue(create(1, 0, 1, 1, 1)).unwrap();
    fair.enqueue(create(2, 1, 2, 1, 1)).unwrap();
    assert_eq!(decide(&fair, &big_room()).unwrap().tenant, tenant(1));

    // A weight of 2 halves the share: 30 / 2 = 15 < 20.
    fair.set_terms(
        tenant(0),
        TenantTerms {
            weight: Weight::new(2).unwrap(),
            ..TenantTerms::default()
        },
    )
    .unwrap();
    assert_eq!(decide(&fair, &big_room()).unwrap().tenant, tenant(0));
}

#[test]
fn ties_go_by_arrival_then_tenant() {
    let mut fair = scheduler();
    fair.enqueue(create(1, 1, 5, 1, 1)).unwrap();
    fair.enqueue(create(2, 0, 7, 1, 1)).unwrap();
    assert_eq!(decide(&fair, &big_room()).unwrap().operation, operation(1));
    fair.cancel(operation(1)).unwrap();
    fair.enqueue(create(3, 1, 7, 1, 1)).unwrap();
    // Equal shares and arrivals: the lower tenant ID.
    assert_eq!(decide(&fair, &big_room()).unwrap().tenant, tenant(0));
}

#[test]
fn a_tenant_below_its_guarantee_goes_first_largest_deficit_first() {
    let mut fair = scheduler();
    for (who, guarantee) in [(0, 200_000), (1, 500_000)] {
        fair.set_terms(
            tenant(who),
            TenantTerms {
                guaranteed_share: Some(Share::from_ppm(guarantee).unwrap()),
                ..TenantTerms::default()
            },
        )
        .unwrap();
    }
    // Tenant 0 is at 10 % (deficit 10 %), tenant 1 at 30 % (deficit 20 %), tenant 2 at 0 %.
    fair.observe(tenant(0), vector(&[("vcpu", 10)]), 1).unwrap();
    fair.observe(tenant(1), vector(&[("vcpu", 30)]), 3).unwrap();
    for (n, who) in [(1, 0), (2, 1), (3, 2)] {
        fair.enqueue(create(n, who, n, 1, 1)).unwrap();
    }
    let order: Vec<TenantId> = fair.filed().map(|key| key.tenant).collect();
    assert_eq!(order, vec![tenant(1), tenant(0), tenant(2)]);
    assert_eq!(decide(&fair, &big_room()).unwrap().tenant, tenant(1));
}

#[test]
fn a_head_that_does_not_fit_stops_no_request_behind_it() {
    let mut fair = scheduler();
    fair.enqueue(create(1, 0, 1, 50, 50)).unwrap();
    for n in 2..=17 {
        fair.enqueue(create(n, 0, n, 40, 40)).unwrap();
    }
    fair.enqueue(create(18, 0, 18, 1, 1)).unwrap();
    let room = vector(&[("vcpu", 10), ("memory", 10)]);
    // The 17th entry after the head is past the scan.
    assert_eq!(decide(&fair, &room), None);
    let room = vector(&[("vcpu", 45), ("memory", 45)]);
    assert_eq!(decide(&fair, &room).unwrap().operation, operation(2));

    // Another tenant behind is reached when this one has nothing that fits.
    fair.enqueue(create(19, 1, 19, 5, 5)).unwrap();
    let room = vector(&[("vcpu", 10), ("memory", 10)]);
    assert_eq!(decide(&fair, &room).unwrap().operation, operation(19));
}

#[test]
fn a_candidate_stays_within_the_maximum_share() {
    let mut fair = scheduler();
    fair.set_terms(
        tenant(0),
        TenantTerms {
            max_share: Share::from_ppm(300_000).unwrap(),
            ..TenantTerms::default()
        },
    )
    .unwrap();
    fair.observe(tenant(0), vector(&[("vcpu", 25)]), 1).unwrap();
    fair.enqueue(create(1, 0, 1, 10, 1)).unwrap();
    fair.enqueue(create(2, 0, 2, 5, 1)).unwrap();
    // 25 + 10 > 30, 25 + 5 <= 30: the second is admitted.
    assert_eq!(decide(&fair, &big_room()).unwrap().operation, operation(2));
}

#[test]
fn limits_unfile_a_tenant_and_the_running_limit_ends_its_queue() {
    let mut fair = scheduler();
    fair.set_terms(
        tenant(0),
        TenantTerms {
            max_admitted_operations: 1,
            max_running_sandboxes: 2,
            ..TenantTerms::default()
        },
    )
    .unwrap();
    fair.enqueue(create(1, 0, 1, 1, 1)).unwrap();
    fair.enqueue(create(2, 0, 2, 1, 1)).unwrap();
    fair.admit(operation(1)).unwrap();
    // The outcome is unknown: the slot is free, then taken again by the next.
    fair.charge(operation(1), ChargeEvent::OutcomeUnknown)
        .unwrap();
    assert_eq!(fair.standing(tenant(0)), TenantStanding::Open);
    fair.requeue(operation(1)).unwrap();
    fair.admit(operation(1)).unwrap();
    assert_eq!(fair.standing(tenant(0)), TenantStanding::AtAdmittedLimit);
    assert_eq!(decide(&fair, &big_room()), None);

    // Accepted by a node: the create keeps its place until a report shows it.
    fair.charge(operation(1), ChargeEvent::Accepted).unwrap();
    assert_eq!(fair.standing(tenant(0)), TenantStanding::AtAdmittedLimit);
    assert_eq!(decide(&fair, &big_room()), None);
    fair.observe(tenant(0), vector(&[("vcpu", 1)]), 1).unwrap();
    fair.charge(operation(1), ChargeEvent::ReportReached)
        .unwrap();
    assert_eq!(fair.standing(tenant(0)), TenantStanding::Open);
    assert_eq!(decide(&fair, &big_room()).unwrap().operation, operation(2));

    fair.observe(tenant(0), vector(&[("vcpu", 2)]), 2).unwrap();
    assert_eq!(fair.standing(tenant(0)), TenantStanding::AtRunningLimit);
    assert_eq!(
        fair.enqueue(create(3, 0, 3, 1, 1)).unwrap(),
        Some(EnqueueRefusal::RunningLimit)
    );
    let mut round = Round::new(1, UnixMs(0), &big_room(), &ResourceVector::new());
    let (out, ended) = fair.round(&mut round);
    ended.unwrap();
    assert_eq!(out.quota_exceeded, vec![operation(2)]);
    assert!(out.grants.is_empty());
    assert_eq!(fair.queued(), 0);
}

#[test]
fn the_queue_limit_refuses_a_create() {
    let mut fair = scheduler();
    fair.set_terms(
        tenant(0),
        TenantTerms {
            max_queued_operations: 2,
            ..TenantTerms::default()
        },
    )
    .unwrap();
    assert_eq!(fair.enqueue(create(1, 0, 1, 1, 1)).unwrap(), None);
    assert_eq!(fair.enqueue(create(2, 0, 2, 1, 1)).unwrap(), None);
    assert_eq!(
        fair.enqueue(create(3, 0, 3, 1, 1)).unwrap(),
        Some(EnqueueRefusal::QueueFull)
    );
    assert!(fair.enqueue(create(1, 0, 1, 1, 1)).is_err());
}

#[test]
fn the_node_bound_refuses_and_withdraws_what_no_node_holds() {
    let mut fair = scheduler();
    assert!(
        fair.set_bound(Some(vector(&[("vcpu", 64), ("memory", 64)])))
            .is_empty()
    );
    assert_eq!(
        fair.enqueue(create(1, 0, 1, 65, 1)).unwrap(),
        Some(EnqueueRefusal::LargerThanEveryNode)
    );
    fair.enqueue(create(2, 0, 2, 40, 40)).unwrap();
    fair.enqueue(create(3, 1, 3, 10, 10)).unwrap();
    // A bound that grows withdraws nothing; one that shrinks withdraws what it no longer holds.
    assert!(
        fair.set_bound(Some(vector(&[("vcpu", 128), ("memory", 128)])))
            .is_empty()
    );
    assert_eq!(
        fair.set_bound(Some(vector(&[("vcpu", 32), ("memory", 128)]))),
        vec![operation(2)]
    );
    assert_eq!(fair.queued(), 1);
    // No live node: nothing is withdrawn.
    assert!(fair.set_bound(None).is_empty());
    assert_eq!(fair.queued(), 1);
}

#[test]
fn a_round_admits_until_its_room_is_spent() {
    let mut fair = scheduler();
    for n in 1..=5 {
        fair.enqueue(create(n, (n % 2) as usize, n, 10, 10))
            .unwrap();
    }
    let headroom = vector(&[("vcpu", 35), ("memory", 100)]);
    let mut round = Round::new(1, UnixMs(0), &headroom, &ResourceVector::new());
    let (out, ended) = fair.round(&mut round);
    ended.unwrap();
    assert_eq!(out.grants.len(), 3);
    assert_eq!(round.admitted(), 3);
    assert_eq!(round.room().get("vcpu"), 5);
    assert_eq!(fair.queued(), 2);
    // The tenants alternate as their shares grow.
    let tenants: Vec<TenantId> = out.grants.iter().map(AdmissionGrant::tenant).collect();
    assert_eq!(tenants, vec![tenant(1), tenant(0), tenant(1)]);
    assert_eq!(
        *fair.unreported_charges(),
        vector(&[("vcpu", 30), ("memory", 30)])
    );
}

#[test]
fn a_requeued_create_returns_to_its_place_with_the_next_generation() {
    let mut fair = scheduler();
    fair.enqueue(create(1, 0, 1, 1, 1)).unwrap();
    fair.enqueue(create(2, 0, 2, 1, 1)).unwrap();
    let first = fair.admit(operation(1)).unwrap();
    assert_eq!(first.generation().get(), 1);
    fair.charge(operation(1), ChargeEvent::OutcomeUnknown)
        .unwrap();
    fair.requeue(operation(1)).unwrap();
    assert_eq!(decide(&fair, &big_room()).unwrap().operation, operation(1));
    let second = fair.admit(operation(1)).unwrap();
    assert_eq!(second.generation().get(), 2);
    assert_eq!(second.not_after(), first.not_after());
    // A create a node accepted and then failed returns too.
    fair.charge(operation(1), ChargeEvent::Accepted).unwrap();
    fair.requeue(operation(1)).unwrap();
    assert_eq!(fair.admit(operation(1)).unwrap().generation().get(), 3);
    assert!(fair.requeue(operation(9)).is_err());
}

#[test]
fn a_create_that_fails_after_its_report_returns_to_its_place_with_the_next_generation() {
    let mut fair = scheduler();
    let early = create(1, 0, 1, 1, 1);
    fair.enqueue(early.clone()).unwrap();
    fair.enqueue(create(2, 0, 2, 1, 1)).unwrap();
    let last = fair.admit(operation(1)).unwrap();
    fair.charge(operation(1), ChargeEvent::Accepted).unwrap();
    // While its charge is there it is held, and is not queued a second time.
    assert!(
        fair.requeue_reported(early.clone(), Some(last.clone()))
            .is_err()
    );
    assert_eq!(
        fair.charge(operation(1), ChargeEvent::ReportReached)
            .unwrap(),
        None
    );
    assert!(fair.requeue(operation(1)).is_err(), "no charge returns");
    fair.requeue_reported(early.clone(), Some(last.clone()))
        .unwrap();
    assert!(fair.requeue_reported(early, Some(last)).is_err());
    assert_eq!(fair.load(tenant(0)).queued, 2);
    assert_eq!(decide(&fair, &big_room()).unwrap().operation, operation(1));
    let again = fair.admit(operation(1)).unwrap();
    assert_eq!(again.generation().get(), 2);
    assert_eq!(fair.usage(tenant(0)).unwrap().get("vcpu"), 1);
}

#[test]
fn a_cancel_leaves_the_queue_or_releases_an_unsent_charge() {
    let mut fair = scheduler();
    fair.enqueue(create(1, 0, 1, 1, 1)).unwrap();
    fair.enqueue(create(2, 0, 2, 1, 1)).unwrap();
    fair.enqueue(create(3, 0, 3, 1, 1)).unwrap();
    assert_eq!(fair.cancel(operation(1)).unwrap(), CancelOutcome::LeftQueue);
    fair.admit(operation(2)).unwrap();
    assert_eq!(
        fair.cancel(operation(2)).unwrap(),
        CancelOutcome::ChargeReleased
    );
    fair.admit(operation(3)).unwrap();
    fair.charge(operation(3), ChargeEvent::OutcomeUnknown)
        .unwrap();
    assert_eq!(
        fair.cancel(operation(3)).unwrap(),
        CancelOutcome::ChargeHeld(ChargePhase::Indeterminate)
    );
    assert_eq!(fair.cancel(operation(9)).unwrap(), CancelOutcome::Unknown);
    fair.charge(operation(3), ChargeEvent::NodeLost).unwrap();
    assert!(!fair.holds(operation(3)));
    assert!(fair.usage(tenant(0)).unwrap().is_zero());
    // Each left once: another cancel takes nothing more, and the ID may come again.
    fair.enqueue(create(4, 0, 4, 1, 1)).unwrap();
    fair.admit(operation(4)).unwrap();
    for gone in 1..=3 {
        assert_eq!(
            fair.cancel(operation(gone)).unwrap(),
            CancelOutcome::Unknown
        );
    }
    assert_eq!(fair.usage(tenant(0)).unwrap().get("vcpu"), 1);
    assert_eq!(fair.enqueue(create(2, 0, 5, 1, 1)).unwrap(), None);
    assert_eq!(decide(&fair, &big_room()).unwrap().operation, operation(2));
}

#[test]
fn charges_count_in_the_share_until_a_report_shows_them() {
    let mut fair = scheduler();
    fair.enqueue(create(1, 0, 1, 20, 5)).unwrap();
    fair.admit(operation(1)).unwrap();
    assert_eq!(
        fair.share(tenant(0)).unwrap().dominant(),
        crate::Ratio::new(1, 5).unwrap()
    );
    fair.charge(operation(1), ChargeEvent::Accepted).unwrap();
    assert_eq!(fair.load(tenant(0)).under_way, 1);
    fair.charge(operation(1), ChargeEvent::ReportReached)
        .unwrap();
    assert!(fair.usage(tenant(0)).unwrap().is_zero());
    assert!(fair.charge(operation(1), ChargeEvent::Accepted).is_err());
}

#[test]
fn observing_every_tenant_clears_the_ones_not_named() {
    let mut fair = scheduler();
    fair.observe(tenant(0), vector(&[("vcpu", 5)]), 1).unwrap();
    let mut observed = BTreeMap::new();
    observed.insert(tenant(1), (vector(&[("memory", 7)]), 2));
    fair.observe_all(&observed).unwrap();
    assert!(fair.usage(tenant(0)).unwrap().is_zero());
    assert_eq!(fair.usage(tenant(1)).unwrap().get("memory"), 7);
    assert_eq!(fair.load(tenant(1)).running, 2);
}

/// One tenant with `max_running` 3 that runs one sandbox and has creates 1 to 5 queued.
fn near_its_running_limit() -> FairScheduler {
    let mut fair = scheduler();
    fair.set_terms(
        tenant(0),
        TenantTerms {
            max_running_sandboxes: 3,
            ..TenantTerms::default()
        },
    )
    .unwrap();
    fair.observe(tenant(0), vector(&[("vcpu", 1)]), 1).unwrap();
    for n in 1..=5 {
        fair.enqueue(create(n, 0, n, 1, 1)).unwrap();
    }
    fair
}

fn round_of(fair: &mut FairScheduler) -> RoundGrants {
    let mut round = Round::new(1, UnixMs(0), &big_room(), &ResourceVector::new());
    let (out, ended) = fair.round(&mut round);
    ended.unwrap();
    out
}

fn granted(out: &RoundGrants) -> Vec<OperationId> {
    out.grants.iter().map(AdmissionGrant::operation).collect()
}

#[test]
fn a_round_admits_no_more_than_the_running_limit_leaves() {
    let mut fair = near_its_running_limit();
    let out = round_of(&mut fair);
    assert_eq!(granted(&out), vec![operation(1), operation(2)]);
    // The tenant reached its limit inside the round: the rest of its queue ends in the same one.
    assert_eq!(
        out.quota_exceeded,
        vec![operation(3), operation(4), operation(5)]
    );
    assert_eq!(fair.queued(), 0);
    assert_eq!(
        fair.enqueue(create(6, 0, 6, 1, 1)).unwrap(),
        Some(EnqueueRefusal::RunningLimit)
    );
    // Another tenant is served meanwhile, and this one opens again when a create ends.
    fair.enqueue(create(7, 1, 7, 1, 1)).unwrap();
    assert_eq!(granted(&round_of(&mut fair)), vec![operation(7)]);
    fair.charge(operation(1), ChargeEvent::Refused).unwrap();
    assert_eq!(fair.standing(tenant(0)), TenantStanding::Open);
}

#[test]
fn an_accepted_create_counts_toward_the_running_limit_and_an_unknown_one_does_not() {
    let mut fair = near_its_running_limit();
    fair.admit(operation(1)).unwrap();
    fair.charge(operation(1), ChargeEvent::Accepted).unwrap();
    let out = round_of(&mut fair);
    assert_eq!(granted(&out), vec![operation(2)]);
    assert_eq!(out.quota_exceeded.len(), 3);

    let mut fair = near_its_running_limit();
    fair.admit(operation(1)).unwrap();
    fair.charge(operation(1), ChargeEvent::OutcomeUnknown)
        .unwrap();
    let out = round_of(&mut fair);
    assert_eq!(granted(&out), vec![operation(2), operation(3)]);
    assert_eq!(out.quota_exceeded, vec![operation(4), operation(5)]);
}

#[test]
fn a_create_requeued_above_a_shrunk_bound_ends_in_the_next_round() {
    let mut fair = scheduler();
    fair.enqueue(create(1, 0, 1, 40, 1)).unwrap();
    fair.admit(operation(1)).unwrap();
    let bound = |cpu| Some(vector(&[("vcpu", cpu), ("memory", 100)]));
    assert!(fair.set_bound(bound(32)).is_empty());
    fair.requeue(operation(1)).unwrap();
    assert_eq!(round_of(&mut fair).unsupported, vec![operation(1)]);
    assert_eq!(fair.queued(), 0);

    // A bound that grew before the round holds it again.
    fair.set_bound(bound(64));
    fair.enqueue(create(2, 0, 2, 40, 1)).unwrap();
    fair.admit(operation(2)).unwrap();
    fair.set_bound(bound(32));
    fair.requeue(operation(2)).unwrap();
    fair.set_bound(bound(64));
    let out = round_of(&mut fair);
    assert!(out.unsupported.is_empty());
    assert_eq!(granted(&out), vec![operation(2)]);
}

#[test]
fn a_charge_leaves_once() {
    let mut fair = scheduler();
    fair.enqueue(create(1, 0, 1, 3, 4)).unwrap();
    fair.admit(operation(1)).unwrap();
    assert_eq!(
        *fair.unreported_charges(),
        vector(&[("vcpu", 3), ("memory", 4)])
    );
    fair.charge(operation(1), ChargeEvent::Refused).unwrap();
    assert!(fair.charge(operation(1), ChargeEvent::Refused).is_err());
    assert_eq!(fair.cancel(operation(1)).unwrap(), CancelOutcome::Unknown);
    assert!(fair.unreported_charges().is_zero());
    // The same operation may be queued again once its charge left.
    assert_eq!(fair.enqueue(create(1, 0, 1, 3, 4)).unwrap(), None);
    assert_eq!(granted(&round_of(&mut fair)), vec![operation(1)]);
}

#[test]
fn a_rebuild_makes_every_sum_again_from_the_charges() {
    let mut fair = near_its_running_limit();
    fair.admit(operation(1)).unwrap();
    fair.admit(operation(2)).unwrap();
    fair.charge(operation(2), ChargeEvent::OutcomeUnknown)
        .unwrap();
    let kept = format!("{fair:?}");
    // Every sum is wrong: a charge that leaves finds it out, and the sums are right again.
    fair.unreported = ResourceVector::new();
    for book in fair.tenants.values_mut() {
        book.charged = ResourceVector::new();
        book.admitted = 9;
    }
    fair.rebuild().unwrap();
    assert_eq!(format!("{fair:?}"), kept);
    fair.unreported = ResourceVector::new();
    fair.charge(operation(1), ChargeEvent::Refused).unwrap();
    assert_eq!(
        *fair.unreported_charges(),
        fair.unreported_by_scan().unwrap()
    );
    assert_eq!(fair.usage(tenant(0)).unwrap().get("vcpu"), 2);
}

#[test]
fn a_round_that_breaks_half_way_tells_what_it_granted() {
    let mut fair = scheduler();
    for n in 1..=3 {
        fair.enqueue(create(n, 0, n, 10, 1)).unwrap();
    }
    // The second charge no longer adds up.
    fair.unreported = vector(&[("vcpu", u64::MAX - 15)]);
    let mut round = Round::new(1, UnixMs(0), &big_room(), &ResourceVector::new());
    let (out, ended) = fair.round(&mut round);
    assert!(ended.is_err());
    // The first holds its charge and is told; the others wait where they were.
    assert_eq!(granted(&out), [operation(1)]);
    assert_eq!(fair.charges_in(ChargePhase::Admitted), 1);
    assert_eq!(fair.queued(), 2);
    fair.rebuild().unwrap();
    assert_eq!(granted(&round_of(&mut fair)), [operation(2), operation(3)]);
}

#[test]
fn a_tenant_whose_usage_adds_up_to_no_number_stops_no_other() {
    let mut fair = scheduler();
    fair.observe(tenant(0), vector(&[("vcpu", u64::MAX)]), 1)
        .unwrap();
    // Its guarantee has it go first whatever it holds.
    let first = TenantTerms {
        guaranteed_share: Some(Share::from_ppm(1_000_000).unwrap()),
        ..TenantTerms::default()
    };
    fair.set_terms(tenant(0), first).unwrap();
    fair.enqueue(create(1, 0, 1, 1, 1)).unwrap();
    fair.enqueue(create(2, 1, 2, 1, 1)).unwrap();
    assert_eq!(granted(&round_of(&mut fair)), [operation(2)]);
}

/// The room of `cpu` cores and as many memory units as nobody asks for.
fn cores(cpu: u64) -> ResourceVector {
    vector(&[("vcpu", cpu), ("memory", 100)])
}

#[test]
fn a_head_that_was_passed_keeps_its_place_in_front() {
    let mut fair = scheduler();
    fair.enqueue(create(1, 0, 1, 80, 0)).unwrap();
    for n in 2..=7 {
        fair.enqueue(create(n, 0, n, 10, 0)).unwrap();
    }
    for n in 2..=6 {
        let passed = decide(&fair, &cores(10)).unwrap().operation;
        assert_eq!(passed, operation(n));
        fair.admit(passed).unwrap();
        fair.charge(passed, ChargeEvent::Refused).unwrap();
    }
    assert_eq!(
        decide(&fair, &cores(100)).unwrap().operation,
        operation(1),
        "the head goes first again once the room holds it"
    );
}

#[test]
fn a_guaranteed_tenant_goes_before_an_earlier_one_and_never_stalls_it() {
    let mut fair = scheduler();
    let terms = TenantTerms {
        guaranteed_share: Some(Share::from_ppm(500_000).unwrap()),
        ..TenantTerms::default()
    };
    fair.set_terms(tenant(0), terms).unwrap();
    fair.enqueue(create(1, 1, 1, 5, 5)).unwrap();
    fair.enqueue(create(2, 0, 2, 80, 10)).unwrap();
    // What the guaranteed one asks fits nowhere: the other is served meanwhile.
    assert_eq!(decide(&fair, &cores(10)).unwrap().operation, operation(1));
    assert_eq!(decide(&fair, &cores(90)).unwrap().operation, operation(2));
    // At its guarantee it goes by its share, which is above the other's.
    fair.observe(tenant(0), vector(&[("vcpu", 50)]), 1).unwrap();
    assert_eq!(decide(&fair, &cores(90)).unwrap().operation, operation(1));
}

#[test]
fn a_tenant_s_cap_is_a_part_of_the_capacity_of_now() {
    let mut fair = scheduler();
    let terms = TenantTerms {
        max_share: Share::from_ppm(100_000).unwrap(),
        ..TenantTerms::default()
    };
    fair.set_terms(tenant(0), terms).unwrap();
    fair.enqueue(create(1, 0, 1, 11, 0)).unwrap();
    assert_eq!(decide(&fair, &big_room()), None, "11 of 100 pass 10 %");
    fair.enqueue(create(2, 1, 2, 1, 0)).unwrap();
    assert_eq!(decide(&fair, &big_room()).unwrap().operation, operation(2));
    fair.cancel(operation(2)).unwrap();
    for (capacity, held) in [(109, false), (110, true), (60, false)] {
        fair.set_capacity(cores(capacity)).unwrap();
        assert_eq!(decide(&fair, &big_room()).is_some(), held, "{capacity}");
    }
}

#[test]
fn a_create_larger_than_the_capacity_of_now_waits_for_a_node_to_return() {
    let mut fair = scheduler();
    fair.set_capacity(cores(40)).unwrap();
    assert_eq!(fair.enqueue(create(1, 0, 1, 60, 0)).unwrap(), None);
    assert!(granted(&round_of(&mut fair)).is_empty());
    assert_eq!(fair.queued(), 1);
    fair.set_capacity(cores(100)).unwrap();
    assert_eq!(granted(&round_of(&mut fair)), [operation(1)]);
}

#[test]
fn a_second_round_over_the_same_room_admits_nothing() {
    let mut fair = scheduler();
    let terms = TenantTerms {
        max_admitted_operations: 100,
        ..TenantTerms::default()
    };
    fair.set_terms(tenant(0), terms).unwrap();
    fair.set_capacity(cores(100_000)).unwrap();
    for n in 1..=40 {
        fair.enqueue(create(n, 0, n, 10, 0)).unwrap();
    }
    let mut over = |room: u64| {
        let unreported = fair.unreported_charges().clone();
        let mut round = Round::new(1, UnixMs(0), &cores(room), &unreported);
        let (out, ended) = fair.round(&mut round);
        ended.unwrap();
        out.grants.len()
    };
    assert_eq!(over(35), 3);
    // No report shows the three yet: their charges stand in the room.
    assert_eq!(over(35), 0);
    assert_eq!(over(100_000), 37, "no count bounds a round");
}

#[test]
fn an_attempt_with_no_answer_stops_no_later_create_of_its_tenant() {
    let mut fair = scheduler();
    let terms = TenantTerms {
        max_admitted_operations: 1,
        ..TenantTerms::default()
    };
    fair.set_terms(tenant(0), terms).unwrap();
    fair.enqueue(create(1, 0, 1, 7, 0)).unwrap();
    fair.enqueue(create(2, 0, 2, 3, 0)).unwrap();
    assert_eq!(granted(&round_of(&mut fair)), [operation(1)]);
    assert!(granted(&round_of(&mut fair)).is_empty());
    fair.charge(operation(1), ChargeEvent::OutcomeUnknown)
        .unwrap();
    assert_eq!(granted(&round_of(&mut fair)), [operation(2)]);
    // Both are charged until the node says what became of the first, however late.
    assert_eq!(fair.usage(tenant(0)).unwrap().get("vcpu"), 10);
    fair.charge(operation(1), ChargeEvent::Accepted).unwrap();
    fair.charge(operation(1), ChargeEvent::ReportReached)
        .unwrap();
    assert_eq!(fair.usage(tenant(0)).unwrap().get("vcpu"), 3);
}

#[test]
fn what_leaves_the_queue_stands_before_nobody() {
    let mut fair = scheduler();
    fair.enqueue(create(1, 0, 1, 90, 0)).unwrap();
    fair.enqueue(create(2, 0, 2, 70, 0)).unwrap();
    fair.enqueue(create(3, 0, 3, 5, 0)).unwrap();
    assert_eq!(fair.cancel(operation(1)).unwrap(), CancelOutcome::LeftQueue);
    assert_eq!(fair.cancel(operation(1)).unwrap(), CancelOutcome::Unknown);
    let bound = Some(cores(60));
    assert_eq!(fair.set_bound(bound.clone()), [operation(2)]);
    assert!(fair.set_bound(bound).is_empty());
    assert_eq!(decide(&fair, &cores(10)).unwrap().operation, operation(3));
    assert_eq!(granted(&round_of(&mut fair)), [operation(3)]);
    assert_eq!(fair.queued(), 0);
}

#[test]
fn a_limit_lowered_below_what_is_queued_ends_nothing() {
    let mut fair = scheduler();
    for n in 1..=3 {
        fair.enqueue(create(n, 0, n, 1, 1)).unwrap();
    }
    let terms = TenantTerms {
        max_admitted_operations: 1,
        max_queued_operations: 1,
        ..TenantTerms::default()
    };
    fair.set_terms(tenant(0), terms).unwrap();
    assert_eq!(fair.queued(), 3);
    assert_eq!(granted(&round_of(&mut fair)), [operation(1)]);
    assert_eq!(
        fair.enqueue(create(4, 0, 4, 1, 1)).unwrap(),
        Some(EnqueueRefusal::QueueFull)
    );
    fair.charge(operation(1), ChargeEvent::Refused).unwrap();
    assert_eq!(granted(&round_of(&mut fair)), [operation(2)]);
}

// ---- Property tests: the filed order against the reference decision, and determinism.

#[derive(Clone, Debug)]
enum Step {
    Terms {
        who: usize,
        weight: u32,
        guarantee: Option<u32>,
        max_share: u32,
        max_admitted: u32,
        max_running: u32,
    },
    Enqueue {
        who: usize,
        arrival: u64,
        cpu: u64,
        mem: u64,
    },
    Observe {
        who: usize,
        cpu: u64,
        mem: u64,
        running: u32,
    },
    Capacity {
        cpu: u64,
        mem: u64,
    },
    Admit {
        cpu: u64,
        mem: u64,
    },
    Round {
        cpu: u64,
        mem: u64,
    },
    Charge {
        pick: usize,
        event: u8,
    },
    Requeue {
        pick: usize,
    },
    Cancel {
        pick: usize,
    },
    Bound {
        cpu: u64,
        mem: u64,
    },
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (
            0..5usize,
            1..4u32,
            proptest::option::of(0..400_000u32),
            400_000..=1_000_000u32,
            1..6u32,
            1..12u32
        )
            .prop_map(
                |(who, weight, guarantee, max_share, max_admitted, max_running)| Step::Terms {
                    who,
                    weight,
                    guarantee,
                    max_share,
                    max_admitted,
                    max_running,
                }
            ),
        (0..5usize, 0..50u64, 1..30u64, 0..30u64).prop_map(|(who, arrival, cpu, mem)| {
            Step::Enqueue {
                who,
                arrival,
                cpu,
                mem,
            }
        }),
        (0..5usize, 0..60u64, 0..60u64, 0..8u32).prop_map(|(who, cpu, mem, running)| {
            Step::Observe {
                who,
                cpu,
                mem,
                running,
            }
        }),
        (0..200u64, 0..200u64).prop_map(|(cpu, mem)| Step::Capacity { cpu, mem }),
        (0..60u64, 0..60u64).prop_map(|(cpu, mem)| Step::Admit { cpu, mem }),
        (0..120u64, 0..120u64).prop_map(|(cpu, mem)| Step::Round { cpu, mem }),
        (0..64usize, 0..6u8).prop_map(|(pick, event)| Step::Charge { pick, event }),
        (0..64usize).prop_map(|pick| Step::Requeue { pick }),
        (0..64usize).prop_map(|pick| Step::Cancel { pick }),
        (20..200u64, 20..200u64).prop_map(|(cpu, mem)| Step::Bound { cpu, mem }),
    ]
}

/// The rule itself, from the charges, the queues and the terms alone, with no code of the
/// scheduler: a tenant below its guarantee first, the largest deficit before the others; then the
/// lowest dominant share over the weight; then the earliest head; then the tenant's name. Of its
/// first 17 creates the first that fits the room and the tenant's cap.
fn the_rule(fair: &FairScheduler, room: &ResourceVector) -> Option<Decision> {
    const WHOLE: u128 = 1_000_000;
    let of = |vector: &ResourceVector, name| u128::from(vector.get(name));
    // The deficit, the total it is of, the use, the use's weighted total, and the head's arrival.
    let mut first: Option<([u128; 4], u64, Decision)> = None;
    for (tenant, book) in &fair.tenants {
        let held = |phases: &[ChargePhase]| {
            let of_tenant = |charge: &&Charge| charge.entry.create.tenant == *tenant;
            let held = fair.charges.values().filter(of_tenant);
            held.filter(|charge| phases.contains(&charge.phase))
                .collect::<Vec<_>>()
        };
        let under_way = held(&[ChargePhase::Admitted, ChargePhase::Creating]).len() as u32;
        let all = [
            ChargePhase::Admitted,
            ChargePhase::Creating,
            ChargePhase::Indeterminate,
        ];
        let charges = held(&all);
        let uses = |name| {
            let charged = charges.iter().map(|c| of(&c.entry.create.request, name));
            of(&book.observed, name) + charged.sum::<u128>()
        };
        let terms = &book.terms;
        if book.observed_running + under_way >= terms.max_running_sandboxes
            || under_way >= terms.max_admitted_operations
        {
            continue;
        }
        // The larger of the shares of what the cell has, as a fraction.
        let (mut used, mut total) = (0, 1);
        for name in ["vcpu", "memory"] {
            let (mine, cell) = (uses(name), of(&fair.capacity, name));
            if cell > 0 && mine * total > used * cell {
                (used, total) = (mine, cell);
            }
        }
        let cap = u128::from(terms.max_share.ppm());
        let fits = |create: &QueuedCreate| {
            ["vcpu", "memory"].iter().all(|name| {
                let (asks, cell) = (of(&create.request, name), of(&fair.capacity, name));
                asks <= of(room, name) && (cell == 0 || (uses(name) + asks) * WHOLE <= cap * cell)
            })
        };
        let window = book.queue.values().take(17);
        let Some(next) = window
            .map(|entry| &entry.create)
            .find(|create| fits(create))
        else {
            continue;
        };
        let head = book.queue.values().next().unwrap().create.arrival.0;
        let guarantee = terms
            .guaranteed_share
            .map_or(0, |share| u128::from(share.ppm()));
        let deficit = (guarantee * total).saturating_sub(used * WHOLE);
        let weighted = total * u128::from(terms.weight.get());
        let goes_first = first.as_ref().is_none_or(|(best, arrival, decision)| {
            (best[0] * total)
                .cmp(&(deficit * best[1]))
                .then((used * best[3]).cmp(&(best[2] * weighted)))
                .then((head, *tenant).cmp(&(*arrival, decision.tenant)))
                .is_lt()
        });
        if goes_first {
            let (tenant, operation) = (*tenant, next.operation);
            let rank = [deficit, total, used, weighted];
            first = Some((rank, head, Decision { tenant, operation }));
        }
    }
    first.map(|(_, _, decision)| decision)
}

/// Applies one step; answers what it decided, so two runs can be compared.
fn apply(
    fair: &mut FairScheduler,
    step: &Step,
    next: &mut u64,
    charged: &mut Vec<OperationId>,
) -> String {
    match step {
        Step::Terms {
            who,
            weight,
            guarantee,
            max_share,
            max_admitted,
            max_running,
        } => {
            let terms = TenantTerms {
                weight: Weight::new(*weight).unwrap(),
                max_queued_operations: 1_000,
                max_admitted_operations: *max_admitted,
                max_running_sandboxes: *max_running,
                guaranteed_share: guarantee.map(|ppm| Share::from_ppm(ppm).unwrap()),
                max_share: Share::from_ppm(*max_share).unwrap(),
            };
            fair.set_terms(tenant(*who), terms).unwrap();
            String::new()
        }
        Step::Enqueue {
            who,
            arrival,
            cpu,
            mem,
        } => {
            *next += 1;
            format!(
                "{:?}",
                fair.enqueue(create(*next, *who, *arrival, *cpu, *mem))
                    .unwrap()
            )
        }
        Step::Observe {
            who,
            cpu,
            mem,
            running,
        } => {
            fair.observe(
                tenant(*who),
                vector(&[("vcpu", *cpu), ("memory", *mem)]),
                *running,
            )
            .unwrap();
            String::new()
        }
        Step::Capacity { cpu, mem } => {
            fair.set_capacity(vector(&[("vcpu", *cpu), ("memory", *mem)]))
                .unwrap();
            String::new()
        }
        Step::Admit { cpu, mem } => {
            let room = vector(&[("vcpu", *cpu), ("memory", *mem)]);
            match decide(fair, &room) {
                Some(decision) => {
                    let grant = fair.admit(decision.operation).unwrap();
                    charged.push(decision.operation);
                    format!("{grant:?}")
                }
                None => "none".to_owned(),
            }
        }
        Step::Round { cpu, mem } => {
            let headroom = vector(&[("vcpu", *cpu), ("memory", *mem)]);
            let unreported = fair.unreported_charges().clone();
            let mut round = Round::new(0, UnixMs(0), &headroom, &unreported);
            let (out, ended) = fair.round(&mut round);
            ended.unwrap();
            charged.extend(out.grants.iter().map(AdmissionGrant::operation));
            format!("{out:?}")
        }
        Step::Charge { pick, event } => {
            if charged.is_empty() {
                return String::new();
            }
            let operation = charged[pick % charged.len()];
            let event = [
                ChargeEvent::Refused,
                ChargeEvent::CancelledBeforeDispatch,
                ChargeEvent::OutcomeUnknown,
                ChargeEvent::Accepted,
                ChargeEvent::NodeLost,
                ChargeEvent::ReportReached,
            ][usize::from(*event)];
            let answer = fair.charge(operation, event);
            if matches!(answer, Ok(None)) {
                charged.retain(|op| *op != operation);
            }
            format!("{:?}", answer.ok())
        }
        Step::Requeue { pick } => {
            if charged.is_empty() {
                return String::new();
            }
            let operation = charged[pick % charged.len()];
            let answer = fair.requeue(operation);
            if answer.is_ok() {
                charged.retain(|op| *op != operation);
            }
            format!("{}", answer.is_ok())
        }
        Step::Cancel { pick } => {
            let operation = operation(1 + (*pick as u64) % (*next).max(1));
            let answer = fair.cancel(operation).unwrap();
            if matches!(answer, CancelOutcome::ChargeReleased) {
                charged.retain(|op| *op != operation);
            }
            format!("{answer:?}")
        }
        Step::Bound { cpu, mem } => {
            let bound = vector(&[("vcpu", *cpu), ("memory", *mem)]);
            format!("{:?}", fair.set_bound(Some(bound)))
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn the_filed_order_decides_as_a_comparison_of_every_tenant(
        steps in proptest::collection::vec(step(), 1..120),
        rooms in proptest::collection::vec((0..80u64, 0..80u64), 4),
    ) {
        let mut fair = scheduler();
        let mut next = 0;
        let mut charged = Vec::new();
        for step in &steps {
            apply(&mut fair, step, &mut next, &mut charged);
            prop_assert_eq!(fair.unreported_charges(), &fair.unreported_by_scan().unwrap());
            let limited: BTreeSet<TenantId> = fair
                .tenants
                .iter()
                .filter(|(_, book)| {
                    !book.queue.is_empty()
                        && book.terms.standing(book.load()) == TenantStanding::AtRunningLimit
                })
                .map(|(tenant, _)| *tenant)
                .collect();
            prop_assert_eq!(&fair.limited, &limited);
            for (cpu, mem) in &rooms {
                let room = vector(&[("vcpu", *cpu), ("memory", *mem)]);
                let decided = fair.decide(&room).unwrap();
                prop_assert_eq!(decided, the_rule(&fair, &room));
                prop_assert_eq!(decided, fair.decide_by_scan(&room).unwrap());
            }
            let decided = fair.decide(&big_room()).unwrap();
            prop_assert_eq!(decided, the_rule(&fair, &big_room()));
            prop_assert_eq!(decided, fair.decide_by_scan(&big_room()).unwrap());
        }
    }

    #[test]
    fn the_same_inputs_give_the_same_decisions(
        steps in proptest::collection::vec(step(), 1..120),
    ) {
        let run = |steps: &[Step]| {
            let mut fair = scheduler();
            let mut next = 0;
            let mut charged = Vec::new();
            steps
                .iter()
                .map(|step| apply(&mut fair, step, &mut next, &mut charged))
                .collect::<Vec<_>>()
        };
        prop_assert_eq!(run(&steps), run(&steps));
    }

    #[test]
    fn the_order_terms_are_installed_in_changes_no_decision(
        weights in proptest::collection::vec(1..5u32, 5),
        steps in proptest::collection::vec(step(), 1..80),
    ) {
        let run = |order: &[usize]| {
            let mut fair = scheduler();
            for who in order {
                fair.set_terms(
                    tenant(*who),
                    TenantTerms { weight: Weight::new(weights[*who]).unwrap(), ..TenantTerms::default() },
                )
                .unwrap();
            }
            let mut next = 0;
            let mut charged = Vec::new();
            steps
                .iter()
                .filter(|step| !matches!(step, Step::Terms { .. }))
                .map(|step| apply(&mut fair, step, &mut next, &mut charged))
                .collect::<Vec<_>>()
        };
        prop_assert_eq!(run(&[0, 1, 2, 3, 4]), run(&[4, 3, 2, 1, 0]));
    }
}
