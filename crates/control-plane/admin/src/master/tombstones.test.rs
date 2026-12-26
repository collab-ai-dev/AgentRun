use super::*;
use crate::testkit::Rig;

async fn pruned(rig: &Rig, held: Held, answers: Vec<u64>) -> (u64, usize) {
    rig.store.state.lock().prune_answers = answers;
    let before = rig.store.state.lock().prunes;
    let mut memory = PruneMemory::default();
    let pruned = run(&rig.ctx, &mut memory, held).await.unwrap();
    (pruned, rig.store.state.lock().prunes - before)
}

#[tokio::test]
async fn a_prune_asks_again_while_batches_are_full_and_at_most_sixteen_times() {
    let rig = Rig::new();
    let held = rig.hold().await;
    assert_eq!(
        pruned(&rig, held, vec![1_024, 1_024, 952]).await,
        (3_000, 3)
    );
    assert_eq!(pruned(&rig, held, vec![1_024, 0]).await, (1_024, 2));
    let endless = vec![1_024; 40];
    assert_eq!(pruned(&rig, held, endless).await, (16 * 1_024, 16));
}

/// The interval counts from the pass before, whatever it found.
#[tokio::test]
async fn a_prune_follows_the_last_one_after_its_interval() {
    let rig = Rig::new();
    let mut memory = PruneMemory::default();
    let interval = i64::try_from(rig.ctx.settings.tombstone_prune_interval.as_millis()).unwrap();
    let mut prunes = Vec::new();
    for ms in [0, interval - 1, 1, 1] {
        rig.clock.advance(ms);
        let held = rig.hold().await;
        run(&rig.ctx, &mut memory, held).await.unwrap();
        prunes.push(rig.store.state.lock().prunes);
    }
    assert_eq!(prunes, [1, 1, 2, 2]);
}

/// Another worker prunes by then.
#[tokio::test(start_paused = true)]
async fn a_prune_ends_before_the_batch_that_its_tenure_does_not_cover() {
    let rig = Rig::live(crate::config::Settings::default());
    let held = rig.hold().await;
    let left = rig.ctx.tenure.remaining().unwrap();
    rig.store.state.lock().prunes_take = Duration::from_secs(4);
    let (_, batches) = pruned(&rig, held, vec![1_024; 16]).await;
    // One begins at 0, 4, 8 s and so on, while the lease lasts.
    let covered = left.as_millis().div_ceil(4_000);
    assert_eq!(batches as u128, covered);
    assert!((2..16).contains(&batches), "{batches}");
}
