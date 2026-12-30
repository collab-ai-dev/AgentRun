use agentrun_internal_api::models::DiskVersionExpiryAnswer;

use super::*;
use crate::testkit::Rig;

fn page(ended: u64, failed: u64, next: Option<u64>) -> DiskVersionExpiryAnswer {
    DiskVersionExpiryAnswer {
        ended,
        failed,
        next: next.map(|at| DiskVersionExpiryPlace {
            expires_at_ms: at,
            version: format!("version-{at}"),
        }),
    }
}

/// Where each page that was asked for began.
fn asked(rig: &Rig) -> Vec<Option<u64>> {
    let state = rig.store.state.lock();
    let places = state.expiries.iter();
    places
        .map(|request| request.after.as_ref().map(|place| place.expires_at_ms))
        .collect()
}

#[tokio::test]
async fn a_pass_goes_on_behind_each_full_page_also_where_some_cannot_be_ended() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let mut memory = ExpiryMemory::default();
    rig.store.state.lock().expiry_answers = vec![
        page(255, 1, Some(10)),
        page(0, 256, Some(20)),
        page(3, 0, None),
    ];
    assert_eq!(run(&rig.ctx, &mut memory, held).await.unwrap(), 258);
    assert_eq!(asked(&rig), [None, Some(10), Some(20)]);
    let metrics = &rig.ctx.metrics;
    assert_eq!(metrics.disk_versions_expired_total.value(), 258);
    assert_eq!(metrics.disk_version_expiry_failures_total.value(), 257);
    assert_eq!(metrics.disk_version_expiry_behind_seconds.value(), 0);

    // The next pass begins at the front, a minute after this one began.
    let interval = i64::try_from(INTERVAL.as_millis()).unwrap();
    let mut passes = Vec::new();
    for ms in [interval - 1, 1, 1] {
        rig.clock.advance(ms);
        let held = rig.hold().await;
        run(&rig.ctx, &mut memory, held).await.unwrap();
        passes.push(asked(&rig).len());
    }
    assert_eq!(passes, [3, 4, 4]);
    assert_eq!(asked(&rig)[3], None);
}

/// The next round goes on with it at once, and not after a minute.
#[tokio::test(start_paused = true)]
async fn a_pass_that_ran_out_of_time_goes_on_where_it_stopped() {
    let rig = Rig::live(crate::config::Settings::default());
    let held = rig.hold().await;
    let mut memory = ExpiryMemory::default();
    {
        let mut state = rig.store.state.lock();
        state.expiry_answers = (1..=9).map(|at| page(256, 0, Some(at))).collect();
        state.expiries_take = Duration::from_secs(1);
    }
    let pass = run(&rig.ctx, &mut memory, held);
    let cut = tokio::time::timeout(Duration::from_millis(3_500), pass).await;
    assert!(cut.is_err());
    // The fourth page was on its way: asked for again, it ends what is left of it.
    assert!(rig.ctx.metrics.disk_version_expiry_behind_seconds.value() > 0);
    rig.store.state.lock().expiry_answers = vec![page(1, 0, None)];
    assert_eq!(run(&rig.ctx, &mut memory, held).await.unwrap(), 1);
    assert_eq!(asked(&rig)[4], Some(3));
}

/// Another worker ends them by then.
#[tokio::test(start_paused = true)]
async fn a_pass_ends_before_the_page_that_its_tenure_does_not_cover() {
    let rig = Rig::live(crate::config::Settings::default());
    let held = rig.hold().await;
    let left = rig.ctx.tenure.remaining().unwrap();
    {
        let mut state = rig.store.state.lock();
        state.expiry_answers = (1..=40).map(|at| page(256, 0, Some(at))).collect();
        state.expiries_take = Duration::from_secs(4);
    }
    let mut memory = ExpiryMemory::default();
    run(&rig.ctx, &mut memory, held).await.unwrap();
    assert_eq!(asked(&rig).len() as u128, left.as_millis().div_ceil(4_000));
}
