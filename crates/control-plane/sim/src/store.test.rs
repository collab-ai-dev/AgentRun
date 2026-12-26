use agentrun_internal_api::models::{InternalErrorCode, ReapLeaseClaim};

use std::time::Duration;

use super::*;
use crate::Simulation;
use crate::exec::poll_once;
use crate::workload::{SimConfig, Workload};

fn store() -> SimStore {
    SimStore::open(SimClock::new(), SimRng::new(1)).unwrap()
}

fn claim(store: &SimStore, holder: &str) -> CallResult<ReapLease> {
    poll_once(store.claim_tenure(
        "cell",
        &ReapLeaseClaim {
            holder: holder.to_owned(),
            lease_ttl_secs: 15,
            release: None,
        },
    ))
    .unwrap()
}

#[test]
fn the_tenure_is_the_stores_and_its_holders_are_logged() {
    let store = store();
    let lease = claim(&store, "a").unwrap();
    assert_eq!(lease.holder, "a");
    let other = claim(&store, "b").unwrap();
    assert_eq!(
        other.holder, "a",
        "another holder is answered the current one"
    );
    store
        .clock()
        .advance_to(agentrun_scheduling::UnixMs(crate::time::EPOCH_MS + 16_000));
    let taken = claim(&store, "b").unwrap();
    assert_eq!(taken.holder, "b");
    assert!(taken.fence > lease.fence);
    let log = store.log();
    assert_eq!(log.calls, 3);
    assert_eq!(log.tenures.len(), 3);
}

#[test]
fn an_outage_refuses_every_call_before_its_transaction() {
    let store = store();
    store.set_faults(StoreFaults {
        outage: true,
        ..StoreFaults::default()
    });
    let refused = claim(&store, "a").unwrap_err();
    assert_eq!(refused.status(), Some(503));
    assert!(refused.answered());
    store.set_faults(StoreFaults::default());
    // Nothing was written: the first real claim starts the tenure at fence 1.
    assert_eq!(claim(&store, "a").unwrap().fence, 1);
    assert_eq!(store.log().refused, 1);
}

#[test]
fn a_lost_reply_commits_and_answers_nothing() {
    let store = store();
    store.set_faults(StoreFaults {
        lost_reply_ppm: 1_000_000,
        ..StoreFaults::default()
    });
    let lost = claim(&store, "a").unwrap_err();
    assert!(lost.unknown());
    store.set_faults(StoreFaults::default());
    let lease = claim(&store, "a").unwrap();
    assert_eq!(
        lease.fence, 1,
        "the lost claim committed: a renewal keeps its fence"
    );
    assert_eq!(store.log().lost, 1);
}

#[test]
fn a_refusal_carries_the_routes_error_body() {
    let store = store();
    let missing =
        poll_once(store.anchor("ar1-aaaaaaaa-0000000000000000000000001-00000001")).unwrap();
    assert!(missing.unwrap_err().is(InternalErrorCode::NotFound));
}

#[test]
fn tenants_register_under_the_runs_ids_and_policies_and_profiles_land() {
    let store = store();
    let id = TenantId::from_value(12345).unwrap();
    let record = store.register_tenant("tenant-0", id).unwrap();
    assert_eq!(record.tenant_id, id.to_string());
    assert_eq!(
        store.register_tenant("tenant-0", id).unwrap(),
        record,
        "a repeat answers the record"
    );
    let read = poll_once(store.policy_snapshot(None)).unwrap().unwrap();
    assert!(matches!(read, PolicyRead::Changed(_)));
}

/// The digest of what a run did, on SQLite or on the PostgreSQL at `store_url`.
fn digest(workload: Workload, store_url: Option<String>) -> String {
    let mut config = SimConfig::of(workload, 5);
    config.load = Duration::from_secs(5);
    config.settle = Duration::from_secs(30);
    config.check_every_step = false;
    config.servers.store_url = store_url;
    let report = Simulation::new(config).unwrap().run().unwrap();
    assert!(report.passed(), "{report}");
    report.digest
}

#[test]
fn a_run_on_postgresql_is_the_run_on_sqlite() {
    let Ok(url) = std::env::var("AGENTRUN_TEST_POSTGRES_URL") else {
        eprintln!("not run: AGENTRUN_TEST_POSTGRES_URL names no PostgreSQL database");
        return;
    };
    for workload in [Workload::Store, Workload::Deadline] {
        assert_eq!(digest(workload, None), digest(workload, Some(url.clone())));
    }
}
