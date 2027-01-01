#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The origin's HTTP client against a local test server: latency, `503`s, stalled bodies, slow
//! bodies, strict ranged reads, redirects and the response bound.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_origin::{
    ClientSettings, Fault, METRICS, OriginClient, OriginRequest, StaticAuthorization, is_stall,
};
use http::Method;
use support::{BodyPlan, Response, Server};

fn client() -> OriginClient {
    OriginClient::plain(ClientSettings::default()).unwrap()
}

fn get(url: &str, timeout: Duration) -> OriginRequest {
    OriginRequest::new(Method::GET, url.parse().unwrap(), timeout, "a test read")
}

fn ranged(body: &[u8], offset: usize, length: usize) -> Response {
    Response::new(206)
        .header(
            "content-range",
            format!("bytes {}-{}/{}", offset, offset + length - 1, body.len()),
        )
        .body(body[offset..offset + length].to_vec())
}

fn data(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

#[tokio::test]
async fn a_slow_head_within_the_timeout_answers() {
    let server = Server::start(|_| {
        Response::new(200)
            .body("ok")
            .delay(Duration::from_millis(200))
    })
    .await;
    let client = client();
    let mut response = client
        .send(get(&server.url("/k"), Duration::from_secs(2)), None)
        .await
        .unwrap();
    assert_eq!(response.status.as_u16(), 200);
    assert_eq!(&response.body.collect().await.unwrap()[..], b"ok");
}

/// What a node publishes beside its reads, and what the origin refuses, say nothing of how long
/// a read waits for its first byte.
#[tokio::test]
async fn only_a_served_ranged_read_counts_in_the_first_byte_times() {
    let body = data(4096);
    let server = Server::start(move |r| match r.method.as_str() {
        "GET" if r.path() == "/k" => ranged(&body, 0, 4096).delay(Duration::from_millis(5)),
        "GET" => Response::new(404),
        _ => Response::new(200).delay(Duration::from_millis(150)),
    })
    .await;
    let client = client();
    let ask = |method: Method, path: &str| {
        let mut request = get(&server.url(path), Duration::from_secs(2));
        request.method = method;
        request
    };
    for method in [Method::PUT, Method::HEAD, Method::DELETE] {
        client.send(ask(method, "/k"), None).await.unwrap();
    }
    let missing = client.get_range(ask(Method::GET, "/no"), 0, 4096, None);
    missing.await.unwrap_err();
    assert_eq!(client.first_byte_times().recorded(), 0);
    let mut read = client
        .get_range(ask(Method::GET, "/k"), 0, 4096, None)
        .await
        .unwrap();
    read.collect().await.unwrap();
    assert_eq!(client.first_byte_times().recorded(), 1);
}

#[tokio::test]
async fn a_head_past_the_timeout_is_not_now() {
    let server = Server::start(|_| Response::new(200).delay(Duration::from_millis(800))).await;
    let started = Instant::now();
    let error = client()
        .send(get(&server.url("/k"), Duration::from_millis(200)), None)
        .await
        .unwrap_err();
    assert_eq!(error.fault(), Fault::NotNow, "{error:?}");
    assert!(started.elapsed() < Duration::from_millis(700));
}

#[tokio::test]
async fn a_deadline_cuts_the_head_wait_short() {
    let server = Server::start(|_| Response::new(200).delay(Duration::from_secs(2))).await;
    let mut request = get(&server.url("/k"), Duration::from_secs(10));
    request.deadline = Some(tokio::time::Instant::now() + Duration::from_millis(150));
    let started = Instant::now();
    let error = client().send(request, None).await.unwrap_err();
    assert_eq!(error.fault(), Fault::NotNow);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn a_503_is_not_now_and_carries_its_code() {
    let server = Server::start(|_| {
        Response::new(503).body("<Error><Code>SlowDown</Code><Message>m</Message></Error>")
    })
    .await;
    let error = client()
        .get_range(get(&server.url("/k"), Duration::from_secs(2)), 0, 10, None)
        .await
        .unwrap_err();
    assert_eq!(error.fault(), Fault::NotNow);
    assert_eq!(error.status(), Some(503));
    assert!(error.to_string().contains("SlowDown"), "{error}");
}

#[tokio::test]
async fn a_ranged_read_takes_exactly_the_bytes_asked() {
    let body = data(100_000);
    let served = body.clone();
    let server = Server::start(move |r| {
        assert_eq!(r.header("range"), Some("bytes=1000-50999"));
        ranged(&served, 1000, 50_000).plan(BodyPlan::Paced {
            piece: 8192,
            delay: Duration::from_millis(1),
        })
    })
    .await;
    let mut range = client()
        .get_range(
            get(&server.url("/k"), Duration::from_secs(2)),
            1000,
            50_000,
            None,
        )
        .await
        .unwrap();
    assert_eq!(range.expected(), 50_000);
    let bytes = range.collect().await.unwrap();
    assert_eq!(&bytes[..], &body[1000..51_000]);
}

#[tokio::test]
async fn a_200_to_a_ranged_read_is_refused_before_its_body() {
    // The body would stall forever: a refusal that read it would never return.
    let server = Server::start(|_| {
        Response::new(200)
            .body(data(1 << 20))
            .plan(BodyPlan::StallAfter { sent: 10 })
    })
    .await;
    let started = Instant::now();
    let error = client()
        .get_range(get(&server.url("/k"), Duration::from_secs(5)), 0, 100, None)
        .await
        .unwrap_err();
    assert_eq!(error.fault(), Fault::NotHere);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn an_answer_that_does_not_name_the_interval_asked_is_refused() {
    let body = data(100);
    let wrong = body.clone();
    let server = Server::start(move |r| {
        if r.path() == "/wrong" {
            ranged(&wrong, 10, 20)
        } else {
            Response::new(206).body(wrong[0..20].to_vec())
        }
    })
    .await;
    let client = client();
    for path in ["/wrong", "/absent"] {
        let request = get(&server.url(path), Duration::from_secs(2));
        let error = client.get_range(request, 0, 20, None).await.unwrap_err();
        assert_eq!(error.fault(), Fault::NotHere, "{path}: {error}");
    }
}

#[tokio::test]
async fn a_refusal_names_its_request_and_waits_for_no_slow_body() {
    let server = Server::start(|_| {
        Response::new(503)
            .header("x-amz-request-id", "4442587FB7D0A2F9".to_owned())
            .body(data(1000))
            .plan(BodyPlan::StallAfter { sent: 10 })
    })
    .await;
    let started = Instant::now();
    let error = client()
        .get_range(get(&server.url("/k"), Duration::from_secs(5)), 0, 10, None)
        .await
        .unwrap_err();
    assert_eq!(error.status(), Some(503));
    assert!(error.to_string().contains("4442587FB7D0A2F9"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn a_clean_body_of_the_wrong_length_is_refused() {
    let server = Server::start(|r| {
        let resp = Response::new(206)
            .header("content-range", "bytes 0-19/20")
            .body(data(15));
        if r.path() == "/declared" {
            resp
        } else {
            resp.plan(BodyPlan::Chunked)
        }
    })
    .await;
    let client = client();
    // A declared length that differs is refused at the head.
    let declared = client
        .get_range(
            get(&server.url("/declared"), Duration::from_secs(2)),
            0,
            20,
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(declared.fault(), Fault::NotHere);
    // A chunked body that ends cleanly short is refused at its end.
    let mut chunked = client
        .get_range(
            get(&server.url("/chunked"), Duration::from_secs(2)),
            0,
            20,
            None,
        )
        .await
        .unwrap();
    let error = chunked.collect().await.unwrap_err();
    assert_eq!(error.fault(), Fault::NotHere, "{error:?}");
}

#[tokio::test]
async fn an_early_end_of_body_is_not_now() {
    let server =
        Server::start(|_| ranged(&data(1000), 0, 1000).plan(BodyPlan::CloseAfter { sent: 300 }))
            .await;
    let mut range = client()
        .get_range(
            get(&server.url("/k"), Duration::from_secs(2)),
            0,
            1000,
            None,
        )
        .await
        .unwrap();
    let error = range.collect().await.unwrap_err();
    assert_eq!(error.fault(), Fault::NotNow, "{error:?}");
}

/// A range whose last byte was read lets its connection serve the next request, though nobody
/// looked for the end of its body. One dropped before closes it.
#[tokio::test]
async fn a_range_read_to_its_last_byte_keeps_its_connection() {
    let body = data(256 << 10);
    let server = Server::start(move |_| {
        ranged(&body, 0, 256 << 10).plan(BodyPlan::Paced {
            piece: 16 << 10,
            delay: Duration::from_millis(5),
        })
    })
    .await;
    let client = client();
    let read = async |until: u64| {
        let request = get(&server.url("/k"), Duration::from_secs(5));
        let mut range = client.get_range(request, 0, 256 << 10, None).await.unwrap();
        while range.received() < until {
            range.next_frame().await.unwrap().unwrap();
        }
        drop(range);
        // The connection goes back to its pool from a task of its own.
        tokio::time::sleep(Duration::from_millis(20)).await;
        server.connections.load(std::sync::atomic::Ordering::SeqCst)
    };
    assert_eq!(read(256 << 10).await, 1);
    assert_eq!(read(1).await, 1);
    assert_eq!(read(256 << 10).await, 2);
    assert_eq!(read(256 << 10).await, 2);
}

#[tokio::test]
async fn a_stalled_body_is_given_up_at_half_the_timeout() {
    let given_up = METRICS.stalled_bodies_total.value();
    let server =
        Server::start(|_| ranged(&data(1000), 0, 1000).plan(BodyPlan::StallAfter { sent: 100 }))
            .await;
    let client = client();
    let tokens = client.stall_tokens();
    let started = Instant::now();
    let mut range = client
        .get_range(
            get(&server.url("/k"), Duration::from_secs(2)),
            0,
            1000,
            None,
        )
        .await
        .unwrap();
    let first = range.next_frame().await.unwrap().unwrap();
    assert_eq!(first.len(), 100);
    let error = range.next_frame().await.unwrap_err();
    let elapsed = started.elapsed();
    assert!(is_stall(&error), "{error:?}");
    assert_eq!(error.fault(), Fault::NotNow);
    assert!(
        elapsed >= Duration::from_millis(950) && elapsed < Duration::from_millis(1900),
        "{elapsed:?}"
    );
    assert_eq!(client.stall_tokens(), tokens - 100);
    // At least this one: other tests of the process give bodies up too.
    assert!(METRICS.stalled_bodies_total.value() > given_up);
}

#[tokio::test]
async fn with_no_stall_token_a_stall_waits_for_its_timeout() {
    let server =
        Server::start(|_| ranged(&data(1000), 0, 1000).plan(BodyPlan::StallAfter { sent: 10 }))
            .await;
    let client = client();
    // Eight stalls at once spend every token.
    let mut stalls = Vec::new();
    for _ in 0..8 {
        let client = client.clone();
        let url = server.url("/k");
        stalls.push(tokio::spawn(async move {
            let mut range = client
                .get_range(get(&url, Duration::from_secs(2)), 0, 1000, None)
                .await
                .unwrap();
            range.collect().await.unwrap_err()
        }));
    }
    for stall in stalls {
        assert!(is_stall(&stall.await.unwrap()));
    }
    assert!(client.stall_tokens() < 100);
    let started = Instant::now();
    let mut range = client
        .get_range(
            get(&server.url("/k"), Duration::from_secs(2)),
            0,
            1000,
            None,
        )
        .await
        .unwrap();
    let error = range.collect().await.unwrap_err();
    let elapsed = started.elapsed();
    assert!(!is_stall(&error), "{error:?}");
    assert_eq!(error.fault(), Fault::NotNow);
    assert!(elapsed >= Duration::from_millis(1950), "{elapsed:?}");
}

#[tokio::test]
async fn a_slow_body_that_keeps_arriving_is_never_given_up() {
    // Each frame arrives within the stall bound; the whole body takes longer than the timeout.
    let server = Server::start(|_| {
        ranged(&data(6 * 1024), 0, 6 * 1024).plan(BodyPlan::Paced {
            piece: 1024,
            delay: Duration::from_millis(500),
        })
    })
    .await;
    let client = client();
    let tokens = client.stall_tokens();
    let started = Instant::now();
    let mut range = client
        .get_range(
            get(&server.url("/k"), Duration::from_millis(2500)),
            0,
            6 * 1024,
            None,
        )
        .await
        .unwrap();
    let bytes = range.collect().await.unwrap();
    assert_eq!(bytes.len(), 6 * 1024);
    assert!(started.elapsed() > Duration::from_millis(2500));
    assert!(client.stall_tokens() >= tokens);
}

#[tokio::test]
async fn a_response_past_its_bound_is_refused() {
    let server = Server::start(|_| Response::new(200).body(data(5000))).await;
    let client = OriginClient::plain(ClientSettings {
        max_response_bytes: 4096,
        ..ClientSettings::default()
    })
    .unwrap();
    let mut response = client
        .send(get(&server.url("/k"), Duration::from_secs(2)), None)
        .await
        .unwrap();
    let error = response.body.collect().await.unwrap_err();
    assert_eq!(error.fault(), Fault::NotHere);
}

#[tokio::test]
async fn redirects_keep_the_credential_only_on_their_origin() {
    let elsewhere = Server::start(|r| {
        assert!(r.header("authorization").is_none(), "{r:?}");
        Response::new(200).body("there")
    })
    .await;
    let target = elsewhere.url("/final");
    let server = Server::start(move |r| match r.path() {
        "/start" => Response::new(307).header("location", "/same"),
        "/same" => {
            assert_eq!(r.header("authorization"), Some("Bearer t"));
            Response::new(302).header("location", target.clone())
        }
        _ => Response::new(500),
    })
    .await;
    let auth = StaticAuthorization::new("Bearer t").unwrap();
    let mut response = client()
        .send(
            get(&server.url("/start"), Duration::from_secs(2)),
            Some(&auth),
        )
        .await
        .unwrap();
    assert_eq!(response.status.as_u16(), 200);
    assert_eq!(&response.body.collect().await.unwrap()[..], b"there");
    assert_eq!(
        server.log.lock()[0].header("authorization"),
        Some("Bearer t")
    );
    assert_eq!(elsewhere.count(), 1);
}

#[tokio::test]
async fn a_way_back_from_another_host_carries_no_credential() {
    let home = Arc::new(parking_lot::Mutex::new(String::new()));
    let back = Arc::clone(&home);
    let elsewhere =
        Server::start(move |_| Response::new(307).header("location", back.lock().clone())).await;
    let target = elsewhere.url("/turn");
    let server = Server::start(move |r| match r.path() {
        "/start" => Response::new(307).header("location", target.clone()),
        _ => {
            assert!(r.header("authorization").is_none(), "{r:?}");
            Response::new(200).body("back")
        }
    })
    .await;
    *home.lock() = server.url("/chosen-elsewhere");
    let auth = StaticAuthorization::new("Bearer t").unwrap();
    let request = get(&server.url("/start"), Duration::from_secs(2));
    let mut response = client().send(request, Some(&auth)).await.unwrap();
    assert_eq!(&response.body.collect().await.unwrap()[..], b"back");
}

#[tokio::test]
async fn more_than_five_redirects_are_refused() {
    let server = Server::start(|r| {
        let n: u32 = r.path().trim_start_matches("/r").parse().unwrap_or(0);
        Response::new(301).header("location", format!("/r{}", n + 1))
    })
    .await;
    let error = client()
        .send(get(&server.url("/r0"), Duration::from_secs(2)), None)
        .await
        .unwrap_err();
    assert_eq!(error.fault(), Fault::NotHere);
    assert_eq!(server.count(), 6);
    let bad = Server::start(|_| Response::new(302)).await;
    let error = client()
        .send(get(&bad.url("/x"), Duration::from_secs(2)), None)
        .await
        .unwrap_err();
    assert_eq!(error.fault(), Fault::NotHere);
}

#[tokio::test]
async fn an_unreachable_origin_is_not_now() {
    // Bind then drop a listener: its port refuses connections.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let error = client()
        .send(
            get(&format!("http://{addr}/k"), Duration::from_secs(2)),
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(error.fault(), Fault::NotNow, "{error:?}");
}

#[tokio::test]
async fn many_concurrent_reads_share_one_client() {
    let body = data(64 * 1024);
    let served = body.clone();
    let server = Server::start(move |r| {
        let range = r
            .header("range")
            .unwrap()
            .trim_start_matches("bytes=")
            .to_owned();
        let (a, b) = range.split_once('-').unwrap();
        let (a, b): (usize, usize) = (a.parse().unwrap(), b.parse().unwrap());
        ranged(&served, a, b - a + 1).delay(Duration::from_millis((a % 7) as u64))
    })
    .await;
    let client = client();
    let mut tasks = Vec::new();
    for i in 0..64usize {
        let client = client.clone();
        let url = server.url("/k");
        tasks.push(tokio::spawn(async move {
            let offset = (i * 997) % (60 * 1024);
            let mut range = client
                .get_range(get(&url, Duration::from_secs(5)), offset as u64, 1024, None)
                .await
                .unwrap();
            (offset, range.collect().await.unwrap())
        }));
    }
    for task in tasks {
        let (offset, bytes) = task.await.unwrap();
        assert_eq!(&bytes[..], &body[offset..offset + 1024]);
    }
    assert_eq!(client.first_byte_times().recorded(), 64);
    assert!(client.first_byte_times().quantile(0.5).is_some());
}
