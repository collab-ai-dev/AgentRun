use axum::body::Body;

use super::*;

fn stating(length: usize) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_LENGTH, length.into());
    headers
}

#[tokio::test]
async fn bodies_take_their_part_of_the_memory_while_they_are_held() {
    let memory = BodyMemory(Arc::new(Semaphore::new(Size::Document.bytes() / STEP + 1)));
    // One that does not state its length takes all its route allows.
    let first = memory
        .read(&HeaderMap::new(), Body::from("{}"), Size::Document)
        .await
        .unwrap();
    assert_eq!(&first.bytes[..], b"{}");
    let small = memory
        .read(&stating(2), Body::from("{}"), Size::Document)
        .await
        .unwrap();
    let headers = stating(2);
    let full = memory.read(&headers, Body::from("{}"), Size::Record);
    assert_eq!(full.await.unwrap_err(), Unread::Full);
    // A route without a body takes none of it.
    let none = memory.read(&headers, Body::empty(), Size::Nothing);
    assert!(none.await.unwrap().bytes.is_empty());
    drop(small);
    let again = memory.read(&headers, Body::from("{}"), Size::Record);
    assert!(again.await.is_ok());
    let (status, _) = Unread::Full.answer(Size::Record);
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test(start_paused = true)]
async fn a_body_that_trickles_or_breaks_off_is_given_up() {
    let memory = BodyMemory::default();
    let headers = stating(9);
    let silent = futures_util::stream::pending::<Result<Vec<u8>, std::io::Error>>();
    let read = memory.read(&headers, Body::from_stream(silent), Size::Record);
    assert_eq!(read.await.unwrap_err(), Unread::Late);
    let broken = futures_util::stream::iter([Err::<Vec<u8>, _>(std::io::Error::other("gone"))]);
    let read = memory.read(&headers, Body::from_stream(broken), Size::Record);
    assert_eq!(read.await.unwrap_err(), Unread::Broken);
    // What it took is given back.
    assert_eq!(memory.0.available_permits(), MEMORY / STEP);
}
