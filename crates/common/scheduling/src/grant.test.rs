use super::*;

fn grant() -> AdmissionGrant {
    AdmissionGrant::first(
        OperationId::parse("0190f5a87c3e7d4a9b2c1234567890ab").unwrap(),
        TenantId::parse("abcd1234").unwrap(),
        UnixMs(10_000),
        DomainId::default_domain(),
    )
}

#[test]
fn a_generation_starts_at_one_and_rises() {
    assert!(AdmissionGeneration::new(0).is_err());
    assert_eq!(AdmissionGeneration::FIRST.get(), 1);
    assert_eq!(AdmissionGeneration::FIRST.next().unwrap().get(), 2);
    assert!(AdmissionGeneration::new(u64::MAX).unwrap().next().is_err());
}

#[test]
fn a_readmission_raises_the_generation_and_keeps_the_deadline() {
    let first = grant();
    assert_eq!(first.generation(), AdmissionGeneration::FIRST);
    let second = first.readmit().unwrap();
    assert_eq!(second.generation().get(), 2);
    assert_eq!(second.not_after(), first.not_after());
    assert_eq!(second.domain(), first.domain());
    assert_eq!(second.operation(), first.operation());
    assert_eq!(second.tenant(), first.tenant());
}

#[test]
fn lateness_is_judged_against_the_original_deadline() {
    let grant = grant();
    assert!(!grant.is_late(UnixMs(10_000)));
    assert!(grant.is_late(UnixMs(10_001)));
    assert_eq!(grant.budget_ms(UnixMs(9_000)), 1_000);
    assert_eq!(grant.budget_ms(UnixMs(11_000)), 0);
}
