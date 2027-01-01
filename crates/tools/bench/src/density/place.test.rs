use agentrun_sdk::{Endpoint, RetryPolicy};

use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";

fn load(endpoint: &str) -> Load {
    let client = Client::builder(endpoint)
        .token("t")
        .retry_policy(RetryPolicy::NONE)
        .build()
        .unwrap();
    let template = AppTemplate {
        name: "app-1".to_owned(),
        id: "17".to_owned(),
    };
    Load {
        places: 1,
        poll: Duration::from_millis(10),
        ..Load::new(client, vec![template])
    }
}

fn held() -> Held {
    let id = SandboxId::parse(SANDBOX).unwrap();
    let endpoint = Endpoint::parse("http://127.0.0.1:1").unwrap();
    Held {
        id,
        target: DataPlaneTarget::new(id, endpoint, "t", u64::MAX),
        session: Some("s1".to_owned()),
    }
}

fn window(gap_secs: f64, seconds: u64) -> Window {
    let opens = Instant::now();
    Window {
        number: 0,
        gap_secs: Some(gap_secs),
        opens,
        deadline: opens + Duration::from_secs(seconds),
    }
}

#[tokio::test(start_paused = true)]
async fn a_command_that_would_start_after_the_deadline_is_not_started() {
    // The first pause of place 0 is 21.5 s.
    let load = load("http://127.0.0.1:1");
    let mut place = Place::new(0, 1, Some(held()));
    let opened = window(10.0, 20);
    let work = place.work(&load, opened).await;
    assert!(work.played.is_empty(), "{:?}", work.played);
    assert_eq!(Instant::now(), opened.deadline);
}

#[tokio::test(start_paused = true)]
async fn a_run_that_is_stopped_starts_nothing_more() {
    let load = load("http://127.0.0.1:1");
    let mut place = Place::new(0, 1, Some(held()));
    load.stop.cancel();
    let opened = Instant::now();
    let work = place.work(&load, window(10.0, 300)).await;
    assert!(work.played.is_empty() && work.replacements.is_empty());
    assert_eq!(Instant::now(), opened);
    assert!(place.held.is_some());
}

#[tokio::test]
async fn a_command_that_failed_forgets_its_session() {
    let load = load("http://127.0.0.1:1");
    let mut place = Place::new(0, 1, Some(held()));
    let origin = Origin {
        window: 0,
        template: "-".to_owned(),
        recording: "look".to_owned(),
        step: 0,
        kind: "look".to_owned(),
        exits_zero: true,
    };
    let mut work = Work::default();
    place.run(&load, "true", origin, &mut work).await;
    assert!(work.played[0].failure.is_some());
    assert_eq!(work.played[0].guest_us, None);
    assert_eq!(place.held.unwrap().session, None);
}

#[test]
fn a_create_asks_for_the_startup_checkpoint_and_no_stock() {
    let mut load = load("http://127.0.0.1:1");
    let body = |load: &Load| {
        let request = load.request(&load.templates[0]).unwrap();
        serde_json::to_value(&request).unwrap()
    };
    let restore = body(&load);
    assert_eq!(restore["source"]["kind"], "restore");
    assert_eq!(restore["source"]["from"]["kind"], "startup");
    assert_eq!(restore["delivery"]["warm"], "never");
    assert!(
        restore
            .get("idle_reclaim")
            .is_none_or(serde_json::Value::is_null)
    );
    load.start = Start::Boot;
    load.idle_reclaim_secs = 120;
    let boot = body(&load);
    assert_eq!(
        (&boot["source"]["vcpus"], &boot["source"]["mem_mib"]),
        (&json!(2), &json!(4_096))
    );
    assert_eq!(boot["idle_reclaim"]["after_secs"], 120);
}

/// A node that serves every create from its template, whatever is asked.
async fn node() -> (String, tokio::task::JoinHandle<()>) {
    use axum::Json;
    use axum::routing::{delete, post};
    let record = json!({
        "sandbox_id": SANDBOX, "state": "running", "served_from": "template",
        "data_plane": {
            "mode": "redirect", "endpoint": "http://127.0.0.1:1",
            "protocol": "sandbox-vsock-http-upgrade-v1"
        },
        "connect_ticket": "t", "ticket_expires_at": 9_999_999_999_999_u64,
    });
    let mut sandbox = serde_json::to_value(Sandbox::default()).unwrap();
    for (key, value) in record.as_object().unwrap() {
        sandbox[key] = value.clone();
    }
    let (created, deleted) = (sandbox.clone(), sandbox);
    let app = axum::Router::new()
        .route(
            "/v1/sandboxes",
            post(move || async move { (axum::http::StatusCode::CREATED, Json(created)) }),
        )
        .route(
            "/v1/sandboxes/{id}",
            delete(move || async move { Json(deleted) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{address}"), serving)
}

#[tokio::test]
async fn a_create_served_from_elsewhere_fails_and_its_sandbox_is_there_to_be_deleted() {
    let (endpoint, serving) = node().await;
    let load = load(&endpoint);
    let followed = follow(&load, &load.templates[0], Instant::now()).await;
    let (step, why) = followed.failure.unwrap();
    assert_eq!(step, "create");
    assert!(why.contains("template"), "{why}");
    assert!(followed.create_us.is_some() && followed.usable_us.is_none());
    let held = followed.held.unwrap();
    load.delete(&held.id).await.unwrap();
    serving.abort();
}

#[test]
fn a_played_call_is_a_line_with_its_time_or_its_failure() {
    let mut played = Played {
        window: 1,
        place: 3,
        template: "17".to_owned(),
        recording: "set/task/attempt_1".to_owned(),
        step: 4,
        kind: "test".to_owned(),
        at_secs: 61.25,
        took_us: 1_500,
        guest_us: Some(1_200),
        exit: Some(1),
        failure: None,
    };
    let line = "1\t3\t17\tset/task/attempt_1\t4\ttest\t61.250\t1500\t1200\t1\t-";
    assert_eq!(played.line(), line);
    played.guest_us = None;
    played.exit = None;
    played.failure = Some("no\tanswer".to_owned());
    assert!(played.line().ends_with("\t1500\t-\t-\tno answer"));
}

#[test]
fn a_create_is_sent_again_unless_it_was_refused_for_capacity() {
    for (status, retryable, code, again) in [
        (Some(503), true, "capacity_unavailable", false),
        (Some(503), false, "capacity_unavailable", false),
        (Some(503), false, "lane_full", true),
        (Some(429), true, "rate_limited", true),
        (Some(400), false, "invalid_request", false),
        (None, false, "", false),
    ] {
        assert_eq!(
            outlasts(status, retryable, code),
            again,
            "{status:?} {code}"
        );
    }
}
