use bytes::Bytes;
use http_body_util::{BodyExt, Empty, Full};

use super::*;

fn full(text: &'static str) -> ClientBody {
    Full::new(Bytes::from_static(text.as_bytes()))
        .map_err(|never| match never {})
        .boxed_unsync()
}

fn empty() -> ClientBody {
    Empty::new().map_err(|never| match never {}).boxed_unsync()
}

#[tokio::test]
async fn an_unread_body_is_taken_back_whole() {
    let slot = BodySlot::new(full("hello"));
    let first = slot.lend();
    assert!(!first.is_end_stream());
    assert_eq!(first.size_hint().exact(), Some(5));
    drop(first);
    assert!(slot.take_back(), "nothing was read");
    let second = slot.lend();
    let bytes = second.collect().await.unwrap().to_bytes();
    assert_eq!(&bytes[..], b"hello");
    assert!(slot.was_read());
    assert_eq!(slot.progress(), 1);
    assert!(!slot.take_back(), "once read, it is never whole again");
}

#[tokio::test]
async fn an_earlier_attempt_reads_an_ended_body_after_the_take_back() {
    let slot = BodySlot::new(full("hello"));
    let stale = slot.lend();
    assert!(slot.take_back());
    assert!(stale.is_end_stream());
    assert_eq!(stale.size_hint().exact(), Some(0));
    let read = stale.collect().await.unwrap().to_bytes();
    assert!(read.is_empty(), "the stale attempt gets nothing");
    assert!(!slot.was_read());
    let fresh = slot.lend();
    assert_eq!(&fresh.collect().await.unwrap().to_bytes()[..], b"hello");
}

#[tokio::test]
async fn an_empty_body_ends_without_being_read() {
    let slot = BodySlot::new(empty());
    let lent = slot.lend();
    assert!(lent.is_end_stream());
    assert!(
        !slot.was_read(),
        "a body that ends at once is not polled by a sender"
    );
    assert!(slot.take_back());
}
