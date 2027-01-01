#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{OperationId, SandboxId, TenantId, Uuid};
use agentrun_launch::Charge;

use super::{Pick, StockClaim, WarmStock};
use crate::metrics::NoWarmReason;

const KEY: &str = "boot:t0a1b2c3:none:2x2048:none.1:latency_sensitive:unlimited";

fn tenant() -> TenantId {
    crate::testing::tenant()
}

fn sandbox() -> SandboxId {
    crate::testing::sandbox()
}

fn op() -> OperationId {
    OperationId::from_uuid(Uuid::now_v7())
}

fn charge() -> Charge {
    Charge::new(1, 2_000, 2_048, 1_024, 0)
}

#[test]
fn a_take_picks_the_oldest_idle_stock_and_a_second_take_the_next() {
    let stock = WarmStock::new();
    let (old, new) = (sandbox(), sandbox());
    stock.insert(new, tenant(), KEY, 2_000, charge());
    stock.insert(old, tenant(), KEY, 1_000, charge());
    assert_eq!(stock.pick(tenant(), KEY, op(), None), Pick::Taken(old));
    assert_eq!(stock.pick(tenant(), KEY, op(), None), Pick::Taken(new));
    // Both taken: the key holds no idle stock.
    assert_eq!(
        stock.pick(tenant(), KEY, op(), None),
        Pick::NoWarm(NoWarmReason::NoStock)
    );
    // Another key or tenant finds nothing.
    assert_eq!(
        stock.pick(tenant(), "other", op(), None),
        Pick::NoWarm(NoWarmReason::NoStock)
    );
}

#[test]
fn stock_a_probe_holds_answers_stock_held_and_a_kill_claim_is_passed_over() {
    let stock = WarmStock::new();
    let (probed, killed) = (sandbox(), sandbox());
    stock.insert(probed, tenant(), KEY, 1, charge());
    stock.insert(killed, tenant(), KEY, 2, charge());
    stock.claim(&probed, StockClaim::Probe).unwrap();
    stock.claim(&killed, StockClaim::Kill).unwrap();
    assert_eq!(stock.pick(tenant(), KEY, op(), None), Pick::StockHeld);
    // The one comes back, the other does not.
    assert_eq!(stock.counts()[0].1.ready, 1);
    assert_eq!(
        stock.claim(&probed, StockClaim::Kill),
        Err(Some(StockClaim::Probe))
    );
    stock.probed(&probed, 10);
    assert!(matches!(stock.pick(tenant(), KEY, op(), None), Pick::Taken(id) if id == probed));
}

#[test]
fn an_offer_holds_stock_for_its_operation_alone() {
    let stock = WarmStock::new();
    let held = sandbox();
    stock.insert(held, tenant(), KEY, 1, charge());
    let offer = op();
    assert_eq!(stock.hold_for_offer(tenant(), KEY, offer), Some(held));
    // Asking again answers the same sandbox; another operation finds nothing to hold.
    assert_eq!(stock.hold_for_offer(tenant(), KEY, offer), Some(held));
    assert_eq!(stock.hold_for_offer(tenant(), KEY, op()), None);
    // Another operation's take passes it over; the offer's take, naming it, takes it.
    assert_eq!(
        stock.pick(tenant(), KEY, op(), None),
        Pick::NoWarm(NoWarmReason::Held)
    );
    assert_eq!(
        stock.pick(tenant(), KEY, offer, Some(held)),
        Pick::Taken(held)
    );
    assert_eq!(
        stock.offer_sandbox(&offer),
        None,
        "the redemption ends the hold"
    );
}

#[test]
fn a_released_offer_frees_its_stock() {
    let stock = WarmStock::new();
    let held = sandbox();
    stock.insert(held, tenant(), KEY, 1, charge());
    let offer = op();
    stock.hold_for_offer(tenant(), KEY, offer).unwrap();
    assert_eq!(stock.counts()[0].1.held, 1);
    assert_eq!(stock.release_offer(&offer), Some(held));
    assert_eq!(stock.counts()[0].1.ready, 1);
    assert_eq!(stock.pick(tenant(), KEY, op(), None), Pick::Taken(held));
}

#[test]
fn stock_a_kill_ends_is_a_shortfall_of_ended_stock() {
    let stock = WarmStock::new();
    let (killed, offered) = (sandbox(), sandbox());
    stock.insert(killed, tenant(), KEY, 1, charge());
    stock.claim(&killed, StockClaim::Kill).unwrap();
    assert_eq!(
        stock.pick(tenant(), KEY, op(), None),
        Pick::NoWarm(NoWarmReason::Ended)
    );
    // An offer's take naming a sandbox the index no longer holds finds it ended.
    assert_eq!(
        stock.pick(tenant(), KEY, op(), Some(offered)),
        Pick::NoWarm(NoWarmReason::Ended)
    );
    assert_eq!(
        stock.pick(tenant(), "other", op(), Some(offered)),
        Pick::NoWarm(NoWarmReason::Ended)
    );
}

#[test]
fn a_second_delivery_of_a_take_in_flight_is_refused() {
    let stock = WarmStock::new();
    let take = op();
    let guard = stock.begin_take(take).unwrap();
    assert!(stock.begin_take(take).is_none());
    drop(guard);
    assert!(stock.begin_take(take).is_some());
    assert_eq!(stock.takes().0, 2);
}

#[test]
fn the_warm_ceiling_bounds_idle_and_building_stock() {
    let stock = WarmStock::new();
    let ceiling = Charge::new(64, 16_000, 16_384, 1_000_000, 0);
    // A quarter: 4,000 millicores and 4,096 MiB, so two builds of 2 vCPUs and 2 GiB.
    let first = stock
        .reserve_build(sandbox(), tenant(), KEY, charge(), &ceiling, 0.25)
        .unwrap();
    let second = sandbox();
    let building = stock
        .reserve_build(second, tenant(), KEY, charge(), &ceiling, 0.25)
        .unwrap();
    assert!(
        stock
            .reserve_build(sandbox(), tenant(), KEY, charge(), &ceiling, 0.25)
            .is_none()
    );
    // A build that became stock still counts; one that failed gives its room back.
    stock.insert(second, tenant(), KEY, 1, charge());
    drop(building);
    drop(first);
    assert!(
        stock
            .reserve_build(sandbox(), tenant(), KEY, charge(), &ceiling, 0.25)
            .is_some()
    );
}
