#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agentrun_identity::TenantId;

use super::*;
use crate::flat::fixture::chain_id;

fn tenant(n: u64) -> TenantId {
    TenantId::from_value(n).unwrap()
}

fn chains(due: &[Wanted]) -> Vec<ChainIdentity> {
    due.iter().map(|wanted| wanted.chain).collect()
}

#[test]
fn the_most_recently_restored_chain_is_built_first() {
    let builds = Builds::default();
    let now = Instant::now();
    builds.note(chain_id("a"), tenant(1));
    builds.note(chain_id("b"), tenant(1));
    builds.note(chain_id("c"), tenant(1));
    builds.note(chain_id("a"), tenant(2));
    let due = builds.due(now);
    assert_eq!(
        chains(&due),
        vec![chain_id("a"), chain_id("c"), chain_id("b")]
    );
    assert_eq!(due[0].tenant, tenant(2));
}

#[test]
fn a_failed_build_waits_5_minutes_and_a_corrupt_one_6_hours() {
    let builds = Builds::default();
    let now = Instant::now();
    builds.note(chain_id("failed"), tenant(1));
    builds.note(chain_id("corrupt"), tenant(1));
    builds.note(chain_id("waiting"), tenant(1));
    builds.ended(chain_id("failed"), BuildEnd::Failed, now);
    builds.ended(chain_id("corrupt"), BuildEnd::Corrupt, now);
    builds.ended(chain_id("waiting"), BuildEnd::Waiting, now);
    assert_eq!(chains(&builds.due(now)), vec![chain_id("waiting")]);
    let later = now + RETRY_AFTER;
    assert_eq!(
        chains(&builds.due(later)),
        vec![chain_id("waiting"), chain_id("failed")]
    );
    assert_eq!(chains(&builds.due(now + CORRUPT_RETRY_AFTER)).len(), 3);
    assert!(
        !chains(&builds.due(now + CORRUPT_RETRY_AFTER - Duration::from_secs(1)))
            .contains(&chain_id("corrupt"))
    );
}

#[test]
fn a_built_chain_is_no_longer_wanted() {
    let builds = Builds::default();
    builds.note(chain_id("a"), tenant(1));
    builds.ended(chain_id("a"), BuildEnd::Built, Instant::now());
    assert!(builds.is_empty());
    // A chain no one wants ends quietly.
    builds.ended(chain_id("b"), BuildEnd::Failed, Instant::now());
    assert!(builds.is_empty());
}

#[test]
fn past_the_most_wanted_the_least_recently_restored_is_forgotten() {
    let builds = Builds::default();
    for n in 0..=MOST_WANTED {
        builds.note(chain_id(&format!("chain {n}")), tenant(1));
    }
    assert_eq!(builds.len(), MOST_WANTED);
    let due = chains(&builds.due(Instant::now()));
    assert!(!due.contains(&chain_id("chain 0")));
    assert_eq!(due[0], chain_id(&format!("chain {MOST_WANTED}")));
}

#[test]
fn only_the_first_pass_is_the_first() {
    let builds = Builds::default();
    assert!(builds.first_pass());
    assert!(!builds.first_pass());
}

#[test]
fn a_push_s_asked_chains_go_first_then_its_others_then_the_restored() {
    let builds = Builds::default();
    let now = Instant::now();
    builds.note(chain_id("restored"), tenant(1));
    builds.distributed(
        &[(chain_id("pushed"), false), (chain_id("asked"), true)],
        tenant(9),
    );
    let due = builds.due(now);
    assert_eq!(
        chains(&due),
        vec![chain_id("asked"), chain_id("pushed"), chain_id("restored")]
    );
    assert_eq!(due[0].tenant, tenant(9));
    // A restored chain a push names ranks as pushed, and keeps its restore.
    builds.distributed(&[(chain_id("restored"), true)], tenant(9));
    assert_eq!(chains(&builds.due(now)), vec![chain_id("restored")]);
}

#[test]
fn a_push_replaces_the_one_before_and_keeps_a_failed_build_s_wait() {
    let builds = Builds::default();
    let now = Instant::now();
    builds.note(chain_id("restored"), tenant(1));
    builds.distributed(
        &[(chain_id("a"), true), (chain_id("restored"), false)],
        tenant(9),
    );
    builds.ended(chain_id("a"), BuildEnd::Corrupt, now);
    builds.distributed(&[(chain_id("a"), false), (chain_id("b"), false)], tenant(9));
    // "a" still waits out its corrupt build; "restored" is wanted for its restore alone.
    assert_eq!(
        chains(&builds.due(now)),
        vec![chain_id("b"), chain_id("restored")]
    );
    assert_eq!(builds.len(), 3);
    // A chain only a push wanted goes with the push that no longer names it.
    builds.distributed(&[], tenant(9));
    assert_eq!(
        chains(&builds.due(now + CORRUPT_RETRY_AFTER)),
        vec![chain_id("restored")]
    );
}

#[test]
fn a_want_keeps_the_checkpoint_its_last_restore_named() {
    let builds = Builds::default();
    let now = Instant::now();
    builds.distributed(&[(chain_id("pushed"), true)], tenant(1));
    builds.note_beside(chain_id("a"), tenant(1), Path::new("/data-2/snapshots/a"));
    // A note that names no checkpoint keeps the one named before.
    builds.note(chain_id("a"), tenant(2));
    let due = builds.due(now);
    let beside = |tag: &str| {
        due.iter()
            .find(|wanted| wanted.chain == chain_id(tag))
            .unwrap()
            .beside
            .clone()
    };
    assert_eq!(beside("pushed"), None);
    assert_eq!(beside("a"), Some(PathBuf::from("/data-2/snapshots/a")));
}

fn named(generations: &[&str]) -> Vec<GenerationNames> {
    (generations.iter())
        .map(|name| GenerationNames {
            owned: format!("{name}-owned"),
            zero: format!("{name}-zero"),
            data: None,
            index: None,
        })
        .collect()
}

/// A chain that waits for company is not looked at again until it has some.
#[test]
fn a_chain_alone_on_its_base_is_due_again_with_an_image_of_it_or_a_push() {
    let builds = Builds::default();
    let now = Instant::now();
    let due = |builds: &Builds| -> Vec<ChainIdentity> {
        builds.due(now).iter().map(|wanted| wanted.chain).collect()
    };
    let (one, two, other) = (chain_id("one"), chain_id("two"), chain_id("other"));
    builds.note(one, tenant(1));
    assert_eq!(builds.shared(one, &named(&["t", "a"]), 1), None);
    builds.ended(one, BuildEnd::Alone, now);
    builds.note(one, tenant(1));
    assert!(due(&builds).is_empty());

    // One over another base is no company; one over the same base is.
    builds.note(other, tenant(1));
    assert_eq!(builds.shared(other, &named(&["u", "b"]), 1), None);
    builds.note(two, tenant(1));
    assert_eq!(builds.shared(two, &named(&["t", "c"]), 1), Some(1));
    assert_eq!(builds.shared(two, &named(&["t", "c"]), 2), None);
    builds.ended(other, BuildEnd::Alone, now);
    builds.image_of(&named(&["t"]));
    let mut found = due(&builds);
    found.sort_unstable();
    let mut expected = vec![one, two];
    expected.sort_unstable();
    assert_eq!(found, expected);

    // What a push names may be what it stands on.
    builds.distributed(&[], tenant(1));
    assert_eq!(due(&builds).len(), 3);
    builds.ended(other, BuildEnd::Alone, now);
    builds.note_whole(other, tenant(1), Path::new("/checkpoint"));
    assert_eq!(due(&builds).len(), 3);
}

/// Of several checkpoints of one guest the longest beginning is that guest's own: the fewest
/// generations that others share are the template's.
#[test]
fn what_is_shared_is_the_least_that_a_chain_over_it_shares() {
    let builds = Builds::default();
    for (at, generations) in [["t", "a", "b"], ["t", "c", "d"]].iter().enumerate() {
        let chain = chain_id(&format!("older {at}"));
        builds.note(chain, tenant(1));
        builds.shared(chain, &named(generations), 1);
    }
    let newer = chain_id("newer");
    builds.note(newer, tenant(1));
    assert_eq!(builds.shared(newer, &named(&["t", "a", "e"]), 1), Some(1));
}
