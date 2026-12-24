use axum::body::to_bytes;

use super::*;
use crate::error::{OverloadedSnafu, StaleCopiesSnafu};

fn rows(path: &str, method: &str) -> Vec<(CallName, &'static Route)> {
    let here = |(_, route): &(CallName, &'static Route)| route.path == path;
    CallName::all()
        .filter(|row| here(row) && row.1.method == method)
        .collect()
}

/// The route and the last parameter a request with `last` reaches.
fn picked(path: &str, method: &str, last: &str) -> (Option<&'static str>, String) {
    let mut params = vec![("id".to_owned(), last.to_owned())];
    let row = pick(&rows(path, method), &mut params);
    (row.map(|(_, route)| route.name), params.remove(0).1)
}

#[test]
fn a_verb_leaves_the_id_it_follows() {
    let path = "/internal/v1/artifacts/{artifact_id}";
    let reached = |last| picked(path, "POST", last);
    assert_eq!(reached("a:seal"), (Some("seal_artifact"), "a".to_owned()));
    assert_eq!(reached("a:ready"), (Some("ready_artifact"), "a".to_owned()));
    // What is no verb of the path stays with the ID, and no route without a verb takes it.
    assert_eq!(reached("a:melt"), (None, "a:melt".to_owned()));
    assert_eq!(reached("a"), (None, "a".to_owned()));
    let read = picked(path, "GET", "a:seal");
    assert_eq!(read, (Some("get_artifact"), "a:seal".to_owned()));
    // Only the last colon parts a verb.
    assert_eq!(reached("a:b:seal").1, "a:b");
}

async fn body_of(answer: Response) -> InternalError {
    let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
    boundary::from_slice(&body).unwrap()
}

#[tokio::test]
async fn an_error_answers_its_code_and_when_to_ask_again() {
    let overloaded = OverloadedSnafu.build();
    let answer = error(&overloaded);
    assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.headers()[header::RETRY_AFTER], "1");
    let body = body_of(answer).await;
    assert!(body.retryable && body.code == InternalErrorCode::Internal);

    let answer = error(&bad_request("a limit"));
    assert_eq!(answer.status(), StatusCode::BAD_REQUEST);
    assert!(answer.headers().get(header::RETRY_AFTER).is_none());
    assert_eq!(body_of(answer).await.message, "a limit");

    let answer = refused(StatusCode::PAYLOAD_TOO_LARGE, "long");
    assert_eq!(answer.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        body_of(answer).await.code,
        InternalErrorCode::InvalidRequest
    );
}

#[test]
fn an_answer_carries_its_mark_and_its_tag() {
    let answer = Reply::json(StatusCode::OK, &[1, 2])
        .unwrap()
        .with_mark(TEMPLATE_MARK_HEADER, Some(7))
        .tagged(&FeedMark::new("ab", 9))
        .into_response();
    assert_eq!(answer.headers()[TEMPLATE_MARK_HEADER], "7");
    assert_eq!(answer.headers()[header::ETAG], "\"ab.9\"");
    assert_eq!(answer.headers()[header::CONTENT_TYPE], "application/json");
    let answer = Reply::empty(StatusCode::NO_CONTENT).with_mark(TEMPLATE_MARK_HEADER, None);
    let answer = answer.into_response();
    assert!(answer.headers().is_empty(), "{:?}", answer.headers());
}

/// A commit whose copies a round took answers their names, and a root is no object.
#[test]
fn a_commit_of_taken_copies_names_the_objects() {
    use crate::backend::sqlite::SqliteDatabase;
    use crate::backend::{Database, ManualClock};
    let clock = std::sync::Arc::new(ManualClock::new(1));
    let db = SqliteDatabase::open_in_memory(clock).unwrap();
    let store = Store::new(Database::Sqlite(db), crate::CallBounds::default());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_time()
        .build()
        .unwrap();
    let named = runtime.block_on(store.work(CallName::INTERNAL, |running| {
        let call = Call {
            running,
            role: AccessRole::ApiServer,
            params: Vec::new(),
            query: axum::http::Uri::from_static("/x"),
            query_read: Cell::new(false),
            headers: HeaderMap::new(),
            body: Bytes::new(),
        };
        call.commit(
            |objects| objects,
            |_tx| {
                let objects = vec!["sha256:a".to_owned(), "roots/sha256:b.c".to_owned()];
                StaleCopiesSnafu { objects }.fail()
            },
        )
    }));
    assert_eq!(&named.unwrap().body[..], br#"["sha256:a"]"#);
}
