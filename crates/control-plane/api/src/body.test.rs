use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use tokio_stream::StreamExt;

use super::*;

fn tenant(n: u64) -> Holder {
    Holder::Tenant(TenantId::from_value(n).unwrap())
}

fn rules(memory: &Arc<BodyMemory>, holder: Holder, limit: usize) -> BodyRules {
    BodyRules {
        limit,
        holder,
        memory: Arc::clone(memory),
        shape: Shape::Public,
    }
}

fn sent(body: impl Into<Body>) -> Request {
    Request::builder()
        .method("POST")
        .uri("/v1/sandboxes")
        .body(body.into())
        .unwrap()
}

/// A body of `chunks` pieces of 64 KiB, which counts the pieces taken from it.
fn pieces(chunks: usize, taken: &Arc<AtomicUsize>) -> Body {
    let taken = Arc::clone(taken);
    Body::from_stream(tokio_stream::iter(0..chunks).map(move |_| {
        taken.fetch_add(1, Ordering::Relaxed);
        Ok::<_, std::io::Error>(Bytes::from(vec![b' '; STEP]))
    }))
}

fn status(error: &ApiError) -> u16 {
    error.public_answer(OperationKind::Other).status.0
}

#[tokio::test]
async fn a_body_holds_its_part_of_the_memory_until_it_is_decoded() {
    let memory = Arc::new(BodyMemory::new(32 << 20));
    let taken = Arc::new(AtomicUsize::new(0));
    let body = read(
        sent(pieces(3, &taken)),
        &rules(&memory, tenant(1), DOCUMENT),
    )
    .await
    .unwrap();
    assert_eq!(body.bytes().len(), 3 * STEP);
    assert_eq!(memory.held(), 3 * STEP);
    drop(body);
    assert_eq!(memory.held(), 0);
    let small = read(sent("{}"), &rules(&memory, tenant(1), SMALL))
        .await
        .unwrap();
    assert_eq!((small.bytes(), memory.held()), (&b"{}"[..], STEP));
}

#[tokio::test]
async fn a_body_past_the_limit_is_not_read_to_its_end() {
    let memory = Arc::new(BodyMemory::new(32 << 20));
    let taken = Arc::new(AtomicUsize::new(0));
    let error = read(
        sent(pieces(1_000, &taken)),
        &rules(&memory, tenant(1), 2 * STEP),
    )
    .await
    .unwrap_err();
    assert_eq!(status(&error), 413);
    assert_eq!(taken.load(Ordering::Relaxed), 3);
    assert_eq!(memory.held(), 0);

    // A length that says so itself is refused before the first byte.
    taken.store(0, Ordering::Relaxed);
    let mut request = sent(pieces(1_000, &taken));
    request
        .headers_mut()
        .insert(header::CONTENT_LENGTH, (1_000 * STEP).into());
    let error = read(request, &rules(&memory, tenant(1), 2 * STEP))
        .await
        .unwrap_err();
    assert_eq!((status(&error), taken.load(Ordering::Relaxed)), (413, 0));
}

#[tokio::test]
async fn one_holder_has_a_quarter_of_the_memory_and_the_others_keep_the_rest() {
    let memory = Arc::new(BodyMemory::new(16 * STEP));
    let taken = Arc::new(AtomicUsize::new(0));
    let held = read(
        sent(pieces(4, &taken)),
        &rules(&memory, tenant(1), DOCUMENT),
    )
    .await
    .unwrap();
    let over = read(sent("{}"), &rules(&memory, tenant(1), SMALL))
        .await
        .unwrap_err();
    assert_eq!(status(&over), 429);
    assert!(agentrun_error::ErrorExt::retry_after(&over).is_some());
    let other = read(sent("{}"), &rules(&memory, tenant(2), SMALL)).await;
    assert!(other.is_ok());
    let nodes = read(
        sent(pieces(4, &taken)),
        &rules(&memory, Holder::Nodes, DOCUMENT),
    )
    .await;
    assert!(nodes.is_ok());
    drop(held);
    assert!(
        read(sent("{}"), &rules(&memory, tenant(1), SMALL))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_full_memory_refuses_every_holder() {
    let memory = Arc::new(BodyMemory::new(4 * STEP));
    let mut held = Vec::new();
    for n in 1..=4 {
        held.push(
            read(sent("{}"), &rules(&memory, tenant(n), SMALL))
                .await
                .unwrap(),
        );
    }
    let error = read(sent("{}"), &rules(&memory, tenant(5), SMALL))
        .await
        .unwrap_err();
    assert_eq!(status(&error), 503);
}

#[tokio::test(start_paused = true)]
async fn a_body_that_does_not_arrive_is_not_waited_for() {
    let memory = Arc::new(BodyMemory::new(32 << 20));
    let started = tokio::time::Instant::now();
    let stuck = tokio_stream::once(Ok::<_, std::io::Error>(Bytes::from_static(b"{")))
        .chain(tokio_stream::pending());
    let error = read(
        sent(Body::from_stream(stuck)),
        &rules(&memory, tenant(1), SMALL),
    )
    .await
    .unwrap_err();
    assert_eq!((status(&error), started.elapsed()), (408, ARRIVES));
    assert_eq!(memory.held(), 0);

    // A trickle is bounded too: a byte does not buy a second.
    let started = tokio::time::Instant::now();
    let (drops, trickle) = tokio::sync::mpsc::channel(1);
    tokio::spawn(async move {
        let one = || Ok::<_, std::io::Error>(Bytes::from_static(b" "));
        while drops.send(one()).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
    });
    let trickle = tokio_stream::wrappers::ReceiverStream::new(trickle);
    let error = read(
        sent(Body::from_stream(trickle)),
        &rules(&memory, tenant(1), SMALL),
    )
    .await
    .unwrap_err();
    assert_eq!((status(&error), started.elapsed()), (408, ARRIVES));
}

#[tokio::test]
async fn a_route_without_a_gate_reads_nothing() {
    let taken = Arc::new(AtomicUsize::new(0));
    let refused = Received::from_request(sent(pieces(2, &taken)), &())
        .await
        .unwrap_err();
    assert_eq!(
        (refused.status().as_u16(), taken.load(Ordering::Relaxed)),
        (500, 0)
    );
}
