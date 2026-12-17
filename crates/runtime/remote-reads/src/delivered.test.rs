use std::sync::Arc;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use bytes::Bytes;

use super::{Delivered, served};
use crate::flight::Flight;
use crate::object::CHUNK;

fn name(n: u8) -> ObjectName {
    ObjectName::Content(ObjectDigest::from_bytes([n; 32]))
}

/// A flight of chunks 1 and 2 that delivered its first chunk.
fn flight(id: u64) -> Arc<Flight> {
    let flight = Arc::new(Flight::new(id, 1..3, CHUNK, 2 * CHUNK, true, None));
    flight.deliver(CHUNK, Bytes::from(vec![7u8; CHUNK as usize]));
    flight
}

#[test]
fn a_held_set_is_in_reach_only_inside_its_serve_and_is_kept_after() {
    let mut delivered = Delivered::default();
    delivered.push(name(1), flight(1));
    delivered.push(name(1), flight(1));
    assert_eq!(delivered.len(), 1, "a flight is held once");
    assert!(served(&name(1), |_| ()).is_none());
    let found = delivered.serve(|| {
        let mut buf = vec![0u8; 10];
        (
            served(&name(1), |flights| flights[0].copy_kept(CHUNK, &mut buf)),
            served(&name(2), |_| ()).is_none(),
        )
    });
    assert_eq!(
        found,
        (Some(10), true),
        "only the object's flights are served"
    );
    assert!(served(&name(1), |_| ()).is_none(), "the serve ended");
    assert_eq!(delivered.len(), 1, "the set is kept after its serve");
    // A serve that panics still ends.
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        delivered.serve(|| panic!("a read that panics"))
    }));
    assert!(unwound.is_err());
    assert!(served(&name(1), |_| ()).is_none());
    assert_eq!(delivered.len(), 1);
}

#[test]
fn a_withdrawn_run_fetches_nothing_and_copies_nothing() {
    let held = flight(3);
    let mut delivered = Delivered::default();
    delivered.push(name(3), Arc::clone(&held));
    assert!(delivered.fetches(&name(3), 1));
    assert!(delivered.fetches(&name(3), 2));
    assert!(!delivered.fetches(&name(3), 3));
    assert!(!delivered.fetches(&name(4), 1));
    let mut other = Delivered::default();
    other.push(name(4), flight(4));
    delivered.join(other);
    assert_eq!(delivered.len(), 2);
    held.withdraw();
    assert!(!delivered.fetches(&name(3), 1));
    let mut buf = vec![0u8; 10];
    assert_eq!(held.copy_kept(CHUNK, &mut buf), 0);
    assert_eq!(
        held.copy_out(CHUNK, &mut buf),
        10,
        "the flight still holds them"
    );
}
