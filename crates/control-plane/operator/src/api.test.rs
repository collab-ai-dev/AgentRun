use std::time::Duration;

use super::*;

#[test]
fn a_success_decodes_and_an_empty_body_is_none() {
    let ok: ApiResult<Option<serde_json::Value>> = decode_answer(200, None, br#"{"a":1}"#);
    assert_eq!(ok.unwrap().unwrap()["a"], 1);
    let empty: ApiResult<Option<serde_json::Value>> = decode_answer(204, None, b"");
    assert_eq!(empty.unwrap(), None);
}

#[test]
fn a_refusal_reads_its_body_and_its_wait() {
    let body = br#"{"code":"capacity_unavailable","message":"full","retryable":true,"request_id":"0190e1f0-0000-7000-8000-000000000000","retry_after_ms":2500}"#;
    let e = decode_answer::<serde_json::Value>(503, None, body).unwrap_err();
    assert_eq!(e.requeue(), Duration::from_millis(2500));
    let ApiError::Refused {
        code, retryable, ..
    } = &e
    else {
        panic!("refused");
    };
    assert_eq!(*code, Some(ErrorCode::CapacityUnavailable));
    assert!(retryable);
    let header = decode_answer::<serde_json::Value>(429, Some(Duration::from_secs(3)), b"not json")
        .unwrap_err();
    assert_eq!(header.requeue(), Duration::from_secs(3));
}

fn answer(status: u16, code: &str, retryable: bool) -> ApiError {
    let body = serde_json::json!({
        "code": code,
        "message": "m",
        "retryable": retryable,
        "request_id": "0190e1f0-0000-7000-8000-000000000000",
    });
    let body = body.to_string();
    decode_answer::<serde_json::Value>(status, None, body.as_bytes()).unwrap_err()
}

#[test]
fn only_the_api_says_that_a_sandbox_is_not_there() {
    assert!(answer(404, "not_found", false).absent());
    assert!(answer(410, "gone", false).absent());
    let proxy = decode_answer::<serde_json::Value>(404, None, b"no such route").unwrap_err();
    assert!(!proxy.absent());
    assert_eq!(proxy.requeue(), Duration::from_secs(10));
    let none = ApiError::Transport("x".to_owned());
    assert_eq!(none.requeue(), Duration::from_secs(10));
}

#[test]
fn a_create_is_settled_by_a_refusal_that_names_its_outcome() {
    for (status, code) in [
        (400, "invalid_request"),
        (404, "not_found"),
        (422, "sandbox_not_ready"),
        (429, "quota_exceeded"),
        (503, "capacity_unavailable"),
    ] {
        assert!(answer(status, code, false).settles_a_create(), "{code}");
    }
    for (status, code) in [
        (500, "create_outcome_ambiguous"),
        (500, "internal"),
        (503, "owner_unavailable"),
    ] {
        assert!(!answer(status, code, false).settles_a_create(), "{code}");
    }
    let proxy = decode_answer::<serde_json::Value>(502, None, b"bad gateway").unwrap_err();
    assert!(!proxy.settles_a_create());
    assert!(!ApiError::Transport("reset".to_owned()).settles_a_create());
}

/// Reads one request, head and body, and answers it with `body`.
async fn one_exchange(listener: tokio::net::TcpListener, body: String) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut request = Vec::new();
    loop {
        let mut part = [0; 4_096];
        let n = stream.read(&mut part).await.unwrap();
        request.extend_from_slice(&part[..n]);
        let text = String::from_utf8_lossy(&request).to_ascii_lowercase();
        let Some((head, rest)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        let length = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length: "));
        if rest.len() >= length.map_or(0, |l| l.trim().parse().unwrap()) {
            break;
        }
    }
    let answer = format!(
        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(answer.as_bytes()).await.unwrap();
    String::from_utf8(request).unwrap()
}

#[tokio::test]
async fn a_request_carries_what_the_api_asks_of_it() {
    let api = async || {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let token = Token::parse("tenant-token-0123456789").unwrap();
        let dialer = Dialer::new(None).unwrap();
        let api = HttpPublicApi::new(&url, token, dialer, Duration::from_secs(5));
        (listener, api)
    };
    let (listener, client) = api().await;
    let paused = serde_json::to_string(&Sandbox::default()).unwrap();
    let (request, answer) = tokio::join!(
        one_exchange(listener, paused),
        client.pause("sbx-1", "k8s:u1:2:pause:run:7")
    );
    assert_eq!(answer, Ok(()));
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    assert!(
        head.starts_with("POST /v1/sandboxes/sbx-1:pause HTTP/1.1"),
        "{head}"
    );
    for line in [
        "authorization: Bearer tenant-token-0123456789",
        "idempotency-key: k8s:u1:2:pause:run:7",
        "content-type: application/json",
    ] {
        assert!(head.contains(line), "{head}");
    }
    let id = head
        .lines()
        .find_map(|l| l.strip_prefix("x-agentrun-request-id: "));
    id.unwrap().parse::<agentrun_identity::RequestId>().unwrap();
    let body: serde_json::Value = serde_json::from_str(body).unwrap();
    let asked = serde_json::json!({"kind": "memory", "retention": "node_local"});
    assert_eq!(body, asked);

    let (listener, client) = api().await;
    let page = serde_json::to_string(&SandboxList::default()).unwrap();
    let (request, answer) = tokio::join!(
        one_exchange(listener, page),
        client.list("agentrun.io/operator-key", "k8s:u1:1", Some("s 1"))
    );
    assert!(answer.unwrap().sandboxes.is_empty());
    let line = request.lines().next().unwrap();
    assert_eq!(
        line,
        "GET /v1/sandboxes?consistent=true&limit=1000&label=agentrun.io%2Foperator-key%3Dk8s%3Au1%3A1&cursor=s%201 HTTP/1.1"
    );
}

/// The routes that the test above does not call.
#[tokio::test]
async fn every_verb_goes_to_its_route_with_its_key_and_its_body() {
    use std::pin::Pin;

    type Call = for<'a> fn(
        &'a HttpPublicApi,
        &'a CreateSandboxRequest,
    ) -> Pin<Box<dyn Future<Output = ApiResult<()>> + 'a>>;
    let wanted = CreateSandboxRequest::default();
    let create = serde_json::to_value(&wanted).unwrap();
    let resume = serde_json::to_value(ResumeRequest::default()).unwrap();
    // The request line, the idempotency key, the body.
    let verbs: [(&str, Option<&str>, Option<serde_json::Value>, Call); 4] = [
        ("POST /v1/sandboxes", None, Some(create), |api, wanted| {
            Box::pin(async { api.create(wanted).await.map(drop) })
        }),
        ("GET /v1/sandboxes/s%2F1", None, None, |api, _| {
            Box::pin(async { api.get("s/1").await.map(drop) })
        }),
        (
            "POST /v1/sandboxes/s%2F1:resume",
            Some("k:resume"),
            Some(resume),
            |api, _| Box::pin(api.resume("s/1", "k:resume")),
        ),
        (
            "DELETE /v1/sandboxes/s%2F1",
            Some("k:kill"),
            None,
            |api, _| Box::pin(api.kill("s/1", "k:kill")),
        ),
    ];
    for (line, key, body, call) in verbs {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let token = Token::parse("tenant-token-0123456789").unwrap();
        let dialer = Dialer::new(None).unwrap();
        let api = HttpPublicApi::new(&url, token, dialer, Duration::from_secs(5));
        let sandbox = serde_json::to_string(&Sandbox::default()).unwrap();
        let (request, answer) = tokio::join!(one_exchange(listener, sandbox), call(&api, &wanted));
        assert_eq!(answer, Ok(()), "{line}");
        let (head, sent) = request.split_once("\r\n\r\n").unwrap();
        let header = |name: &str| {
            let mut lines = head.lines().filter_map(|l| l.split_once(": "));
            lines.find(|(n, _)| *n == name).map(|(_, value)| value)
        };
        assert_eq!(head.lines().next(), Some(&*format!("{line} HTTP/1.1")));
        let bearer = Some("Bearer tenant-token-0123456789");
        assert_eq!(header("authorization"), bearer, "{line}");
        assert_eq!(header("idempotency-key"), key, "{line}");
        assert!(header(REQUEST_ID).is_some(), "{line}");
        let sent = (!sent.is_empty()).then(|| serde_json::from_str(sent).unwrap());
        assert_eq!(sent, body, "{line}");
    }
}

#[tokio::test]
async fn a_call_that_nobody_answers_is_no_refusal() {
    let gone = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", gone.local_addr().unwrap());
    drop(gone);
    let token = Token::parse("tenant-token-0123456789").unwrap();
    let dialer = Dialer::new(None).unwrap();
    let api = HttpPublicApi::new(&url, token, dialer, Duration::from_secs(5));
    let error = api.kill("s-1", "k:kill").await.unwrap_err();
    assert!(matches!(error, ApiError::Transport(_)), "{error:?}");
    assert!(!error.absent() && !error.is_final() && !error.settles_a_create());
}

#[test]
fn escape_keeps_unreserved_bytes() {
    assert_eq!(
        escape("agentrun.io/operator-key=k8s:u:1"),
        "agentrun.io%2Foperator-key%3Dk8s%3Au%3A1"
    );
}
