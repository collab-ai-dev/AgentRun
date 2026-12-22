use agentrun_identity::{TenantId, Uuid};
use agentrun_scheduling::WarmKeyText;
use proptest::prelude::*;

use super::*;
use crate::testkit::key;

fn operation(n: u8) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes([n; 16]))
}

fn wide(n: u128) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes(n.to_be_bytes()))
}

fn memory(quantity: u64) -> Arc<ResourceVector> {
    Arc::new(ResourceVector::of(&[("memory", quantity)]).unwrap())
}

impl InFlightClaims {
    fn plain(&self, node: &NodeKey, n: u8, quantity: u64, at: u64) {
        self.claim(node, operation(n), memory(quantity), None, UnixMs(at));
    }

    /// The memory claimed at `node`.
    fn asked(&self, node: &NodeKey) -> u64 {
        self.held(node).map_or(0, |held| held.get("memory"))
    }

    /// Whether every kept figure is what the claims add up to.
    fn is_sound(&self) -> bool {
        let mut claims = 0;
        let sums = self.shards.iter().all(|shard| {
            shard.lock().values().all(|at| {
                claims += at.claims.len();
                !at.claims.is_empty() && at.sum == sum_of(&at.claims)
            })
        });
        sums && claims == self.claims.load(Ordering::Acquire)
    }
}

#[test]
fn claims_sum_until_a_report_reaches_their_revision() {
    let claims = InFlightClaims::new();
    let node = key("node-a", 1);
    assert!(claims.is_empty() && claims.held(&node).is_none());
    claims.plain(&node, 1, 10, 0);
    claims.plain(&node, 2, 5, 0);
    assert_eq!(claims.asked(&node), 15);
    claims.until_revision(&node, operation(1), 7);
    claims.settle(&node, 6, UnixMs(1));
    // Another node's count is another count.
    claims.settle(&key("node-b", 1), 9, UnixMs(1));
    assert_eq!(claims.count(&node), 2);
    claims.settle(&node, 7, UnixMs(1));
    // The claim with no revision yet stays.
    assert_eq!((claims.count(&node), claims.asked(&node)), (1, 5));
    claims.release(&node, operation(2));
    assert!(claims.is_empty() && claims.held(&node).is_none());
}

#[test]
fn a_sum_read_before_a_change_stays_what_it_was() {
    let claims = InFlightClaims::new();
    let node = key("node-a", 1);
    let request = memory(4);
    claims.claim(&node, operation(1), Arc::clone(&request), None, UnixMs(0));
    // One claim is its own sum: nothing is copied.
    let alone = claims.held(&node).unwrap();
    assert!(Arc::ptr_eq(&alone, &request));
    claims.plain(&node, 2, 2, 0);
    let both = claims.held(&node).unwrap();
    claims.release(&node, operation(1));
    assert_eq!(
        [&alone, &both].map(|sum| sum.get("memory")),
        [4, 6],
        "a reader keeps what it read"
    );
    assert_eq!(claims.asked(&node), 2);
}

#[test]
fn claims_end_on_refusal_detach_and_expiry() {
    let claims = InFlightClaims::new();
    let node = key("node-a", 1);
    let other = key("node-b", 1);
    claims.plain(&node, 1, 10, 0);
    claims.plain(&other, 2, 3, 0);
    claims.release(&node, operation(1));
    assert_eq!((claims.asked(&node), claims.asked(&other)), (0, 3));
    claims.sweep(UnixMs(9_999));
    assert_eq!(claims.asked(&other), 3);
    claims.sweep(UnixMs(10_000));
    assert!(claims.is_empty());
    claims.plain(&node, 4, 1, 0);
    claims.plain(&other, 3, 1, 0);
    claims.forget(&other);
    assert_eq!((claims.asked(&node), claims.asked(&other)), (1, 0));
}

#[test]
fn each_attempt_of_an_operation_holds_its_own_room() {
    let claims = InFlightClaims::new();
    let (first, second) = (key("node-a", 1), key("node-b", 1));
    // The first node did not answer: it may have the create, and so may the second.
    claims.plain(&first, 1, 4, 0);
    claims.plain(&second, 1, 4, 5);
    assert_eq!((claims.asked(&first), claims.asked(&second)), (4, 4));
    // The late refusal of the first frees nothing of the second.
    claims.release(&first, operation(1));
    assert_eq!((claims.asked(&first), claims.asked(&second)), (0, 4));
    // A claim made again at one node takes the place of the one before.
    claims.plain(&second, 1, 6, 6);
    assert_eq!((claims.count(&second), claims.asked(&second)), (1, 6));
    assert!(claims.is_sound());
}

#[test]
fn a_report_ends_the_claims_of_its_own_incarnation_only() {
    let claims = InFlightClaims::new();
    let (old, new) = (key("node-a", 1), key("node-a", 2));
    for (node, n) in [(&old, 1), (&new, 2)] {
        claims.plain(node, n, 3, 0);
        claims.until_revision(node, operation(n), 1);
    }
    claims.settle(&new, 8, UnixMs(1));
    assert_eq!((claims.asked(&old), claims.asked(&new)), (3, 0));
}

#[test]
fn a_request_that_overflows_the_sum_is_held_beside_it() {
    let claims = InFlightClaims::new();
    let node = key("node-a", 1);
    claims.plain(&node, 1, u64::MAX - 1, 0);
    claims.plain(&node, 2, 5, 0);
    assert_eq!(
        (claims.count(&node), claims.asked(&node)),
        (2, u64::MAX - 1)
    );
    claims.release(&node, operation(2));
    assert_eq!(claims.asked(&node), u64::MAX - 1);
    claims.plain(&node, 2, 5, 0);
    claims.release(&node, operation(1));
    assert_eq!(claims.asked(&node), 5);
}

#[test]
fn past_the_bound_creates_go_out_uncounted() {
    let claims = InFlightClaims::new();
    let nodes: Vec<NodeKey> = (0..256).map(|n| key(&format!("node-{n:03}"), 1)).collect();
    let request = memory(1);
    let operation = |n: usize| wide(n as u128);
    for n in 0..MAX_CLAIMS {
        let node = &nodes[n % nodes.len()];
        claims.claim(node, operation(n), Arc::clone(&request), None, UnixMs(0));
    }
    let over = &nodes[7];
    let before = claims.asked(over);
    claims.claim(over, operation(MAX_CLAIMS), request, None, UnixMs(0));
    assert_eq!(claims.asked(over), before);
    claims.release(over, operation(MAX_CLAIMS));
    assert_eq!(claims.asked(over), before);
    claims.sweep(UnixMs(CLAIM_TTL_MS));
    assert!(claims.is_empty() && claims.is_sound());
}

fn stock(tenant: &str, text: &str) -> StockKey {
    (
        TenantId::parse(tenant).unwrap(),
        WarmKeyText::parse(text).unwrap(),
    )
}

#[test]
fn stock_taken_counts_until_a_later_state_of_its_node() {
    let claims = InFlightClaims::new();
    let node = key("node-a", 1);
    let other = key("node-b", 1);
    let warm = |text: &str| stock("aaaaaaaa", text);
    claims.take(&node, warm("k1"), 7, UnixMs(0));
    claims.take(&node, warm("k1"), 8, UnixMs(0));
    claims.take(&node, warm("k2"), 7, UnixMs(0));
    claims.take(&other, warm("k1"), 1, UnixMs(0));
    let taken =
        |node: &NodeKey, key: &str, at: u64| claims.stock_taken(node, &warm(key), UnixMs(at));
    assert_eq!(taken(&node, "k1", 1), 2);
    assert_eq!(taken(&node, "k2", 1), 1);
    let elsewhere = stock("bbbbbbbb", "k1");
    assert_eq!(claims.stock_taken(&node, &elsewhere, UnixMs(1)), 0);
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

#[test]
fn a_build_is_stock_of_its_tenant_and_key_for_five_seconds() {
    let claims = InFlightClaims::new();
    let node = key("node-a", 1);
    let build = |n: u8, tenant: &str, at: u64| {
        let key = Some(stock(tenant, "k1"));
        claims.claim(&node, operation(n), memory(1), key, UnixMs(at));
    };
    build(1, "aaaaaaaa", 0);
    build(2, "aaaaaaaa", 100);
    build(3, "bbbbbbbb", 0);
    let sent = |tenant: &str, at| claims.stock_sent(&node, &stock(tenant, "k1"), UnixMs(at));
    assert_eq!((sent("aaaaaaaa", 100), sent("bbbbbbbb", 100)), (2, 1));
    assert_eq!((sent("aaaaaaaa", 5_000), sent("bbbbbbbb", 5_000)), (1, 0));
    // The room counts for as long as the claim does.
    assert_eq!(claims.asked(&node), 3);
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Claim(u8, u8, u64),
    Until(u8, u8, u64),
    Release(u8, u8),
    Settle(u8, u64),
    Sweep,
    Forget(u8),
}

fn step() -> impl Strategy<Value = Step> {
    let (node, op, revision) = (0..7u8, 0..20u8, 1..6u64);
    prop_oneof![
        6 => (node.clone(), op.clone(), 1..9u64).prop_map(|(n, o, q)| Step::Claim(n, o, q)),
        3 => (node.clone(), op.clone(), revision.clone()).prop_map(|(n, o, r)| Step::Until(n, o, r)),
        2 => (node.clone(), op).prop_map(|(n, o)| Step::Release(n, o)),
        2 => (node.clone(), revision).prop_map(|(n, r)| Step::Settle(n, r)),
        1 => Just(Step::Sweep),
        1 => node.prop_map(Step::Forget),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn the_kept_sums_are_the_sums_of_the_claims(steps in prop::collection::vec(step(), 1..200)) {
        let claims = InFlightClaims::new();
        let nodes: Vec<NodeKey> = (0..7).map(|n| key(&format!("node-{n}"), 1)).collect();
        let node = |n: u8| &nodes[usize::from(n)];
        let mut now = 0;
        for step in steps {
            now += 400;
            match step {
                Step::Claim(n, op, quantity) => claims.plain(node(n), op, quantity, now),
                Step::Until(n, op, revision) => {
                    claims.until_revision(node(n), operation(op), revision);
                }
                Step::Release(n, op) => claims.release(node(n), operation(op)),
                Step::Settle(n, revision) => claims.settle(node(n), revision, UnixMs(now)),
                Step::Sweep => claims.sweep(UnixMs(now)),
                Step::Forget(n) => claims.forget(node(n)),
            }
            prop_assert!(claims.is_sound(), "after {step:?}");
        }
    }
}

#[test]
fn threads_that_claim_release_and_settle_at_once_leave_the_account_right() {
    let claims = InFlightClaims::new();
    let nodes: Vec<NodeKey> = (0..40).map(|n| key(&format!("node-{n:02}"), 1)).collect();
    std::thread::scope(|scope| {
        for thread in 0..8u64 {
            let (claims, nodes) = (&claims, &nodes);
            scope.spawn(move || {
                for n in 0..3_000u64 {
                    let node = &nodes[((n * 7 + thread) % 40) as usize];
                    let operation = wide(u128::from(thread) << 64 | u128::from(n));
                    claims.claim(node, operation, memory(1 + n % 5), None, UnixMs(n));
                    let _ = claims.held(node);
                    if n % 3 == 0 {
                        claims.until_revision(node, operation, n);
                        claims.settle(node, n, UnixMs(n));
                    }
                    claims.release(node, operation);
                }
            });
        }
    });
    assert!(claims.is_empty() && claims.is_sound());
}
