use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_node_channel::net::v1 as wire;
use http::{HeaderMap, HeaderValue, Method, Response, StatusCode};
use http_body_util::BodyExt;
use tokio::sync::mpsc;

use super::*;
use crate::body::Body;
use crate::config::IngressConfig;
use crate::route::{Lifecycle, SdkCredential, SdkRoute};
use crate::sdk_calls::{SdkOutcome, SdkPart, SdkTime, Woke};
use crate::service::tests::{
    FakeGuest, Harness, code_of, forwarded_request, harness, harness_with, no_session, state,
};
use crate::support::{ingress_ticket, run, running, sandbox};

#[test]
fn the_allow_list_is_exact() {
    assert!(admits(&Method::POST, "/process.Process/Start"));
    assert!(admits(&Method::POST, "/filesystem.Filesystem/ListDir"));
    assert!(admits(&Method::GET, "/files"));
    assert!(admits(&Method::POST, "/files"));
    assert!(admits(&Method::GET, "/health"));
    for (method, path) in [
        (Method::GET, "/process.Process/Start"),
        (Method::POST, "/process.Process/Kill"),
        (Method::POST, "/process.Process/Start/"),
        (Method::POST, "/process.Process/St%61rt"),
        (Method::POST, "/init"),
        (Method::GET, "/envs"),
        (Method::GET, "/metrics"),
        (Method::PUT, "/files"),
        (Method::DELETE, "/files"),
        (Method::POST, "/files/compose"),
        // What later daemons offer their own host: each would act on the whole guest.
        (Method::POST, "/freeze"),
        (Method::POST, "/unfreeze"),
        (Method::POST, "/collapse"),
        (Method::POST, "/memory/reclaim"),
        (Method::POST, "/fsfreeze"),
        (Method::POST, "/fsthaw"),
        (Method::POST, "/upgrade"),
        (Method::GET, "/files/"),
        (Method::POST, "/health"),
    ] {
        assert!(!admits(&method, path), "{method} {path}");
    }
}

#[test]
fn the_route_takes_no_upgrade_and_one_basic_authorization_at_most() {
    let empty = HeaderMap::new();
    assert!(check(&Method::GET, "/health", &empty, false).is_ok());
    let upgrade = check(&Method::GET, "/health", &empty, true).unwrap_err();
    assert_eq!(
        upgrade.data_plane_code(),
        Some(DataPlaneCode::InvalidIngressRequest)
    );

    let mut basic = HeaderMap::new();
    basic.insert(AUTHORIZATION, HeaderValue::from_static("Basic dXNlcjo="));
    assert!(check(&Method::GET, "/health", &basic, false).is_ok());
    let mut bearer = HeaderMap::new();
    bearer.insert(AUTHORIZATION, HeaderValue::from_static("Bearer x"));
    assert_eq!(
        check(&Method::GET, "/health", &bearer, false)
            .unwrap_err()
            .data_plane_code(),
        Some(DataPlaneCode::InvalidIngressRequest)
    );
    let mut two = basic.clone();
    two.append(AUTHORIZATION, HeaderValue::from_static("Basic eA=="));
    assert!(check(&Method::GET, "/health", &two, false).is_err());

    let denied = check(&Method::POST, "/init", &empty, false).unwrap_err();
    assert_eq!(
        denied.data_plane_code(),
        Some(DataPlaneCode::CapabilityScopeDenied)
    );
}

const PORT: u16 = 49_983;

/// A running route on run `n`, its daemon at `epoch` with `credential`, or closed.
fn route(n: u8, epoch: u64, credential: Option<&str>) -> Route {
    let mut route = running(sandbox(1), run(1, n));
    route.sdk = Some(SdkRoute {
        port: PORT,
        epoch,
        credential: credential.map(|text| SdkCredential::parse(text).unwrap()),
    });
    route
}

fn paused(mut route: Route) -> Route {
    route.state = Lifecycle::PausedLocalReady;
    route
}

fn closes(receiver: &mut mpsc::Receiver<wire::FromNet>) -> Vec<u64> {
    let mut epochs = Vec::new();
    while let Ok(message) = receiver.try_recv() {
        if let Some(wire::from_net::Message::SdkClosed(closed)) = message.message {
            assert_eq!(closed.sandbox_id, sandbox(1).to_string());
            epochs.push(closed.epoch);
        }
    }
    epochs
}

fn gate() -> (
    Arc<SdkGate>,
    Arc<ControlLink>,
    mpsc::Receiver<wire::FromNet>,
) {
    let link = Arc::new(ControlLink::new());
    let (sender, receiver) = mpsc::channel(16);
    link.attach(1, sender);
    (Arc::default(), link, receiver)
}

fn stated(gate: &SdkGate, link: &ControlLink, route: &Route) {
    gate.state(Some(route));
    gate.acknowledge(route.sandbox_id, link);
}

#[test]
fn a_closed_route_is_acknowledged_once_drained() {
    let (gate, link, mut control) = gate();
    let open = route(1, 3, Some("a"));
    stated(&gate, &link, &open);
    let pass = gate.enter(&open, &link).unwrap();
    assert_eq!(pass.credential(), "a");

    stated(&gate, &link, &route(1, 3, None));
    assert!(pass.closed().is_cancelled(), "the request is cut");
    assert!(gate.enter(&open, &link).is_none(), "no other gets in");
    assert!(closes(&mut control).is_empty(), "one is still in flight");
    drop(pass);
    assert_eq!(closes(&mut control), vec![3]);

    // Asked again, it answers again; a close with nothing in flight is acknowledged at once.
    stated(&gate, &link, &route(1, 3, None));
    stated(&gate, &link, &route(1, 4, None));
    assert_eq!(closes(&mut control), vec![3, 4]);

    // A route that opened again owes nothing.
    stated(&gate, &link, &open);
    let pass = gate.enter(&open, &link).unwrap();
    stated(&gate, &link, &route(1, 3, None));
    stated(&gate, &link, &route(1, 4, Some("b")));
    drop(pass);
    assert!(closes(&mut control).is_empty());
}

#[test]
fn an_acknowledgement_that_was_not_sent_stays_owed() {
    let link = Arc::new(ControlLink::new());
    let gate = Arc::new(SdkGate::default());
    stated(&gate, &link, &route(1, 3, None));
    let (sender, mut control) = mpsc::channel(16);
    link.attach(1, sender);
    link.withhold_drains(true);
    gate.acknowledge(sandbox(1), &link);
    assert!(
        closes(&mut control).is_empty(),
        "a predecessor still serves"
    );
    link.withhold_drains(false);
    gate.acknowledge(sandbox(1), &link);
    gate.acknowledge(sandbox(1), &link);
    assert_eq!(closes(&mut control), vec![3], "once");
}

#[test]
fn only_another_daemon_cuts_the_requests_in_flight() {
    let (gate, link, _control) = gate();
    let open = route(1, 3, Some("a"));
    for (other, cuts) in [
        (route(1, 3, Some("a")), false),
        (paused(route(1, 3, Some("a"))), false),
        (route(1, 4, Some("a")), true),
        (route(1, 3, Some("b")), true),
        (route(2, 3, Some("a")), true),
        (running(sandbox(1), run(1, 1)), true),
    ] {
        gate.state(None);
        gate.state(Some(&open));
        let pass = gate.enter(&open, &link).unwrap();
        gate.state(Some(&other));
        assert_eq!(pass.closed().is_cancelled(), cuts, "{other:?}");
    }
    gate.state(Some(&route(2, 3, Some("a"))));
    assert!(
        gate.enter(&open, &link).is_none(),
        "the route of another run"
    );
}

#[tokio::test(start_paused = true)]
async fn few_wait_at_a_closed_gate_and_not_for_long() {
    let gate = Arc::new(SdkGate::default());
    gate.state(Some(&route(1, 3, None)));
    let places: Vec<_> = (0..MAX_WAITING).map(|_| gate.wait().unwrap()).collect();
    assert!(gate.wait().is_none());
    drop(places);
    tokio::time::advance(HOPELESS_AFTER - Duration::from_millis(1)).await;
    gate.state(Some(&route(1, 3, None)));
    assert!(gate.wait().is_some());
    tokio::time::advance(Duration::from_millis(1)).await;
    assert!(gate.wait().is_none(), "said again, it is closed as long");
    gate.state(Some(&paused(route(1, 3, None))));
    gate.state(Some(&route(2, 3, None)));
    assert!(gate.wait().is_some(), "another run has its own time");
}

#[test]
fn a_request_and_a_close_never_pass_each_other() {
    let (gate, link, mut control) = gate();
    let rounds = 2_000;
    let requests = std::thread::spawn({
        let (gate, link) = (Arc::clone(&gate), Arc::clone(&link));
        move || {
            for _ in 0..rounds * 4 {
                if let Some(pass) = gate.enter(&route(1, 0, None), &link) {
                    // What the guest would see now is of an epoch not yet acknowledged.
                    std::hint::black_box(pass.credential());
                }
            }
        }
    });
    for epoch in 1..=rounds {
        gate.state(Some(&route(1, epoch, Some("a"))));
        gate.state(Some(&route(1, epoch, None)));
        // As the pass that is dropped last does.
        while {
            gate.acknowledge(sandbox(1), &link);
            closes(&mut control) != [epoch]
        } {
            std::hint::spin_loop();
        }
        assert_eq!(gate.state.lock().in_flight, 0);
    }
    requests.join().unwrap();
}

const START: &str = "/process.Process/Start";

fn call(h: &Harness, path: &str, method: Method) -> tokio::task::JoinHandle<Response<Body>> {
    let token = ingress_ticket(&h.issuer, sandbox(1), PORT);
    let request = forwarded_request(&token, PORT, path, method);
    tokio::spawn(Arc::clone(&h.ingress).handle(request))
}

/// States `route` as the channel does.
fn apply(h: &Harness, route: Route) {
    let sessions = h.ingress.table.upsert(route);
    sessions.sdk.acknowledge(sandbox(1), &h.ingress.link);
}

async fn next_close(h: &mut Harness) -> u64 {
    let closed = tokio::time::timeout(Duration::from_millis(100), async {
        loop {
            if let Some(wire::from_net::Message::SdkClosed(closed)) =
                h.control.recv().await.unwrap().message
            {
                return closed.epoch;
            }
        }
    });
    closed
        .await
        .expect("the drain is acknowledged within 100 ms")
}

async fn asked_to_resume(h: &mut Harness) -> wire::Resume {
    loop {
        if let Some(wire::from_net::Message::Resume(ask)) = h.control.recv().await.unwrap().message
        {
            return ask;
        }
    }
}

fn resumed(h: &Harness, ask: &wire::Resume) {
    h.ingress.wakes.resumed(wire::Resumed {
        ask: ask.ask,
        outcome: Some(wire::resumed::Outcome::Resumed(wire::ResumedTo {
            tenancy: 1,
            execution_id: vec![2; 16],
        })),
    });
}

#[tokio::test(start_paused = true)]
async fn a_call_wakes_a_sandbox_that_paused_with_its_route_closed() {
    let mut h = harness();
    state(&h, vec![paused(route(1, 3, None))]);
    let counts = || {
        [SdkOutcome::RefusedCall, SdkOutcome::Answered]
            .map(|outcome| METRICS.sdk_calls_total.get(outcome))
    };
    let owner = SdkTime {
        part: SdkPart::Owner,
        woke: Woke::Yes,
    };
    let (before, timed) = (counts(), METRICS.sdk_call_seconds.count_of(owner));

    let (status, code, _) = code_of(call(&h, "/init", Method::POST).await.unwrap()).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::FORBIDDEN, Some("capability_scope_denied"))
    );
    let (status, code, _) = code_of(call(&h, "/health", Method::GET).await.unwrap()).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::CONFLICT, Some("explicit_resume_required"))
    );
    assert_eq!(h.ingress.wakes.in_flight(), 0, "neither wakes it");

    let answer = call(&h, "/files", Method::GET);
    let ask = asked_to_resume(&mut h).await;
    apply(&h, route(2, 4, Some("of-the-new-run")));
    resumed(&h, &ask);
    assert_eq!(answer.await.unwrap().status(), StatusCode::OK);
    assert_eq!(
        *h.ingress.dial.reached.lock(),
        [("/files".to_owned(), "of-the-new-run".to_owned())]
    );
    // Other tests count too: a count only grows.
    let after = counts();
    assert!(after[0] >= before[0] + 2 && after[1] > before[1]);
    assert!(METRICS.sdk_call_seconds.count_of(owner) > timed);
}

#[tokio::test(start_paused = true)]
async fn the_route_after_a_wake_decides() {
    let mut h = harness();
    // Closed once the sandbox runs again: nothing is sent, though the paused run's was open.
    state(&h, vec![paused(route(1, 3, Some("old")))]);
    let answer = call(&h, START, Method::POST);
    let ask = asked_to_resume(&mut h).await;
    apply(&h, route(2, 3, None));
    resumed(&h, &ask);
    let (status, code, _) = code_of(answer.await.unwrap()).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("route_closed"))
    );

    // Without a daemon in the new run.
    state(&h, vec![paused(route(1, 3, Some("old")))]);
    let answer = call(&h, START, Method::POST);
    let ask = asked_to_resume(&mut h).await;
    apply(&h, running(sandbox(1), run(1, 2)));
    resumed(&h, &ask);
    assert_eq!(
        answer.await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );

    // With one that the paused run did not have, the call is checked as one to it.
    state(&h, vec![paused(running(sandbox(1), run(1, 1)))]);
    let answer = call(&h, "/init", Method::POST);
    let ask = asked_to_resume(&mut h).await;
    apply(&h, route(2, 3, Some("new")));
    resumed(&h, &ask);
    assert_eq!(answer.await.unwrap().status(), StatusCode::FORBIDDEN);
    assert_eq!(h.ingress.dial.dials.load(Ordering::SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn a_close_cancels_a_dial_before_it_is_acknowledged() {
    let hold = Arc::new(tokio::sync::Semaphore::new(0));
    let mut h = harness_with(
        IngressConfig::default(),
        FakeGuest {
            hold: Some(Arc::clone(&hold)),
            ..FakeGuest::default()
        },
    );
    state(&h, vec![route(1, 3, Some("a"))]);
    let answer = call(&h, START, Method::POST);
    while h.ingress.dial.dials.load(Ordering::SeqCst) == 0 {
        tokio::task::yield_now().await;
    }
    apply(&h, route(1, 3, None));
    assert_eq!(next_close(&mut h).await, 3);
    hold.add_permits(1);
    let (status, code, _) = code_of(answer.await.unwrap()).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("route_closed"))
    );
    assert!(h.ingress.dial.reached.lock().is_empty());
}

#[tokio::test]
async fn a_close_waits_for_no_client() {
    let mut h = harness();
    state(&h, vec![route(1, 3, Some("a"))]);
    let quiet = call(&h, START, Method::POST).await.unwrap();
    // Its client reads nothing, and the guest fills every buffer.
    let flood = call(&h, "/process.Process/Connect", Method::POST)
        .await
        .unwrap();
    let unanswered = call(&h, "/process.Process/List", Method::POST);
    while h.ingress.dial.reached.lock().len() < 3 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let cuts = METRICS.sdk_cuts_total.value();
    apply(&h, route(1, 3, None));
    assert_eq!(next_close(&mut h).await, 3);
    assert!(METRICS.sdk_cuts_total.value() >= cuts + 3);
    assert!(
        quiet.into_body().collect().await.is_err(),
        "not a clean end"
    );
    assert!(flood.into_body().collect().await.is_err());
    let (status, code, _) = code_of(unanswered.await.unwrap()).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::GATEWAY_TIMEOUT, Some("outcome_unknown"))
    );
    no_session(&h).await;
    assert!(closes(&mut h.control).is_empty(), "one for them all");
}

#[tokio::test(start_paused = true)]
async fn a_call_waits_for_the_next_daemon() {
    let h = harness();
    state(&h, vec![route(1, 3, None)]);
    let answer = call(&h, "/files", Method::GET);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!answer.is_finished());
    apply(&h, route(1, 4, Some("b")));
    assert_eq!(answer.await.unwrap().status(), StatusCode::OK);
    assert_eq!(h.ingress.dial.reached.lock()[0].1, "b");

    // One that does not come back, then one that is known not to.
    apply(&h, route(1, 4, None));
    let began = Instant::now();
    let answer = call(&h, "/files", Method::GET).await.unwrap();
    assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.headers()["retry-after"], "1");
    assert_eq!(began.elapsed().as_secs(), REOPEN_WAIT.as_secs());
    tokio::time::sleep(HOPELESS_AFTER).await;
    let began = Instant::now();
    let answer = call(&h, "/files", Method::GET).await.unwrap();
    assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(began.elapsed() < Duration::from_millis(10));

    // The sandbox ends while a call waits.
    apply(&h, route(2, 5, None));
    let answer = call(&h, "/files", Method::GET);
    tokio::time::sleep(Duration::from_millis(300)).await;
    h.ingress.table.remove(&sandbox(1));
    assert_eq!(
        answer.await.unwrap().status(),
        StatusCode::MISDIRECTED_REQUEST
    );
    assert_eq!(h.ingress.dial.reached.lock().len(), 1);
}

#[tokio::test]
async fn a_question_about_the_health_is_no_activity() {
    let h = harness();
    state(&h, vec![route(1, 3, Some("a"))]);
    let answer = call(&h, "/health", Method::GET).await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    assert!(h.ingress.table.activity().is_empty());
    drop(answer);
    let answer = call(&h, "/files", Method::GET).await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(h.ingress.table.activity().len(), 1);
}
