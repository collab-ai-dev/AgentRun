use agentrun_identity::Uuid;

use super::*;
use crate::testkit::key;

fn operation(n: u8) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes([n; 16]))
}

fn memory(quantity: u64) -> ResourceVector {
    ResourceVector::of(&[("memory", quantity)]).unwrap()
}

#[test]
fn claims_sum_until_a_report_reaches_their_revision() {
    let claims = InFlightClaims::new();
    let node = key("node-a", 1);
    claims.claim(&node, operation(1), memory(10), None, UnixMs(0));
    claims.claim(&node, operation(2), memory(5), None, UnixMs(0));
    assert_eq!(claims.sum(&node, UnixMs(1)).get("memory"), 15);
    claims.until_revision(&node, operation(1), 7);
    claims.settle(&node, 6, UnixMs(1));
    assert_eq!(claims.count(&node, UnixMs(1)), 2);
    claims.settle(&node, 7, UnixMs(1));
    // The claim with no revision yet stays.
    assert_eq!(claims.count(&node, UnixMs(1)), 1);
    assert_eq!(claims.sum(&node, UnixMs(1)).get("memory"), 5);
}

#[test]
fn claims_end_on_refusal_detach_and_expiry() {
    let claims = InFlightClaims::new();
    let node = key("node-a", 1);
    let other = key("node-b", 1);
    claims.claim(&node, operation(1), memory(10), None, UnixMs(0));
    claims.claim(&other, operation(2), memory(3), None, UnixMs(0));
    claims.release(&node, operation(1));
    assert!(claims.sum(&node, UnixMs(0)).is_empty());
    assert_eq!(claims.sum(&other, UnixMs(9_999)).get("memory"), 3);
    assert!(claims.sum(&other, UnixMs(10_000)).is_empty());
    claims.settle(&other, 0, UnixMs(10_000));
    assert_eq!(claims.count(&other, UnixMs(0)), 0);
    claims.claim(&other, operation(3), memory(1), None, UnixMs(0));
    claims.forget(&other);
    assert_eq!(claims.count(&other, UnixMs(0)), 0);
}

#[test]
fn stock_taken_counts_until_a_later_state_of_its_node() {
    let claims = InFlightClaims::new();
    let node = key("node-a", 1);
    let other = key("node-b", 1);
    let warm = |text: &str| WarmKeyText::parse(text).unwrap();
    claims.take(&node, warm("k1"), 7, UnixMs(0));
    claims.take(&node, warm("k1"), 8, UnixMs(0));
    claims.take(&node, warm("k2"), 7, UnixMs(0));
    claims.take(&other, warm("k1"), 1, UnixMs(0));
    let taken =
        |node: &NodeKey, key: &str, at: u64| claims.stock_taken(node, &warm(key), UnixMs(at));
    assert_eq!(taken(&node, "k1", 1), 2);
    assert_eq!(taken(&node, "k2", 1), 1);
    // The state the take was counted against does not show it; a later one does.
    claims.settle_takes(&node, 7);
    assert_eq!(taken(&node, "k1", 1), 2);
    claims.settle_takes(&node, 8);
    assert_eq!(taken(&node, "k1", 1), 1);
    assert_eq!(taken(&node, "k2", 1), 0);
    // A node that reports nothing new is not counted short for ever.
    assert_eq!(taken(&node, "k1", 4_999), 1);
    assert_eq!(taken(&node, "k1", 5_000), 0);
    assert_eq!(taken(&other, "k1", 1), 1);
    claims.forget(&other);
    assert_eq!(taken(&other, "k1", 1), 0);
}
