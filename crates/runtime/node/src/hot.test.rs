#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::ObjectDigest;
use agentrun_node_channel::records::jobs::JobKind;

use super::*;

const MIB: u64 = 1 << 20;

fn range(seed: u8, size: u64, extents: &[(u64, u64)]) -> HotRange {
    let digest = ObjectDigest::of_bytes(&[seed]);
    HotRange {
        kind: JobKind::Rootfs,
        source: "manifest".to_owned(),
        name: agentrun_artifact_format::ObjectName::Content(digest),
        size,
        extents: extents
            .iter()
            .map(|&(offset, length)| LogicalExtent { offset, length })
            .collect(),
    }
}

fn outcome(ranges: Vec<HotRange>, held_bytes: u64) -> HotOutcome {
    HotOutcome {
        ranges,
        held_bytes,
        cut_bytes: 0,
        fetched_bytes: 0,
        failure: None,
    }
}

fn never(_: Instant) -> bool {
    false
}

#[test]
fn a_chunk_two_entries_name_is_held_once() {
    let now = Instant::now();
    let mut ledger = HotLedger::default();
    let shared = range(1, 10 * MIB, &[(0, MIB)]);
    ledger.filled("a", Vec::new(), &outcome(vec![shared.clone()], 0), now);
    ledger.filled(
        "b",
        Vec::new(),
        &outcome(
            vec![
                range(1, 10 * MIB, &[(MIB / 2, MIB)]),
                range(2, 100, &[(0, 100)]),
            ],
            0,
        ),
        now,
    );
    // 0..1.5 MiB of the first object once, and the short second object.
    assert_eq!(ledger.held_bytes(), MIB + MIB / 2 + 100);
    assert_eq!(ledger.entries()[0].bytes, MIB);
}

#[test]
fn a_job_is_allowed_unless_lost_idle_or_beyond_the_budget() {
    let now = Instant::now();
    let mut ledger = HotLedger::default();
    assert_eq!(ledger.admit("a", MIB, 2 * MIB, now, never), Ok(()));
    ledger.filled(
        "a",
        Vec::new(),
        &outcome(vec![range(1, 10 * MIB, &[(0, MIB)])], 0),
        now,
    );
    // A new key with no room for its cap is refused; a held one is allowed whatever its cap.
    assert_eq!(
        ledger.admit("b", 2 * MIB, 2 * MIB, now, never),
        Err(Refused::Budget)
    );
    assert_eq!(ledger.admit("a", 64 * MIB, 2 * MIB, now, never), Ok(()));
    // A look that finds less than half of what the entry brought in loses it for an hour.
    let lost = ledger.looked(&found(1, Some(0..7)), now);
    assert_eq!((lost[0].key.as_str(), lost[0].here), ("a", 7 * CHUNK));
    assert!(ledger.entries().is_empty());
    assert_eq!(
        ledger.admit("a", MIB, 2 * MIB, now, never),
        Err(Refused::Lost)
    );
    assert_eq!(
        ledger.admit(
            "a",
            MIB,
            2 * MIB,
            now + LOST_FOR + Duration::from_secs(1),
            never
        ),
        Ok(())
    );
}

/// A look that found the object of `seed` in the sparse cache, with the chunks of `runs`.
fn found(
    seed: u8,
    runs: impl IntoIterator<Item = Range<u64>>,
) -> ahash::AHashMap<ObjectName, Here> {
    let name = range(seed, 1, &[]).name;
    let here = Here::Chunks(runs.into_iter().collect());
    [(name, here)].into_iter().collect()
}

#[test]
fn an_entry_costs_what_the_cache_holds_of_it_and_stays_with_half_of_what_it_brought_in() {
    let now = Instant::now();
    let mut ledger = HotLedger::default();
    let ranges = vec![range(1, 10 * MIB, &[(0, MIB), (2 * MIB, MIB)])];
    ledger.filled("a", Vec::new(), &outcome(ranges.clone(), 0), now);
    let named = ledger.named();
    assert_eq!(named.len(), 1);
    let each = MIB / CHUNK;
    assert_eq!(named[0].1, vec![0..each, 2 * each..3 * each]);
    assert_eq!(ledger.held_bytes(), 2 * MIB);
    // Half of it, in runs that cross those asked for.
    let crossing = [each / 2..2 * each + each / 4, 3 * each - each / 4..4 * each];
    assert!(ledger.looked(&found(1, crossing), now).is_empty());
    assert_eq!(ledger.held_bytes(), MIB);
    // What it brought in is what a loss is measured by, and what is withdrawn when it goes.
    assert_eq!(ledger.entries()[0].bytes, 2 * MIB);
    // A look that could not tell of its object changes nothing.
    assert!(ledger.looked(&ahash::AHashMap::new(), now).is_empty());
    assert_eq!(ledger.held_bytes(), MIB);
    // An object held whole in the store is there, and the budget has its bytes back.
    let whole = [(ranges[0].name, Here::Whole)].into_iter().collect();
    assert!(ledger.looked(&whole, now).is_empty());
    assert_eq!((ledger.entries().len(), ledger.held_bytes()), (1, 0));
    let less = each / 2..each + each / 4;
    assert_eq!(ledger.looked(&found(1, Some(less)), now).len(), 1);
}

#[test]
fn a_restart_goes_on_with_what_the_ledger_s_file_keeps() {
    let day = Duration::from_secs(24 * 60 * 60);
    let clock = Clock::now();
    let now = clock.now;
    let mut ledger = HotLedger::default();
    for (key, seed) in [("idle", 1u8), ("used", 2), ("lost", 3)] {
        let bytes = outcome(vec![range(seed, 10 * MIB, &[(0, MIB)])], 0);
        ledger.filled(key, vec![format!("template-{key}")], &bytes, now);
    }
    assert!(ledger.take_changed() && !ledger.take_changed());
    let whole = [1u8, 2].map(|seed| (range(seed, 1, &[]).name, Here::Whole));
    let mut looked: ahash::AHashMap<_, _> = whole.into_iter().collect();
    looked.extend(found(3, None));
    assert_eq!(ledger.looked(&looked, now).len(), 1);
    assert!(ledger.take_changed());
    let started = |name: &str| (name == "template-used").then_some(now + day);
    let bytes = ledger.kept(clock, started).unwrap();

    // Another process reads it ten days later.
    let later = Clock {
        now: now + 10 * day,
        wall: clock.wall + 10 * day,
    };
    let (mut read, starts) = HotLedger::of_kept(&bytes, later).unwrap();
    assert_eq!(read.entries().len(), 2);
    assert_eq!(read.held_bytes(), 2 * MIB, "there until a look");
    let last_start = |names: &[String]| {
        let known = starts.iter().filter(|(name, _)| names.contains(name));
        known.map(|(_, at)| *at).max()
    };
    let gone = read.sweep(later.now, u64::MAX, 10 * day, last_start);
    let why: Vec<_> = gone.iter().map(|g| (g.key.as_str(), g.why)).collect();
    assert_eq!(why, vec![("idle", Gone::Idle)]);
    assert_eq!(gone[0].withdraw.len(), 1);

    // One that reads it at once waits out the hour of what was lost.
    let (mut read, _) = HotLedger::of_kept(&bytes, clock).unwrap();
    assert_eq!(
        read.admit("lost", MIB, u64::MAX, now, never),
        Err(Refused::Lost)
    );
    assert!(HotLedger::of_kept(b"{\"entries\":", clock).is_err());
}

#[test]
fn a_sweep_lets_go_the_underived_the_idle_then_the_longest_unused_beyond_the_budget() {
    let epoch = Instant::now();
    let idle = Duration::from_secs(10 * 24 * 60 * 60);
    let mut ledger = HotLedger::default();
    let starts = |key: &str| vec![format!("template-{key}")];
    for (key, seed) in [("a", 1u8), ("b", 2), ("c", 3), ("d", 4)] {
        ledger.filled(
            key,
            starts(key),
            &outcome(vec![range(seed, 10 * MIB, &[(0, MIB)])], 0),
            epoch,
        );
    }
    let later = epoch + Duration::from_secs(5 * 60);
    ledger.derived(["b", "c", "d"], later);
    let now = epoch + UNDERIVED_FOR;
    // "a" was not derived for ten minutes; "c" started last, "d" before it, "b" never.
    let last_start = |starts: &[String]| match starts[0].as_str() {
        "template-c" => Some(later),
        "template-d" => Some(epoch + Duration::from_secs(60)),
        _ => None,
    };
    let gone = ledger.sweep(now, 2 * MIB, idle, last_start);
    let why: Vec<_> = gone.iter().map(|g| (g.key.as_str(), g.why)).collect();
    assert_eq!(why, vec![("a", Gone::Underived), ("b", Gone::Budget)]);
    assert!(gone.iter().all(|g| g.bytes == MIB && g.withdraw.len() == 1));
    assert_eq!(ledger.held_bytes(), 2 * MIB);

    // Ten days with no start of "d" lets it go as idle; its key is refused until it starts.
    let much_later = epoch + Duration::from_secs(60) + idle;
    ledger.derived(["c", "d"], much_later);
    let gone = ledger.sweep(
        much_later,
        8 * MIB,
        idle,
        |starts: &[String]| match starts[0].as_str() {
            "template-c" => Some(much_later),
            "template-d" => Some(epoch + Duration::from_secs(60)),
            _ => None,
        },
    );
    let why: Vec<_> = gone.iter().map(|g| (g.key.as_str(), g.why)).collect();
    assert_eq!(why, vec![("d", Gone::Idle)]);
    assert_eq!(
        ledger.admit("d", MIB, 8 * MIB, much_later, never),
        Err(Refused::Idle)
    );
    assert_eq!(
        ledger.admit("d", MIB, 8 * MIB, much_later, |at| at <= much_later),
        Ok(())
    );
}

#[test]
fn what_goes_is_withdrawn_less_what_a_kept_entry_names() {
    let now = Instant::now();
    let mut ledger = HotLedger::default();
    ledger.filled(
        "a",
        Vec::new(),
        &outcome(vec![range(1, 10 * MIB, &[(0, 4 * CHUNK)])], 0),
        now,
    );
    ledger.filled(
        "b",
        Vec::new(),
        &outcome(vec![range(1, 10 * MIB, &[(CHUNK, CHUNK)])], 0),
        now + Duration::from_secs(1),
    );
    ledger.derived(["b"], now + UNDERIVED_FOR);
    let gone = ledger.sweep(
        now + UNDERIVED_FOR,
        u64::MAX,
        Duration::MAX,
        |_: &[String]| None,
    );
    assert_eq!(gone.len(), 1);
    let extents: Vec<_> = gone[0].withdraw[0]
        .extents
        .iter()
        .map(|e| (e.offset, e.length))
        .collect();
    assert_eq!(extents, vec![(0, CHUNK), (2 * CHUNK, 2 * CHUNK)]);
}

/// A process runs for weeks: what counts for a template pushed today is today's fill.
#[test]
fn an_idle_span_counts_from_the_first_fill_and_not_from_what_came_before_it() {
    let day = Duration::from_secs(24 * 60 * 60);
    let minute = Duration::from_secs(60);
    let epoch = Instant::now();
    let idle = 10 * day;
    let bytes = outcome(vec![range(1, 10 * MIB, &[(0, MIB)])], MIB);
    // It never started, or it did once and long before this fill.
    for started in [None, Some(epoch + day)] {
        let mut ledger = HotLedger::default();
        let sweep = |ledger: &mut HotLedger, now: Instant| -> Vec<Gone> {
            ledger.derived(["new"], now);
            let gone = ledger.sweep(now, u64::MAX, idle, |_: &[String]| started);
            gone.iter().map(|gone| gone.why).collect()
        };
        let filled = epoch + 12 * day;
        let fill = |ledger: &mut HotLedger, at: Instant| {
            let starts = vec!["template-new".to_owned()];
            ledger.filled("new", starts, &bytes, at);
        };
        fill(&mut ledger, filled);
        assert_eq!(sweep(&mut ledger, filled + minute), []);
        // A later fill of the same renews nothing.
        fill(&mut ledger, filled + 9 * day);
        assert_eq!(sweep(&mut ledger, filled + idle - minute), []);
        let end = filled + idle;
        assert_eq!(sweep(&mut ledger, end), [Gone::Idle]);
        let admitted = |ledger: &mut HotLedger, now| ledger.admit("new", MIB, u64::MAX, now, never);
        assert_eq!(admitted(&mut ledger, end), Err(Refused::Idle));

        // Its template is pushed no more: the next push of it is new.
        assert_eq!(sweep(&mut ledger, end + UNDERIVED_FOR - minute), []);
        assert_eq!(admitted(&mut ledger, end + minute), Err(Refused::Idle));
        let gone = ledger.sweep(end + 2 * UNDERIVED_FOR, u64::MAX, idle, |_: &[String]| None);
        assert!(gone.is_empty());
        assert_eq!(admitted(&mut ledger, end + 2 * UNDERIVED_FOR), Ok(()));
    }
}
