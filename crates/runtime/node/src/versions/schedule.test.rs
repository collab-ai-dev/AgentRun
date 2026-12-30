use super::*;
use crate::versions::testing::version_id;

/// No spread: each wait is its nominal one.
const EVEN: f64 = 0.5;

const SECOND: u64 = 1_000;

fn of(turn: Turn) -> DiskVersionId {
    match turn {
        Turn::Of(version) => version,
        other => panic!("no version has the turn: {other:?}"),
    }
}

/// The tries of a store whose versions end as `outcome` says, for `length_ms` of a clock that
/// jumps to the next turn: who had each, and when.
fn play(
    waiting: &mut Vec<DiskVersionId>,
    schedule: &mut Schedule,
    from_ms: u64,
    length_ms: u64,
    outcome: impl Fn(DiskVersionId, u64) -> Result<(), Failure>,
) -> Vec<(DiskVersionId, u64)> {
    let mut now = from_ms;
    let mut turns = Vec::new();
    while now < from_ms + length_ms {
        match schedule.turn(waiting, now) {
            Turn::Nobody => break,
            Turn::At(at) => {
                assert!(at > now, "a turn that is due now is given");
                now = at;
            }
            Turn::Of(version) => {
                turns.push((version, (now - from_ms) / SECOND));
                match outcome(version, now) {
                    Ok(()) => {
                        schedule.encoded(version);
                        schedule.sent();
                        schedule.ended(version);
                        waiting.retain(|other| *other != version);
                    }
                    Err(failure) => {
                        if failure == Failure::Send {
                            schedule.encoded(version);
                        }
                        now = schedule.failed(version, failure, now, EVEN);
                    }
                }
            }
        }
    }
    turns
}

#[test]
fn one_version_that_cannot_be_encoded_holds_up_no_other() {
    let (bad, second, third) = (version_id(1), version_id(2), version_id(3));
    let mut waiting = vec![bad, second, third];
    let mut schedule = Schedule::default();
    let turns = play(
        &mut waiting,
        &mut schedule,
        0,
        600 * SECOND,
        |version, _| {
            if version == bad {
                Err(Failure::Encode)
            } else {
                Ok(())
            }
        },
    );
    // Three tries, 15 s and 30 s apart; the next two have theirs 15 s later; the bad one comes
    // back after its own wait, which goes on doubling to 300 s.
    let expected = [
        (bad, 0),
        (bad, 15),
        (bad, 45),
        (second, 60),
        (third, 60),
        (bad, 105),
        (bad, 225),
        (bad, 465),
    ];
    assert_eq!(turns, expected);
    assert_eq!(waiting, [bad]);
}

#[test]
fn an_origin_that_is_away_for_a_day_ends_no_upload() {
    let versions: Vec<DiskVersionId> = (1..=4).map(version_id).collect();
    let mut waiting = versions.clone();
    let mut schedule = Schedule::default();
    let day = 86_400 * SECOND;
    let away = play(&mut waiting, &mut schedule, 0, day, |_, _| {
        Err(Failure::Send)
    });
    assert_eq!(waiting, versions);
    // A try each 15 s, and each version has more of them than the one before it: the disk is
    // encoded once for each change of the version that has the turn.
    assert_eq!(away.len(), 5_760);
    let mut encodes: Vec<(DiskVersionId, usize)> = Vec::new();
    for (version, _) in &away {
        match encodes.last_mut() {
            Some((last, tries)) if last == version => *tries += 1,
            _ => encodes.push((*version, 1)),
        }
    }
    let tries: Vec<usize> = encodes.iter().take(6).map(|(_, tries)| *tries).collect();
    assert_eq!(tries, [3, 6, 12, 20, 20, 20]);
    let order: Vec<DiskVersionId> = encodes
        .iter()
        .take(5)
        .map(|(version, _)| *version)
        .collect();
    assert_eq!(
        order,
        [
            versions[0],
            versions[1],
            versions[2],
            versions[3],
            versions[0]
        ]
    );

    // The origin is back: every version is safe at once.
    let back = play(&mut waiting, &mut schedule, day, 3_600 * SECOND, |_, _| {
        Ok(())
    });
    assert_eq!(back.len(), versions.len());
    assert!(back.iter().all(|(_, at)| *at <= 15), "{back:?}");
}

#[test]
fn a_lone_version_keeps_its_turn() {
    let alone = version_id(1);
    let mut schedule = Schedule::default();
    let mut now = 0;
    // It is passed by for nobody, and has the next turn all the same, with what it staged.
    for _ in 0..50 {
        assert_eq!(schedule.turn(&[alone], now), Turn::Of(alone));
        now = schedule.failed(alone, Failure::Send, now, EVEN);
    }
}

#[test]
fn a_store_that_does_not_answer_passes_nobody_by() {
    let (first, second) = (version_id(1), version_id(2));
    let mut schedule = Schedule::default();
    let mut now = 0;
    for _ in 0..100 {
        assert_eq!(of(schedule.turn(&[first, second], now)), first);
        let next = schedule.failed(first, Failure::Wait, now, EVEN);
        assert_eq!(next - now, 15 * SECOND);
        now = next;
    }
    let next = schedule.failed(first, Failure::Operator, now, EVEN);
    assert_eq!(next - now, 300 * SECOND);
    assert_eq!(of(schedule.turn(&[first, second], next)), first);
}

#[test]
fn a_new_version_moves_no_wait_that_a_failure_set() {
    let (failing, new) = (version_id(1), version_id(2));
    let mut schedule = Schedule::default();
    assert_eq!(schedule.wake_at(7), 7);
    schedule.failed(failing, Failure::Encode, 0, EVEN);
    let next = schedule.failed(failing, Failure::Encode, 0, EVEN);
    assert_eq!(schedule.wake_at(1_000), next);
    assert_eq!(schedule.turn(&[failing, new], 1_000), Turn::At(next));
    assert_eq!(schedule.wake_at(next + 5), next + 5);
}

#[test]
fn a_send_that_works_counts_no_failed_encode_away() {
    let (bad, held, good) = (version_id(1), version_id(2), version_id(3));
    let mut schedule = Schedule::default();
    let mut now = 0;
    for _ in 0..3 {
        now = schedule.failed(bad, Failure::Encode, now, EVEN);
    }
    let bad_due = schedule.tries[&bad].due_ms;
    for _ in 0..3 {
        now = schedule.failed(held, Failure::Send, now, EVEN);
    }
    assert_eq!(of(schedule.turn(&[bad, held, good], now)), good);
    schedule.encoded(good);
    schedule.sent();
    schedule.ended(good);
    // The one that only its sends held back is due, and not behind the other any more.
    assert_eq!(of(schedule.turn(&[bad, held], now)), held);
    assert_eq!(schedule.tries[&bad].due_ms, bad_due);
    assert_eq!(schedule.tries[&bad].encodes, 3);
}

#[test]
fn every_wait_is_spread_and_none_is_longer_than_five_minutes() {
    let version = version_id(1);
    for (jitter, first) in [(0.0, 7_500), (0.5, 15_000), (1.0, 22_500)] {
        let mut schedule = Schedule::default();
        assert_eq!(schedule.failed(version, Failure::Encode, 0, jitter), first);
        for _ in 0..40 {
            schedule.encodes += 1;
            let wait = schedule.failed(version, Failure::Encode, 0, jitter);
            assert!(wait <= 300_000, "{wait}");
            assert!(schedule.tries[&version].due_ms <= 300_000);
        }
    }
    let ladder: Vec<u64> = (1..=8).map(|n| doubled(n) / SECOND).collect();
    assert_eq!(ladder, [15, 30, 60, 120, 240, 300, 300, 300]);
}
