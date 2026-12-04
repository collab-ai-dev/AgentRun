use std::convert::Infallible;
use std::future::poll_fn;

use agentrun_metrics::{Registry, TextEncoder};
use http::StatusCode;

use super::*;

#[test]
fn a_uuid_in_any_standard_spelling_is_kept() {
    for text in [
        "0193a1b2-c3d4-7e5f-8607-18293a4b5c6d",
        "0193a1b2c3d47e5f860718293a4b5c6d",
        "0193A1B2-C3D4-7E5F-8607-18293A4B5C6D",
        " 0193a1b2-c3d4-7e5f-8607-18293a4b5c6d ",
    ] {
        let value = HeaderValue::from_str(text).unwrap();
        let (id, inbound) = request_id_from_header(Some(&value));
        assert_eq!(inbound, InboundId::Kept, "{text}");
        assert_eq!(id.to_string(), "0193a1b2c3d47e5f860718293a4b5c6d");
    }
}

#[test]
fn anything_else_is_replaced_by_a_new_uuidv7() {
    let long = "a".repeat(300);
    for value in [
        HeaderValue::from_static("not-a-uuid"),
        HeaderValue::from_static(""),
        HeaderValue::from_str(&long).unwrap(),
        HeaderValue::from_bytes(&[0xff, 0xfe]).unwrap(),
    ] {
        let (id, inbound) = request_id_from_header(Some(&value));
        assert_eq!(inbound, InboundId::Replaced);
        assert_eq!(id.uuid().version(), 7);
    }
    let (id, inbound) = request_id_from_header(None);
    assert_eq!(inbound, InboundId::Minted);
    assert_eq!(id.uuid().version(), 7);
}

#[test]
fn status_classes_cover_every_status() {
    assert_eq!(StatusClass::of(100), StatusClass::Informational);
    assert_eq!(StatusClass::of(0), StatusClass::Informational);
    assert_eq!(StatusClass::of(204), StatusClass::Success);
    assert_eq!(StatusClass::of(308), StatusClass::Redirection);
    assert_eq!(StatusClass::of(429), StatusClass::ClientError);
    assert_eq!(StatusClass::of(503), StatusClass::ServerError);
    assert_eq!(StatusClass::of(999), StatusClass::ServerError);
    assert_eq!(StatusClass::NAMES, &["status_class"]);
    assert_eq!(StatusClass::value(1, 0), "2xx");
}

#[tokio::test]
async fn the_request_id_follows_the_task_and_its_client_calls() {
    assert_eq!(current_request_id(), None);
    let mut headers = HeaderMap::new();
    propagate_request_id(&mut headers);
    assert!(headers.is_empty(), "background work writes nothing");
    assert_eq!(request_id_or_new().uuid().version(), 7);

    let id = RequestId::new_v7();
    let seen = with_request_id(id, async {
        let mut headers = HeaderMap::new();
        propagate_request_id(&mut headers);
        (current_request_id(), headers)
    })
    .await;
    assert_eq!(seen.0, Some(id));
    assert_eq!(
        seen.1.get(REQUEST_ID_HEADER).unwrap().to_str().unwrap(),
        id.to_string()
    );
    assert_ne!(
        request_id_or_new(),
        id,
        "outside the scope a new ID is minted"
    );
}

#[derive(Clone, Copy, Debug, LabelSet)]
enum Event {
    InvalidRequestId,
    Other,
}

impl EdgeEvent for Event {
    const INVALID_REQUEST_ID: Self = Event::InvalidRequestId;
}

static EVENTS: EventSeries<Event, { Event::CARDINALITY }> =
    EventSeries::new(crate::events::EVENTS_TOTAL);

/// An inner service that answers with the status in the request's path and the task's request ID
/// in its body.
#[derive(Clone)]
struct Echo;

impl Service<Request<()>> for Echo {
    type Response = Response<String>;
    type Error = Infallible;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Infallible>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Infallible>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: Request<()>) -> Self::Future {
        let status: u16 = request
            .uri()
            .path()
            .trim_start_matches('/')
            .parse()
            .unwrap();
        let extension = request.extensions().get::<RequestId>().copied();
        Box::pin(async move {
            tokio::task::yield_now().await;
            let current = current_request_id();
            assert_eq!(current, extension);
            let body = current.map(|id| id.to_string()).unwrap_or_default();
            Ok(Response::builder()
                .status(StatusCode::from_u16(status).unwrap())
                .body(body)
                .unwrap())
        })
    }
}

async fn call(service: &mut RequestService<Echo>, request: Request<()>) -> Response<String> {
    poll_fn(|cx| service.poll_ready(cx)).await.unwrap();
    service.call(request).await.unwrap()
}

#[tokio::test]
async fn the_layer_keeps_or_mints_the_id_and_counts_the_answer() {
    static SERIES: RequestSeries = RequestSeries::new();
    static REGISTRY: Registry = Registry::new();
    assert_eq!(REGISTRY.register_collection(&SERIES), 2);
    let mut service = RequestLayer::new(&SERIES, &EVENTS).layer(Echo);

    let kept = "0193a1b2c3d47e5f860718293a4b5c6d";
    let response = call(
        &mut service,
        Request::builder()
            .uri("/200")
            .header(REQUEST_ID_HEADER, kept)
            .body(())
            .unwrap(),
    )
    .await;
    assert_eq!(response.headers().get(REQUEST_ID_HEADER).unwrap(), kept);
    assert_eq!(response.body(), kept);
    assert_eq!(EVENTS.count(Event::InvalidRequestId), 0);

    let response = call(
        &mut service,
        Request::builder()
            .uri("/404")
            .header(REQUEST_ID_HEADER, "garbage")
            .body(())
            .unwrap(),
    )
    .await;
    let minted = response
        .headers()
        .get(REQUEST_ID_HEADER)
        .unwrap()
        .to_str()
        .unwrap();
    assert_ne!(minted, "garbage");
    assert_eq!(response.body(), minted);
    assert_eq!(EVENTS.count(Event::InvalidRequestId), 1);

    let response = call(
        &mut service,
        Request::builder().uri("/503").body(()).unwrap(),
    )
    .await;
    assert!(response.headers().contains_key(REQUEST_ID_HEADER));
    assert_eq!(
        EVENTS.count(Event::InvalidRequestId),
        1,
        "an absent ID is not invalid"
    );
    assert_eq!(EVENTS.count(Event::Other), 0);

    assert_eq!(SERIES.answered(StatusClass::Success), 1);
    assert_eq!(SERIES.answered(StatusClass::ClientError), 1);
    assert_eq!(SERIES.answered(StatusClass::ServerError), 1);
    assert_eq!(SERIES.timed(), 3);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(
        text.contains("agentrun_http_requests_total{status_class=\"4xx\"} 1\n"),
        "{text}"
    );
    assert!(
        text.contains("agentrun_http_request_duration_seconds_count 3\n"),
        "{text}"
    );
    assert!(text.contains("agentrun_http_request_duration_seconds_bucket{le=\"0.001\"}"));
    assert!(format!("{service:?}").contains("RequestService"));
}
