use agentrun_internal_api::models::RetiredRunsSettled;

use super::*;
use crate::testkit::{Rig, identity, pass_time};

/// A page as the store answers it.
fn page(ended: u64, waiting: u64, next: Option<&str>) -> RetiredRunsSettled {
    RetiredRunsSettled {
        ended,
        waiting,
        next: next.map(str::to_owned),
        settled: false,
    }
}

fn settled(ended: u64) -> RetiredRunsSettled {
    RetiredRunsSettled {
        settled: true,
        ..page(ended, 0, None)
    }
}

/// `n1` and `n2` are retired, and the store answers `n1`'s pages so.
async fn retired(pages: Vec<RetiredRunsSettled>) -> (Rig, Held) {
    let rig = Rig::new();
    let held = rig.hold().await;
    let mut store = rig.store.state.lock();
    let (one, two) = (identity("n1", 1), identity("n2", 2));
    store.retired.insert(one, pages.into());
    store.retired.insert(two, vec![settled(1)].into());
    drop(store);
    (rig, held)
}

/// What the store was asked: whose page, and after which sandbox.
fn asked(rig: &Rig) -> Vec<(String, Option<String>)> {
    std::mem::take(&mut rig.store.state.lock().settle_calls)
}

fn of(node: &str, after: Option<&str>) -> (String, Option<String>) {
    (node.to_owned(), after.map(str::to_owned))
}

#[tokio::test]
async fn a_round_settles_the_pages_of_each_retired_host_in_turn() {
    let pages = vec![
        page(64, 0, Some("s64")),
        page(60, 4, Some("s128")),
        settled(3),
    ];
    let (rig, held) = retired(pages).await;
    let mut memory = RetiredMemory::default();
    assert_eq!(run(&rig.ctx, &mut memory, held).await.unwrap(), 128);
    let first = [
        of("n1", None),
        of("n1", Some("s64")),
        of("n1", Some("s128")),
    ];
    assert_eq!(asked(&rig), [first.as_slice(), &[of("n2", None)]].concat());
    assert!(memory.nodes.is_empty());
    // Nothing is left: neither the hosts nor their list are read again before its time.
    let held = pass_time(&rig, 5_000).await;
    assert_eq!(run(&rig.ctx, &mut memory, held).await.unwrap(), 0);
    assert!(asked(&rig).is_empty());
    assert_eq!(rig.store.state.lock().retired_reads, 1);
    let held = pass_time(&rig, 25_000).await;
    run(&rig.ctx, &mut memory, held).await.unwrap();
    assert_eq!(rig.store.state.lock().retired_reads, 2);
}

#[tokio::test]
async fn a_round_has_an_end_and_the_next_goes_on_behind_it() {
    let pages = (1..=5).map(|n| page(64, 0, Some(["", "a", "b", "c", "d", "e"][n])));
    let (rig, held) = retired(pages.chain([settled(1)]).collect()).await;
    let mut memory = RetiredMemory::default();
    assert_eq!(run(&rig.ctx, &mut memory, held).await.unwrap(), 256);
    asked(&rig);
    let held = pass_time(&rig, 5_000).await;
    assert_eq!(run(&rig.ctx, &mut memory, held).await.unwrap(), 66);
    let rest = [of("n1", Some("d")), of("n1", Some("e")), of("n2", None)];
    assert_eq!(asked(&rig), rest);
}

/// Its replicas are restored by another step, one after another.
#[tokio::test]
async fn a_host_at_which_something_waits_is_asked_for_again_after_a_minute() {
    let (rig, held) = retired(vec![page(0, 2, None), settled(1)]).await;
    let mut memory = RetiredMemory::default();
    assert_eq!(run(&rig.ctx, &mut memory, held).await.unwrap(), 1);
    asked(&rig);
    for (after_ms, expected) in [(55_000, vec![]), (5_000, vec![of("n1", None)])] {
        let held = pass_time(&rig, after_ms).await;
        run(&rig.ctx, &mut memory, held).await.unwrap();
        assert_eq!(asked(&rig), expected);
    }
    assert!(memory.nodes.is_empty());
}

#[tokio::test]
async fn a_host_that_the_store_refuses_holds_up_no_other_and_a_lost_tenure_ends_nothing() {
    let (rig, held) = retired(vec![]).await;
    let mut memory = RetiredMemory::default();
    // The fake store refuses a host it has no page for.
    assert_eq!(run(&rig.ctx, &mut memory, held).await.unwrap(), 1);
    assert_eq!(asked(&rig), [of("n1", None), of("n2", None)]);
    let (rig, held) = retired(vec![settled(1)]).await;
    let past = Held {
        fence: held.fence + 1,
        ..held
    };
    let mut memory = RetiredMemory::default();
    assert_eq!(run(&rig.ctx, &mut memory, past).await.unwrap(), 0);
    assert!(asked(&rig).is_empty());
}
