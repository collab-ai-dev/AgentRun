use agentrun_identity::ObjectDigest;

use super::*;

fn object(size: u64) -> ObjectRef {
    ObjectRef::new(ObjectName::Content(ObjectDigest::from_bytes([1; 32])), size)
}

#[test]
fn chunks_count_the_short_last_one() {
    assert_eq!(object(0).chunks(), 0);
    assert_eq!(object(1).chunks(), 1);
    assert_eq!(object(CHUNK).chunks(), 1);
    assert_eq!(object(CHUNK + 1).chunks(), 2);
}

#[test]
fn spans_cover_exactly_the_chunks_a_read_touches() {
    let o = object(10 * CHUNK);
    assert_eq!(o.chunk_span(0, 1), 0..1);
    assert_eq!(o.chunk_span(CHUNK - 1, 2), 0..2);
    assert_eq!(o.chunk_span(CHUNK, CHUNK), 1..2);
    assert_eq!(o.chunk_span(3 * CHUNK + 5, 0), 3..3);
    assert_eq!(o.byte_span(&(1..3)), (CHUNK, 2 * CHUNK));
    let short = object(2 * CHUNK + 100);
    assert_eq!(short.byte_span(&(2..3)), (2 * CHUNK, 100));
    assert_eq!(short.byte_span(&(2..9)), (2 * CHUNK, 100));
}

#[test]
fn only_a_disk_broker_widens() {
    assert!(BrokerKind::Disk.widens());
    assert!(!BrokerKind::Memory.widens());
    assert!(!BrokerKind::Fill.widens());
    assert!(ReadKind::Guest.is_guest());
    assert!(!ReadKind::Fill.is_guest());
}
