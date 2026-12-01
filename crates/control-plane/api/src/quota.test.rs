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
