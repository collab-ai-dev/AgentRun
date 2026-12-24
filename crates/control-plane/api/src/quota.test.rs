use std::time::Duration;

use agentrun_cp_derived::{DerivedConfig, MemoryBackend};
use agentrun_error::OperationKind;

use super::*;
use crate::clock::ManualClock;
use crate::testkit::{TENANT, policy};

fn gate() -> (MemoryBackend, ManualClock, QuotaGate) {
    let memory = MemoryBackend::new(0);
    let clock = ManualClock::new(1_000);
    let counter = QuotaCounter::new(
        Arc::new(AnyBackend::Memory(memory.clone())),
        DerivedConfig::api_server("cp"),
    )
    .unwrap();
    let gate = QuotaGate::new(counter, Arc::new(clock.clone()));
    (memory, clock, gate)
}

fn approx(limit: u64, margin: u64, degrade: RedisDegradeMode) -> TenantPolicy {
    TenantPolicy {
        quota_mode: QuotaMode::Approx,
        quota_limit: limit,
        quota_margin: margin,
        redis_degrade: degrade,
        local_bucket_capacity: 2,
        local_refill_per_second: 1.0,
        ..policy(TENANT, 1, false)
    }
}

fn tenant() -> TenantId {
    TenantId::parse(TENANT).unwrap()
}

fn code(error: ApiError) -> PublicCode {
    error.public_answer(OperationKind::Create).code
}

#[tokio::test]
async fn a_tenant_with_no_approximate_quota_is_never_charged() {
    let (memory, _, gate) = gate();
    let charge = gate.acquire(tenant(), &policy(TENANT, 1, false)).await;
    assert_eq!(charge.unwrap(), Charge::Nothing);
    assert_eq!(memory.quota("cp:quota:tenant01"), None);
}

#[tokio::test]
async fn a_full_counter_answers_quota_exceeded_and_a_release_makes_room() {
    let (memory, _, gate) = gate();
    let terms = approx(1, 1, RedisDegradeMode::FailClosed);
    let first = gate.acquire(tenant(), &terms).await.unwrap();
    assert_eq!(first, Charge::Held(tenant()));
    let second = gate.acquire(tenant(), &terms).await.unwrap();
    let full = gate.acquire(tenant(), &terms).await.unwrap_err();
    assert_eq!(code(full), PublicCode::QuotaExceeded);
    assert_eq!(memory.quota("cp:quota:tenant01").unwrap().used, 2);
    gate.release(second).await;
    gate.release(Charge::Nothing).await;
    assert_eq!(memory.quota("cp:quota:tenant01").unwrap().used, 1);
    let again = gate.acquire(tenant(), &terms).await.unwrap();
    assert_eq!(again, Charge::Held(tenant()));
}

#[tokio::test]
async fn without_the_derived_state_fail_closed_refuses_retryably() {
    let (memory, _, gate) = gate();
    memory.fail_next(1);
    let refused = gate
        .acquire(tenant(), &approx(5, 0, RedisDegradeMode::FailClosed))
        .await
        .unwrap_err();
    let answer = refused.public_answer(OperationKind::Create);
    assert_eq!(answer.code, PublicCode::Internal);
    assert!(answer.retryable);
}

#[tokio::test]
async fn without_the_derived_state_a_local_bucket_admits_and_refills() {
    let (memory, clock, gate) = gate();
    let terms = approx(5, 0, RedisDegradeMode::LocalRateLimit);
    memory.fail_next(3);
    assert_eq!(
        gate.acquire(tenant(), &terms).await.unwrap(),
        Charge::Nothing
    );
    assert_eq!(
        gate.acquire(tenant(), &terms).await.unwrap(),
        Charge::Nothing
    );
    let spent = gate.acquire(tenant(), &terms).await.unwrap_err();
    assert_eq!(code(spent), PublicCode::QuotaExceeded);
    // One token comes back each second.
    clock.advance_ms(1_000);
    memory.fail_next(1);
    assert_eq!(
        gate.acquire(tenant(), &terms).await.unwrap(),
        Charge::Nothing
    );
    // Nothing was charged to the counter while it did not answer.
    assert_eq!(memory.quota("cp:quota:tenant01"), None);
}

/// A placement step whose creates end when a test says so.
#[derive(Debug, Default)]
struct Ends {
    ended: tokio::sync::Notify,
    /// Nobody will ever know.
    unknown: bool,
}

impl Placer for Ends {
    fn place(
        &self,
        _request: agentrun_cp_placement::engine::PlaceRequest,
        _wait: Duration,
    ) -> crate::transport::BoxFuture<'_, agentrun_cp_placement::delivered::Delivery> {
        unreachable!("nothing is placed")
    }

    fn ended(&self, _operation: OperationId) -> crate::transport::BoxFuture<'_, bool> {
        Box::pin(async {
            if !self.unknown {
                self.ended.notified().await;
            }
            !self.unknown
        })
    }

    fn is_ready(&self) -> bool {
        true
    }

    fn set_terms(&self, _: &[(TenantId, agentrun_scheduling::TenantTerms)]) -> Result<()> {
        Ok(())
    }
}

/// A charge of a create that no node may start 31 s from now on, and what counts it.
async fn charged(ends: Ends) -> (MemoryBackend, Arc<QuotaGate>, Arc<Ends>, Charged) {
    let (memory, _, gate) = gate();
    let (gate, ends) = (Arc::new(gate), Arc::new(ends));
    let terms = approx(9, 0, RedisDegradeMode::FailClosed);
    let charged = Charged::new(
        Arc::clone(&gate),
        Arc::clone(&ends) as Arc<dyn Placer>,
        OperationId::new_create(),
        tokio::time::Instant::now() + Duration::from_secs(31),
        gate.acquire(tenant(), &terms).await.unwrap(),
    );
    (memory, gate, ends, charged)
}

fn used(memory: &MemoryBackend) -> u64 {
    memory.quota("cp:quota:tenant01").unwrap().used
}

#[tokio::test(start_paused = true)]
async fn a_placed_create_keeps_its_charge_and_one_that_left_nothing_gives_it_back() {
    let (memory, _, _, charged) = charged(Ends::default()).await;
    charged.keep();
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(used(&memory), 1);

    let (memory, gate, _, charged) = self::charged(Ends::default()).await;
    charged.give_back().await;
    assert_eq!(used(&memory), 0);
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(
        (used(&memory), gate.waiting.load(Ordering::Relaxed)),
        (0, 0)
    );
}

/// A create nobody waits for, or whose end is in doubt, gives its charge back once nothing it
/// sent can have a sandbox: when that is known, else when no node may start it any more.
#[tokio::test(start_paused = true)]
async fn a_charge_let_go_waits_for_the_end_of_its_create() {
    let (memory, gate, ends, charged) = charged(Ends::default()).await;
    drop(charged);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(
        (used(&memory), gate.waiting.load(Ordering::Relaxed)),
        (1, 1)
    );
    ends.ended.notify_one();
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert_eq!(
        (used(&memory), gate.waiting.load(Ordering::Relaxed)),
        (0, 0)
    );

    for unknown in [false, true] {
        let ends = Ends {
            unknown,
            ..Ends::default()
        };
        let (memory, _, _, charged) = self::charged(ends).await;
        drop(charged);
        tokio::time::sleep(Duration::from_millis(30_999)).await;
        assert_eq!(used(&memory), 1);
        tokio::time::sleep(Duration::from_millis(2)).await;
        assert_eq!(used(&memory), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn the_charges_that_wait_are_bounded() {
    let (memory, gate, _, charged) = charged(Ends::default()).await;
    gate.waiting.store(CHARGES_WAITING, Ordering::Relaxed);
    drop(charged);
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(used(&memory), 1, "left to the reconcile");
    assert_eq!(gate.waiting.load(Ordering::Relaxed), CHARGES_WAITING);
}
