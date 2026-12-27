use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::*;
use crate::test_support::{foreign, provider, sandbox, sibling};

#[test]
fn the_ith_mount_is_at_port_2049_plus_i() {
    assert_eq!(gateway_port(0).unwrap(), 2049);
    assert_eq!(gateway_port(3).unwrap(), 2052);
    assert!(gateway_port(usize::from(u16::MAX)).is_err());
}

#[test]
fn the_options_follow_the_access_and_the_cache() {
    let uncached = nfs_options(false, None);
    assert_eq!(
        uncached,
        "vers=3,hard,nolock,noacl,nosharecache,nodev,nosuid,sync,noac,lookupcache=none"
    );
    let cached_ro = nfs_options(true, Some(LiveCache::DEFAULT));
    assert!(cached_ro.contains(",ro,"));
    assert!(
        cached_ro.ends_with("acregmin=3,acregmax=60,acdirmin=30,acdirmax=60,lookupcache=all,nocto")
    );
    assert!(!cached_ro.split(',').any(|option| option == "noac"));
    assert!(uncached.split(',').any(|option| option == "noac"));
    assert!(nfs_options(false, Some(LiveCache::DEFAULT)).contains("nosharecache"));
}

#[test]
fn a_cached_mount_s_options_follow_its_bound() {
    let long = LiveCache {
        secs: 600,
        lookups: CacheLookups::Positive,
    };
    assert!(
        nfs_options(false, Some(long)).ends_with(
            "acregmin=3,acregmax=600,acdirmin=30,acdirmax=600,lookupcache=positive,nocto"
        )
    );
    // A bound below the defaults' lower bounds starts there too.
    let short = LiveCache {
        secs: 2,
        lookups: CacheLookups::All,
    };
    assert!(
        nfs_options(true, Some(short))
            .ends_with("acregmin=2,acregmax=2,acdirmin=2,acdirmax=2,lookupcache=all,nocto")
    );
}

#[test]
fn a_generation_orders_tenancy_above_execution() {
    let g = |tenancy, execution| {
        RemountGeneration::new(Tenancy(tenancy), ExecutionGeneration(execution))
    };
    assert!(g(1, 9) < g(2, 1), "a restore elsewhere raises the tenancy");
    assert!(g(2, 1) < g(2, 2));
    assert_eq!(g(3, 4).tenancy(), Tenancy(3));
    assert_eq!(g(3, 4).execution(), ExecutionGeneration(4));
}

#[test]
fn a_provider_gives_at_most_its_room() {
    let s3 = provider("s3");
    let room = LiveRoom::new([(s3.clone(), 2)]);
    room.admit(sandbox(), std::slice::from_ref(&s3)).unwrap();
    assert_eq!(room.held(&s3), 1);
    assert_eq!(room.room(&s3), Some(1));
    let error = room
        .admit(sibling(), &[s3.clone(), s3.clone()])
        .unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::CapacityUnavailable)
    );
    assert!(
        error.to_string().contains("s3"),
        "the refusal names the provider"
    );
    assert_eq!(room.held(&s3), 1, "a refusal takes nothing");
    room.admit(sibling(), std::slice::from_ref(&s3)).unwrap();
    assert!(room.check(std::slice::from_ref(&s3)).is_err());
    assert!(room.give_back(&sandbox()));
    assert!(!room.give_back(&sandbox()));
    assert!(room.check(std::slice::from_ref(&s3)).is_ok());
    assert!(room.holds(&sibling()));
}

#[test]
fn an_admission_is_idempotent_per_sandbox() {
    let s3 = provider("s3");
    let room = LiveRoom::new([(s3.clone(), 1)]);
    room.admit(sandbox(), std::slice::from_ref(&s3)).unwrap();
    room.admit(sandbox(), std::slice::from_ref(&s3)).unwrap();
    assert_eq!(room.held(&s3), 1);
    assert!(
        room.admit(sandbox(), &[]).is_err(),
        "another count is a conflict"
    );
    room.admit(foreign(), &[]).unwrap();
    assert!(!room.holds(&foreign()), "no live mount holds no count");
}

#[test]
fn the_places_that_await_a_sandbox_are_its_own_once_it_is_admitted() {
    let (s3, gcs) = (provider("s3"), provider("gcs"));
    let room = LiveRoom::new([(s3.clone(), 1), (gcs.clone(), 1)]);
    room.await_sandbox(sandbox(), std::slice::from_ref(&s3))
        .unwrap();
    assert!(room.admit(sibling(), std::slice::from_ref(&s3)).is_err());
    // It asks for what it has by then, which may be more.
    room.admit(sandbox(), &[gcs.clone(), s3.clone()]).unwrap();
    assert_eq!((room.held(&s3), room.held(&gcs)), (1, 1));
    assert!(!room.end_awaited(&sandbox()), "nothing awaits it any more");
    assert!(room.holds(&sandbox()));
    room.give_back(&sandbox());

    room.await_sandbox(sandbox(), std::slice::from_ref(&s3))
        .unwrap();
    let more = room.admit(sandbox(), &[s3.clone(), s3.clone()]);
    assert!(more.is_err());
    assert_eq!(room.held(&s3), 1, "a refusal leaves what awaited it");
    assert!(room.end_awaited(&sandbox()));
    assert_eq!(room.held(&s3), 0);
}

#[test]
fn an_unregistered_provider_is_infeasible() {
    let room = LiveRoom::new([(provider("s3"), 4)]);
    let error = room.admit(sandbox(), &[provider("gcs")]).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::NodeInfeasible)
    );
    assert_eq!(room.room(&provider("gcs")), None);
}

#[test]
fn a_restart_restores_counts_past_the_limit() {
    let s3 = provider("s3");
    let room = LiveRoom::new([(s3.clone(), 1)]);
    room.restore(sandbox(), std::slice::from_ref(&s3));
    room.restore(sibling(), std::slice::from_ref(&s3));
    room.restore(sibling(), std::slice::from_ref(&s3));
    assert_eq!(room.held(&s3), 2);
    assert_eq!(room.room(&s3), Some(0));
    room.give_back(&sandbox());
    room.give_back(&sibling());
    assert_eq!(room.held(&s3), 0);
}
