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
    assert!(slot.progress().is_complete());
}

#[tokio::test]
async fn a_small_body_that_went_goes_whole_to_the_next_owner_until_one_has_it() {
    let (mut sender, body) = channel();
    let slot = BodySlot::new(body);
    let mut first = slot.lend();
    sender.send_data(Bytes::from_static(b"one ")).await.unwrap();
    assert!(first.frame().await.unwrap().is_ok());
    assert!(slot.is_whole() && slot.take_back());
    drop(first);
    let mut second = slot.lend();
    assert!(!slot.progress().is_complete());
    assert!(!second.is_end_stream());
    assert_eq!(second.size_hint().lower(), 4);
    sender.send_data(Bytes::from_static(b"two")).await.unwrap();
    drop(sender);
    // The answer of an owner may come before it has the whole body: the rest still goes.
    slot.settle();
    assert!(!slot.is_whole());
    let mut got = Vec::new();
    while let Some(frame) = second.frame().await {
        got.extend_from_slice(&frame.unwrap().into_data().unwrap());
    }
    assert_eq!(got, b"one two");
    assert!(slot.progress().is_complete());
    assert!(!slot.take_back());
}

#[tokio::test]
async fn a_body_in_many_small_pieces_goes_once() {
    let (mut sender, body) = channel();
    let slot = BodySlot::new(body);
    let mut lent = slot.lend();
    for piece in 0..=KEPT_FRAMES {
        assert!(slot.is_whole(), "{piece}");
        sender.send_data(Bytes::from_static(b"a")).await.unwrap();
        assert!(lent.frame().await.unwrap().is_ok());
    }
    assert!(!slot.is_whole());
}

#[tokio::test]
async fn a_body_of_a_known_length_has_it_for_each_owner() {
    let slot = BodySlot::new(full("hello"));
    for _ in 0..3 {
        let lent = slot.lend();
        assert_eq!(lent.size_hint().exact(), Some(5));
        assert_eq!(&lent.collect().await.unwrap().to_bytes()[..], b"hello");
        assert!(slot.take_back());
    }
}

#[tokio::test]
async fn a_large_body_goes_once() {
    let (mut sender, body) = channel();
    let slot = BodySlot::new(body);
    let mut lent = slot.lend();
    let half = Bytes::from(vec![b'a'; KEPT_BYTES / 2]);
    for (frame, whole) in [
        (half.clone(), true),
        (half, true),
        (Bytes::from_static(b"b"), false),
    ] {
        let length = frame.len();
        sender.send_data(frame).await.unwrap();
        let got = lent.frame().await.unwrap().unwrap();
        assert_eq!(got.data_ref().unwrap().len(), length);
        assert_eq!(slot.is_whole(), whole);
    }
    assert!(!slot.take_back());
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
async fn an_attempt_that_ends_early_waits_for_no_more_of_the_body() {
    let (mut sender, body) = channel();
    let slot = BodySlot::new(body);
    let mut lent = slot.lend();
    sender.send_data(Bytes::from_static(b"one")).await.unwrap();
    assert!(lent.frame().await.unwrap().is_ok());
    assert!(
        !slot.progress().is_complete(),
        "the second frame is not here"
    );
    drop(lent);
    assert!(slot.progress().is_complete(), "nobody sends the rest");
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
    let fresh = slot.lend();
    assert_eq!(&fresh.collect().await.unwrap().to_bytes()[..], b"hello");
}

#[tokio::test]
async fn an_empty_body_ends_without_being_read() {
    let slot = BodySlot::new(empty());
    let lent = slot.lend();
    assert!(lent.is_end_stream());
    assert!(slot.take_back());
}
