use agentrun_guest_wire::RestoreSeed;

use super::*;

const ID: &str = "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978";

fn seed(id: &str, clock: u64) -> RestoreSeed {
    RestoreSeed {
        machine_id: id.to_string(),
        wall_clock_unix_nanos: clock,
    }
}

#[test]
fn a_first_seed_writes_its_machine_id_and_sets_the_clock() {
    let ledger = SeedLedger::new();
    assert_eq!(ledger.restore(), None);
    let plan = ledger.plan(&seed(ID, 100), Some(5000)).unwrap();
    assert_eq!(
        plan,
        SeedPlan {
            restore: ID.to_string(),
            write_machine_id: Some(ID.to_string()),
            set_clock_unix_nanos: Some(100),
            reclaim_min_age_ms: Some(5000),
        }
    );
}

#[test]
fn a_retried_hello_of_the_same_restore_writes_the_machine_id_once() {
    let mut ledger = SeedLedger::new();
    let plan = ledger.plan(&seed(ID, 100), None).unwrap();
    ledger.commit(&plan);
    assert_eq!(ledger.restore(), Some(ID));
    assert_eq!(ledger.seeds(), 1);
    // The same seed again: nothing owed but what is idempotent.
    let again = ledger.plan(&seed(ID, 100), None).unwrap();
    assert_eq!(again.write_machine_id, None);
    assert_eq!(again.set_clock_unix_nanos, None);
    // A later clock of the same restore is set; an earlier one is not.
    let later = ledger.plan(&seed(ID, 200), None).unwrap();
    assert_eq!(later.set_clock_unix_nanos, Some(200));
    ledger.commit(&later);
    let earlier = ledger.plan(&seed(ID, 150), None).unwrap();
    assert_eq!(earlier.set_clock_unix_nanos, None);
    assert_eq!(ledger.seeds(), 1);
}

#[test]
fn a_new_restore_writes_its_own_machine_id_and_clock() {
    let mut ledger = SeedLedger::new();
    let plan = ledger.plan(&seed(ID, 500), None).unwrap();
    ledger.commit(&plan);
    let other = "00000000000000000000000000000001";
    let plan = ledger.plan(&seed(other, 100), None).unwrap();
    assert_eq!(plan.write_machine_id.as_deref(), Some(other));
    assert_eq!(plan.set_clock_unix_nanos, Some(100));
    ledger.commit(&plan);
    assert_eq!(ledger.restore(), Some(other));
    assert_eq!(ledger.seeds(), 2);
}

#[test]
fn a_machine_id_is_32_lowercase_hex_digits_not_all_zero() {
    let ledger = SeedLedger::new();
    for bad in [
        "",
        "4F2C0A9E8B7D4C3A9F1E2D3C4B5A6978",
        "4f2c0a9e-8b7d-4c3a-9f1e-2d3c4b5a6978",
        "4f2c0a9e8b7d4c3a9f1e2d3c4b5a697",
        "4f2c0a9e8b7d4c3a9f1e2d3c4b5a69781",
        "00000000000000000000000000000000",
        "4f2c0a9e8b7d4c3a9f1e2d3c4b5a697g",
    ] {
        assert!(
            matches!(
                ledger.plan(&seed(bad, 1), None),
                Err(Error::MachineId { .. })
            ),
            "{bad}"
        );
    }
}
