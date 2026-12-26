#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_fact_wire::RosterView;
use agentrun_fact_wire::TenantDictionary;
use agentrun_identity::{SandboxId, TenantId};

use super::*;

fn tag() -> NodeTag {
    NodeTag::from_value(42).unwrap()
}

fn tenant(n: u64) -> TenantId {
    TenantId::from_value(100 + n).unwrap()
}

fn entry(key: u128, tenant: TenantId, seq: u64, state: u8) -> FeedEntry {
    let canonical = CanonicalRosterEntry {
        sandbox_key: key,
        tenant,
        execution: [7; 16],
        tenancy: 0,
        roster_seq: seq,
        state,
        expiry_bucket: 600,
        birth_tag: tag(),
    };
    FeedEntry {
        hash: canonical.hash(),
        canonical,
    }
}

fn feed() -> RosterFeed {
    RosterFeed {
        state: Mutex::new(FeedState::default()),
        changed: Notify::new(),
    }
}

/// The keys an incremental delta upserted and removed.
fn applied(outcome: &agentrun_fact_wire::RosterOutcome) -> (Vec<u128>, Vec<u128>) {
    let agentrun_fact_wire::RosterOutcome::Applied { upserted, removed } = outcome else {
        panic!("not applied: {outcome:?}");
    };
    let keys = |entries: &[agentrun_fact_wire::RosterEntry]| {
        entries.iter().map(|e| e.canonical.sandbox_key).collect()
    };
    (keys(upserted), keys(removed))
}

fn change(feed: &RosterFeed, seq: u64, key: u128, entry: Option<FeedEntry>) {
    feed.state
        .lock()
        .pending
        .insert(seq, Pending { key, entry });
}

/// A consumer's view of the feed, through the wire.
struct View {
    view: RosterView,
    tenants: TenantDictionary,
    ordinals: TenantOrdinals,
    cursor: Option<u64>,
}

impl View {
    fn new() -> Self {
        View {
            view: RosterView::new(tag()),
            tenants: TenantDictionary::tenants(),
            ordinals: TenantOrdinals::default(),
            cursor: None,
        }
    }

    fn follow(&mut self, feed: &RosterFeed) -> Option<agentrun_fact_wire::RosterOutcome> {
        let delta = feed
            .delta(self.cursor, tag(), &mut self.ordinals)
            .unwrap()?;
        self.cursor = Some(delta.to_seq);
        Some(self.view.apply(&delta, &mut self.tenants).unwrap())
    }
}

#[test]
fn every_live_state_has_its_roster_number_and_an_ended_row_none() {
    use NodeState as S;
    let numbers: Vec<_> = NodeState::ALL
        .iter()
        .map(|state| state_number(*state))
        .collect();
    // Who reads a roster and who holds the row agree on what a finished restore looks like.
    for state in S::ALL.iter().copied() {
        assert_eq!(
            state_number(state).is_some_and(agentrun_fact_wire::shows_finished_restore),
            state.shows_finished_restore(),
            "{state}"
        );
    }
    // The whole table: a number that changes is another contract, and 12 is reserved.
    let table = [
        (S::Creating, 1),
        (S::Restoring, 2),
        (S::Running, 3),
        (S::Snapshotting, 4),
        (S::Pausing, 5),
        (S::Paused, 6),
        (S::Resuming, 7),
        (S::Forking, 8),
        (S::RollingBack, 9),
        (S::Killing, 10),
        (S::Archiving, 11),
        (S::Quarantined, 13),
        (S::Warm, 14),
    ];
    for (state, number) in table {
        assert_eq!(state_number(state), Some(number), "{state}");
    }
    assert_eq!(state_number(S::Ended), None);
    assert_eq!(numbers.len(), table.len() + 1, "a state without a row here");
}

#[test]
fn stock_no_caller_holds_is_shown_under_one_number_once_it_is_built() {
    use NodeState as S;
    for state in S::ALL.iter().copied() {
        let shown = shown_state(state, true);
        match state {
            S::Creating | S::Restoring | S::Ended => assert_eq!(shown, state_number(state)),
            _ => assert_eq!(shown, Some(14), "{state}"),
        }
        assert_eq!(shown_state(state, false), state_number(state), "{state}");
    }
}

#[test]
fn the_expiry_bucket_rounds_up_to_600_seconds() {
    assert_eq!(bucket_of(i64::MAX, false), 0);
    assert_eq!(
        bucket_of(1_800_000_000_000, true),
        0,
        "a node may pause it alone"
    );
    assert_eq!(bucket_of(1_800_000_000_000, false), 1_800_000_000);
    assert_eq!(bucket_of(1_800_000_000_001, false), 1_800_000_600);
    assert_eq!(bucket_of(1_799_999_999_000, false), 1_800_000_000);
    assert_eq!(bucket_of(0, false), 0);
    assert_eq!(bucket_of(1_200_000, false), 1_200);
    assert_eq!(bucket_of(1_201_000, false), 1_800);
    // The largest deadlines there are never wrap into the past.
    for below in 1..=3_600_000 {
        let deadline = i64::MAX - below;
        if below % 599_999 == 1 {
            assert!(bucket_of(deadline, false) >= deadline / 1_000, "{below}");
        }
    }
}

#[test]
fn a_change_waits_for_the_cursor_before_a_stream_sees_it() {
    let feed = feed();
    let mut view = View::new();
    assert!(matches!(
        view.follow(&feed),
        Some(agentrun_fact_wire::RosterOutcome::Reset { .. })
    ));
    change(&feed, 5, 1, Some(entry(1, tenant(0), 5, 3)));
    change(&feed, 6, 2, Some(entry(2, tenant(1), 6, 3)));
    feed.advance(5);
    assert_eq!(applied(&view.follow(&feed).unwrap()), (vec![1], vec![]));
    assert!(feed.has_pending());
    assert!(view.follow(&feed).is_none(), "nothing past the cursor");
    feed.advance(6);
    assert!(feed.newer_than(Some(5)));
    view.follow(&feed).unwrap();
    assert_eq!(view.view.len(), 2);
    assert_eq!(view.view.digest(), feed.digest().1);
}

#[test]
fn a_removal_and_a_replace_fold_into_the_digest() {
    let feed = feed();
    let mut view = View::new();
    change(&feed, 1, 1, Some(entry(1, tenant(0), 1, 3)));
    change(&feed, 2, 2, Some(entry(2, tenant(0), 2, 3)));
    feed.advance(2);
    view.follow(&feed).unwrap();
    change(&feed, 3, 1, Some(entry(1, tenant(0), 3, 6)));
    change(&feed, 4, 2, None);
    feed.advance(4);
    assert_eq!(applied(&view.follow(&feed).unwrap()), (vec![1], vec![2]));
    assert_eq!(view.view.len(), 1);
    assert_eq!(view.view.entries().next().unwrap().canonical.state, 6);
    assert_eq!(view.view.digest(), feed.digest().1);
}

#[test]
fn an_older_change_of_a_sandbox_never_replaces_a_newer_one() {
    let feed = feed();
    change(&feed, 9, 1, Some(entry(1, tenant(0), 9, 6)));
    feed.advance(9);
    feed.state.lock().apply(
        4,
        Pending {
            key: 1,
            entry: Some(entry(1, tenant(0), 4, 3)),
        },
    );
    let state = feed.state.lock();
    assert_eq!(state.entries[&1].canonical.state, 6);
}

#[test]
fn a_stream_below_the_journal_s_low_water_mark_is_reset() {
    let feed = feed();
    let mut view = View::new();
    view.follow(&feed);
    let total = JOURNAL_CAPACITY as u64 + 10;
    for seq in 1..=total {
        let key = u128::from(seq);
        change(&feed, seq, key, Some(entry(key, tenant(seq % 3), seq, 3)));
    }
    feed.advance(total);
    assert_eq!(feed.state.lock().journal.len(), JOURNAL_CAPACITY);
    let outcome = view.follow(&feed).unwrap();
    assert!(matches!(
        outcome,
        agentrun_fact_wire::RosterOutcome::Reset { .. }
    ));
    assert_eq!(view.view.len(), JOURNAL_CAPACITY + 10);
    assert_eq!(view.view.digest(), feed.digest().1);
}

/// The journal holds the changes after its mark: a stream that stands at the mark misses none.
#[test]
fn a_stream_at_the_mark_is_given_its_changes_and_one_below_it_the_whole_roster() {
    let feed = feed();
    let (mut at, mut below) = (View::new(), View::new());
    below.follow(&feed);
    let last = JOURNAL_CAPACITY as u64 + 1;
    change(&feed, 1, 1, Some(entry(1, tenant(0), 1, 3)));
    feed.advance(1);
    at.follow(&feed);
    for seq in 2..=last {
        let key = u128::from(seq);
        change(&feed, seq, key, Some(entry(key, tenant(0), seq, 3)));
    }
    feed.advance(last);
    assert_eq!(feed.state.lock().low_water, 1);
    let (upserted, _) = applied(&at.follow(&feed).unwrap());
    assert_eq!(upserted.len(), JOURNAL_CAPACITY);
    assert!(matches!(
        below.follow(&feed).unwrap(),
        agentrun_fact_wire::RosterOutcome::Reset { .. }
    ));
    assert_eq!(at.view, below.view);
}

#[test]
fn a_sandbox_that_changes_often_takes_one_place_in_the_journal() {
    let feed = feed();
    let mut view = View::new();
    view.follow(&feed);
    let last = 3 * JOURNAL_CAPACITY as u64;
    for seq in 1..=last {
        // One sandbox changes always, a second one once.
        let key = if seq == 7 { 2 } else { 1 };
        change(&feed, seq, key, Some(entry(key, tenant(0), seq, 3)));
        feed.advance(seq);
    }
    assert_eq!(feed.state.lock().journal.len(), 2);
    let (mut upserted, removed) = applied(&view.follow(&feed).unwrap());
    upserted.sort_unstable();
    assert_eq!((upserted, removed), (vec![1, 2], Vec::new()));
}

#[test]
fn a_reset_binds_the_tenants_again_and_names_a_foreign_birth_tag() {
    let feed = feed();
    let mut foreign = entry(3, tenant(2), 1, 3);
    foreign.canonical.birth_tag = NodeTag::from_value(7).unwrap();
    foreign.hash = foreign.canonical.hash();
    change(&feed, 1, 3, Some(foreign));
    feed.advance(1);
    let mut ordinals = TenantOrdinals::default();
    ordinals.ordinal(tenant(9)).unwrap();
    let delta = feed.delta(None, tag(), &mut ordinals).unwrap().unwrap();
    assert!(delta.reset);
    assert_eq!(
        delta.tenants.len(),
        1,
        "a reset starts the dictionary again"
    );
    assert_eq!(delta.tenants[0].ordinal, 0);
    assert_eq!(
        delta.upserts[0].node_tag,
        NodeTag::from_value(7).unwrap().to_string()
    );
    assert_eq!(delta.count, 1);
    let sandbox = SandboxId::new(tenant(2), 3, tag());
    assert_eq!(delta.upserts[0].sandbox_key, sandbox.id().to_be_bytes());
}

/// Tenants come and go for longer than the stream has ordinals: the delta that finds none left is
/// a reset, and the stream goes on.
#[test]
fn a_stream_that_named_more_tenants_than_it_has_ordinals_is_reset_and_goes_on() {
    // 512 sandboxes at a time, each of a tenant of its own.
    const EACH: u64 = 512;
    let feed = feed();
    let mut view = View::new();
    view.follow(&feed);
    let (mut resets, mut seq) = (0, 0);
    for step in 0..300u64 {
        for n in step * EACH..(step + 1) * EACH {
            seq += 1;
            let made = entry(u128::from(n), tenant(n), seq, 3);
            change(&feed, seq, u128::from(n), Some(made));
            if let Some(gone) = n.checked_sub(EACH) {
                seq += 1;
                change(&feed, seq, u128::from(gone), None);
            }
        }
        feed.advance(seq);
        if let Some(agentrun_fact_wire::RosterOutcome::Reset { .. }) = view.follow(&feed) {
            resets += 1;
        }
        assert_eq!(view.view.digest(), feed.digest().1, "after step {step}");
        assert_eq!(view.view.len(), 512);
    }
    assert_eq!(resets, 2, "one for each dictionary that filled");
}

/// A sandbox's row under a run, as a write at `seq` leaves it: its deadline in Unix seconds.
fn row(key: u128, seq: u64, state: u8, deadline_secs: i64) -> FeedEntry {
    let mut row = entry(key, tenant(0), seq, state);
    row.canonical.expiry_bucket = bucket_of(deadline_secs * 1_000, false);
    row.hash = row.canonical.hash();
    row
}

/// Commits the writes of one row in turn from `before`; answers the last sequence.
fn writes(feed: &RosterFeed, before: &mut FeedEntry, rows: &[(u8, i64)]) -> u64 {
    for (state, deadline) in rows {
        let seq = before.canonical.roster_seq + 1;
        let after = row(before.canonical.sandbox_key, seq, *state, *deadline);
        feed.record(seq, after.canonical.sandbox_key, Some(*before), Some(after));
        *before = after;
    }
    before.canonical.roster_seq
}

/// A feed with one running sandbox whose run ends at `deadline_secs`, and a stream that has it.
fn followed(deadline_secs: i64) -> (RosterFeed, View, FeedEntry) {
    let feed = feed();
    let first = row(1, 1, 3, deadline_secs);
    feed.record(1, 1, None, Some(first));
    feed.advance(1);
    let mut view = View::new();
    view.follow(&feed).unwrap();
    (feed, view, first)
}

#[tokio::test]
async fn a_touch_inside_one_bucket_sends_nothing_and_wakes_no_stream() {
    let (feed, mut view, mut last) = followed(601);
    let published = feed.digest();
    let changed = feed.changed().notified();
    tokio::pin!(changed);
    changed.as_mut().enable();
    let hidden = METRICS.node_roster_writes_total.get(RosterWrite::False);
    let touches: Vec<(u8, i64)> = (0..100).map(|n| (3, 602 + n)).collect();
    let cursor = writes(&feed, &mut last, &touches);
    feed.advance(cursor);
    assert!(METRICS.node_roster_writes_total.get(RosterWrite::False) >= hidden + 100);
    assert_eq!(feed.digest(), published);
    assert!(!feed.has_pending());
    assert!(!feed.newer_than(view.cursor));
    assert!(view.follow(&feed).is_none());
    let woken = std::time::Duration::from_millis(20);
    assert!(tokio::time::timeout(woken, changed).await.is_err());
}

#[test]
fn a_deadline_that_crosses_two_buckets_is_sent_twice() {
    // Ten renewals of 100 s, from a deadline at 300 s to one at 1,300 s.
    let (feed, mut view, mut last) = followed(300);
    let mut sent = Vec::new();
    for deadline in (400..=1_300).step_by(100) {
        let cursor = writes(&feed, &mut last, &[(3, deadline)]);
        feed.advance(cursor);
        if view.follow(&feed).is_some() {
            sent.push(deadline);
        }
        let held = view.view.entries().next().unwrap().canonical;
        assert_eq!(held.expiry_bucket, bucket_of(deadline * 1_000, false));
        assert_eq!(view.view.digest(), feed.digest().1);
    }
    assert_eq!(sent, [700, 1_300]);
}

#[test]
fn a_change_after_hidden_writes_is_one_entry_and_a_new_stream_agrees() {
    let (feed, mut view, mut last) = followed(300);
    let cursor = writes(
        &feed,
        &mut last,
        &[(3, 310), (3, 320), (3, 330), (3, 340), (3, 350), (6, 350)],
    );
    feed.advance(cursor);
    let Some(agentrun_fact_wire::RosterOutcome::Applied { upserted, removed }) = view.follow(&feed)
    else {
        panic!("the change is a delta of its own");
    };
    assert_eq!((upserted.len(), removed.len()), (1, 0));
    assert_eq!(view.view.entries().next().unwrap().canonical.state, 6);
    // Hidden writes after it: a stream that opens now holds the same set.
    let cursor = writes(&feed, &mut last, &[(6, 360), (6, 370)]);
    feed.advance(cursor);
    let mut new = View::new();
    new.follow(&feed).unwrap();
    for view in [&view, &new] {
        assert_eq!(view.view.digest(), feed.digest().1);
        assert_eq!(view.view.len(), 1);
    }
    // The end of a row whose last writes were hidden goes out, and its removal after does not.
    let ended = last.canonical.roster_seq + 1;
    feed.record(ended, 1, Some(last), None);
    feed.record(ended + 1, 1, None, None);
    feed.advance(ended + 1);
    for view in [&mut view, &mut new] {
        view.follow(&feed).unwrap();
        assert!(view.view.is_empty());
        assert!(view.follow(&feed).is_none());
    }
    assert_eq!(feed.digest().0, ended);
}

#[test]
fn the_removal_of_a_sandbox_that_is_not_there_sends_nothing() {
    let (feed, mut view, last) = followed(300);
    let published = feed.digest();
    let next = last.canonical.roster_seq + 1;
    feed.record(next, 9, None, None);
    assert!(!feed.has_pending());
    feed.advance(next);
    assert_eq!(feed.digest(), published, "the cursor and the digest stand");
    assert!(view.follow(&feed).is_none());
}

#[test]
fn a_sandbox_made_and_ended_between_two_deltas_is_only_removed() {
    let (feed, mut view, _) = followed(300);
    feed.record(5, 2, None, Some(row(2, 5, 3, 300)));
    feed.record(6, 2, Some(row(2, 5, 3, 300)), None);
    feed.advance(6);
    let delta = feed
        .delta(view.cursor, tag(), &mut view.ordinals)
        .unwrap()
        .unwrap();
    assert!(!delta.reset && delta.upserts.is_empty());
    assert_eq!(delta.removed, [2u128.to_be_bytes().to_vec()]);
}
