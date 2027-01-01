use agentrun_identity::ObjectDigest;

use bytes::Bytes;

use super::*;
use crate::object::CHUNK;
use crate::source::SourceKind;

fn object(n: u8, size: u64) -> ObjectRef {
    ObjectRef::new(ObjectName::Content(ObjectDigest::from_bytes([n; 32])), size)
}

fn flight(id: u64, run: Range<u64>) -> Arc<Flight> {
    let (start, len) = (run.start * CHUNK, (run.end - run.start) * CHUNK);
    Arc::new(Flight::new(id, run, start, len, false, None))
}

#[test]
fn every_reader_of_a_content_has_its_one_entry() {
    let contents = Contents::default();
    let first = contents.join(&object(1, 100));
    let second = contents.join(&object(1, 100));
    assert!(Arc::ptr_eq(&first, &second));
    // Another size is not the same content, and neither is another name.
    assert!(!Arc::ptr_eq(&first, &contents.join(&object(1, 101))));
    assert!(!Arc::ptr_eq(&first, &contents.join(&object(2, 100))));
    // An entry goes with its last holder.
    let gone = Arc::downgrade(&first);
    drop(first);
    assert!(gone.upgrade().is_some());
    drop(second);
    assert!(gone.upgrade().is_none());
}

#[test]
fn the_map_drops_the_entries_that_nobody_holds() {
    let contents = Contents::default();
    let kept = contents.join(&object(0, 1));
    for size in 2..10_000 {
        drop(contents.join(&object(0, size)));
    }
    let held = contents.map.lock().entries.len();
    assert!(held <= SWEPT_FROM + 1, "{held}");
    assert!(Arc::ptr_eq(&kept, &contents.join(&object(0, 1))));
}

#[test]
fn a_look_is_told_of_the_flights_that_left_since_and_of_no_other() {
    let entry = ObjectEntry::default();
    let (a, b) = (flight(1, 0..4), flight(2, 8..12));
    entry.lock().insert(&a);
    entry.lock().insert(&b);
    assert_eq!(entry.lock().covering(3).map(|f| f.id()), Some(1));
    assert!(entry.lock().covering(4).is_none());
    let ids = |span: Range<u64>| -> Vec<u64> {
        (entry.lock().meeting(&span).iter())
            .map(|f| f.id())
            .collect()
    };
    assert_eq!(ids(3..9), [2, 1]);
    assert_eq!(ids(4..8), [0; 0]);

    let before = entry.released();
    assert!(entry.release(&a));
    assert!(!entry.release(&a), "it left once");
    assert_eq!(entry.released(), before + 1);
    {
        let flights = entry.lock();
        assert!(flights.left_since(before, &(3..5)));
        assert!(!flights.left_since(before, &(4..20)));
        assert!(!flights.left_since(before + 1, &(0..4)));
    }
    // A withdrawn flight left too, and its waiters are told.
    assert!(entry.withdraw(&(11..12)).is_empty());
    assert!(b.is_withdrawn());
    assert!(entry.lock().left_since(before, &(8..9)));
    // Past what is remembered nothing can be told: the read looks again.
    for id in 0..RELEASED_KEPT as u64 {
        let next = flight(10 + id, 100..101);
        entry.lock().insert(&next);
        entry.release(&next);
    }
    assert!(entry.lock().left_since(before, &(50..51)));
    assert!(!entry.lock().left_since(before + 2, &(50..51)));
}

#[test]
fn each_slow_reader_keeps_its_own_trigger() {
    let entry = ObjectEntry::default();
    let trigger = |at: u64| Trigger {
        at,
        from: at + 16,
        window: 16,
    };
    assert_eq!(entry.fire(&(0..1)), None);
    entry.arm(trigger(0), 2);
    entry.arm(trigger(100), 2);
    assert_eq!(entry.fire(&(16..17)), None);
    // A read that begins before the window and ends in it reached it.
    entry.arm(trigger(40), 3);
    assert_eq!(entry.fire(&(38..40)), None);
    assert_eq!(entry.fire(&(38..41)), Some(trigger(40)));
    assert_eq!(entry.fire(&(115..116)), Some(trigger(100)));
    assert_eq!(entry.fire(&(115..116)), None, "it fires once");
    assert_eq!(entry.fire(&(0..1)), Some(trigger(0)));
    // Past the most that is kept the oldest goes.
    for at in [0, 100, 200] {
        entry.arm(trigger(at), 2);
    }
    assert_eq!(entry.fire(&(0..1)), None);
    assert_eq!(entry.fire(&(200..201)), Some(trigger(200)));
}

#[test]
fn an_entry_keeps_as_many_streams_as_its_readers_need() {
    let contents = Contents::default();
    let rules = WindowRules {
        first: 16,
        max: 256,
        streams: 8,
        slack: 4,
    };
    let entry = contents.join(&object(1, 100));
    assert_eq!(entry.rules(rules).streams, 8);
    let _second = contents.join(&object(1, 100));
    assert_eq!(entry.rules(rules).streams, 16);
    entry.leave();
    assert_eq!(entry.rules(rules), rules);
}

/// Only the source that brought every byte of a span is held to have, and only for a flight that left
/// lately.
#[tokio::test(start_paused = true)]
async fn an_entry_tells_who_alone_brought_a_span() {
    let entry = ObjectEntry::default();
    let admitted = |bucket: bool| {
        SourceId::Admitted(if bucket {
            SourceKind::ObjectStorage
        } else {
            SourceKind::Registry
        })
    };
    let one = flight(1, 4..8);
    entry.lock().insert(&one);
    let start = 4 * CHUNK;
    let bytes = Bytes::from(vec![1u8; CHUNK as usize]);
    for chunk in 0..4 {
        let source = admitted(chunk < 3);
        let at = start + chunk * CHUNK;
        assert_eq!(
            one.deliver_counted(at, bytes.clone(), &source, |_| {}),
            CHUNK
        );
    }
    let now = tokio::time::Instant::now();
    assert_eq!(
        entry.brought(&(start..start + 10), now),
        None,
        "still fetched"
    );
    assert!(entry.release(&one));
    let brought = |from: u64, to: u64, now| entry.brought(&(start + from..start + to), now);
    assert_eq!(brought(100, 3 * CHUNK, now), Some(admitted(true)));
    assert_eq!(brought(3 * CHUNK, 4 * CHUNK, now), Some(admitted(false)));
    assert_eq!(brought(2 * CHUNK, 4 * CHUNK, now), None);
    assert_eq!(brought(3 * CHUNK, 5 * CHUNK, now), None);
    let later = now + BLAMED_FOR + std::time::Duration::from_millis(1);
    assert_eq!(brought(0, 10, later), None);
}
