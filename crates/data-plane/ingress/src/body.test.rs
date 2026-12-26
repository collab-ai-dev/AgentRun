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
    assert!(slot.was_sent());
    assert!(slot.progress().is_complete());
    assert!(!slot.take_back(), "once sent, it is never whole again");
}

fn channel() -> (
    http_body_util::channel::Sender<Bytes, hyper::Error>,
    ClientBody,
) {
    let (sender, body) = http_body_util::Channel::<Bytes, hyper::Error>::new(4);
    (sender, body.boxed_unsync())
}

#[tokio::test]
async fn a_poll_that_finds_no_frame_sends_nothing() {
    let (mut sender, body) = channel();
    let slot = BodySlot::new(body);
    let mut first = slot.lend();
    assert!(!slot.progress().is_complete());
    let polled = std::future::poll_fn(|cx| Poll::Ready(Pin::new(&mut first).poll_frame(cx)));
    assert!(polled.await.is_pending());
    assert!(!slot.was_sent());
    assert!(slot.take_back(), "the client gave no byte yet");
    let second = slot.lend();
    // The first attempt's handle goes late: it ends nothing of the second's.
    drop(first);
    assert!(!slot.progress().is_complete());
    sender
        .send_data(Bytes::from_static(b"whole"))
        .await
        .unwrap();
    drop(sender);
    assert_eq!(&second.collect().await.unwrap().to_bytes()[..], b"whole");
}

#[tokio::test]
async fn one_frame_of_two_takes_the_body_for_good() {
    let (mut sender, body) = channel();
    let slot = BodySlot::new(body);
    let mut lent = slot.lend();
    sender.send_data(Bytes::from_static(b"one")).await.unwrap();
    assert!(lent.frame().await.unwrap().is_ok());
    assert!(slot.was_sent());
    assert!(
        !slot.progress().is_complete(),
        "the second frame is not here"
    );
    drop(lent);
    assert!(slot.progress().is_complete(), "nobody sends the rest");
    assert!(!slot.take_back());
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
    assert!(!slot.was_sent());
    let fresh = slot.lend();
    assert_eq!(&fresh.collect().await.unwrap().to_bytes()[..], b"hello");
}

#[tokio::test]
async fn an_empty_body_ends_without_being_read() {
    let slot = BodySlot::new(empty());
    let lent = slot.lend();
    assert!(lent.is_end_stream());
    assert!(
        !slot.was_sent(),
        "a body that ends at once is not polled by a sender"
    );
    assert!(slot.take_back());
}
