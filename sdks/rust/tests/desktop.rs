//! A desktop guest. A Windows desktop through the guest's one-shot helper: the request on its
//! standard input, its descriptor, and each way it may refuse; the Windows diagnostics the same
//! way; the screen, the pointer and the accessibility tree from the node.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use agentrun_desktop_protocol::BrowserDesktop;
use agentrun_desktop_protocol::bounds::WINDOWS_DIAGNOSTIC_SECTIONS;
use agentrun_sdk::data_plane::DataPlaneTarget;
use agentrun_sdk::{
    AccessibilityAnswer, AccessibilityRequest, BrowserOrigin, Client, DataPlaneCode, DesktopGrant,
    DesktopState, ElementPath, Endpoint, Error, ErrorExt, HelperExit, PointerAction, PointerButton,
    PointerRequest, SandboxId, ScreenPoint, WindowsDiagnostics, new_desktop_grant,
};
use serde_json::json;
use support::agent::{DESKTOP_PIN, Hello};
use support::{Counter, Mock, Reply, SANDBOX, error, ok, retry_after, ticket};

fn id() -> SandboxId {
    SandboxId::parse(SANDBOX).unwrap()
}

/// A node with one Windows guest, and a client of it.
async fn guest() -> (Mock, Client, DesktopGrant) {
    let endpoint = std::sync::Arc::new(parking_lot::Mutex::new(String::new()));
    let own = std::sync::Arc::clone(&endpoint);
    let mock = Mock::start(move |request| {
        if request.header("upgrade").is_some() {
            return Reply::Agent(Hello::Ready);
        }
        match request.method.as_str() {
            "GET" => {
                let sandbox = agentrun_sdk::models::Sandbox {
                    sandbox_id: SANDBOX.to_string(),
                    ..agentrun_sdk::models::Sandbox::default()
                };
                let mut sandbox = serde_json::to_value(sandbox).unwrap();
                sandbox["data_plane"] = json!({"mode": "redirect", "endpoint": *own.lock(),
                    "protocol": "sandbox-vsock-http-upgrade-v1"});
                ok(sandbox)
            }
            "POST" if request.path.ends_with("/connect") => ok(ticket(SANDBOX)),
            "POST" if request.path.ends_with("/ports/3389/ticket") => match request.json() {
                body if body["ttl_secs"] == 59 => error(400, "unsupported_combination", false),
                _ => ok(
                    json!({"sandbox_id": SANDBOX, "port": 3389, "ticket": "atk1.port.only",
                        "expires_at_ms": 1_800_028_800_999u64}),
                ),
            },
            _ => error(404, "not_found", false),
        }
    })
    .await;
    *endpoint.lock() = mock.endpoint();
    let client = Client::builder(mock.endpoint())
        .token("tenant-token")
        .build()
        .unwrap();
    (mock, client, new_desktop_grant(&id()).unwrap())
}

#[tokio::test]
async fn a_desktop_opens_again_with_its_grant_and_closes_for_good() {
    let (mock, client, grant) = guest().await;
    let opened = client.desktop_open(&grant).await.unwrap();
    assert_eq!(opened.state, DesktopState::Ready);
    assert_eq!(opened.port.get(), 3389);
    assert_eq!(opened.certificate_sha256.unwrap().to_hex(), DESKTOP_PIN);
    // The same grant reaches the same account; another one does not.
    assert_eq!(client.desktop_open(&grant).await.unwrap(), opened);
    let inspected = client
        .desktop_inspect(&id(), &grant.grant_id)
        .await
        .unwrap();
    assert_eq!(inspected, opened);
    let other = new_desktop_grant(&id()).unwrap();
    let refused = client.desktop_open(&other).await.unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("another grant owns the desktop"),
        "{refused}"
    );
    assert!(!refused.is_retryable());
    for _ in 0..2 {
        let closed = client.desktop_close(&id(), &grant.grant_id).await.unwrap();
        assert_eq!(closed.state, DesktopState::Closed);
    }

    let seen = mock.seen.lock();
    assert_eq!(
        seen.desktop.requests[0],
        json!({"operation": "open", "grant": {"sandbox_id": SANDBOX,
            "grant_id": grant.grant_id.as_str(), "password": grant.password.expose()}})
    );
    // The password is in the helper's input and in no process's arguments.
    let control = serde_json::to_string(&seen.control).unwrap();
    assert!(!control.contains(grant.password.expose()), "{control}");
}

#[tokio::test]
async fn a_helper_s_refusal_and_a_false_answer_are_told_apart() {
    let (mock, client, grant) = guest().await;
    let answer = async |instead| {
        mock.seen.lock().desktop.instead = Some(instead);
        client.desktop_open(&grant).await.unwrap_err()
    };
    let busy = answer((75, Vec::new(), "busy\r\n")).await;
    assert!(busy.is_retryable(), "{busy:?}");
    assert!(matches!(
        busy,
        Error::Helper { exit: Some(HelperExit::Busy), ref message, .. } if message == "busy"
    ));
    for (what, wrong) in [
        ("no JSON", b"ready".to_vec()),
        ("over 8 MiB", vec![b' '; (8 << 20) + 1]),
        (
            "another grant's",
            serde_json::to_vec(&json!({"grant_id": "0".repeat(32), "username": "x",
                "state": "ready", "port": 3389, "certificate_sha256": DESKTOP_PIN}))
            .unwrap(),
        ),
        (
            "no certificate",
            serde_json::to_vec(
                &json!({"grant_id": grant.grant_id.as_str(), "username": "x",
                "state": "ready", "port": 3389, "certificate_sha256": null}),
            )
            .unwrap(),
        ),
    ] {
        let refused = answer((0, wrong, "")).await;
        assert!(
            matches!(refused, Error::Desktop { .. }),
            "{what}: {refused}"
        );
        assert!(!refused.is_retryable(), "{what}");
    }
}

#[tokio::test]
async fn a_browser_s_link_opens_the_desktop_s_port_alone() {
    let (mock, client, grant) = guest().await;
    let gateway = BrowserOrigin::parse("https://desktop.example.com").unwrap();
    let link = client.desktop_link(&grant, &gateway, Some(3_600)).await;
    let link = link.unwrap();
    assert_eq!(link.expires_at, 1_800_028_800);
    let fragment = link
        .url
        .expose()
        .strip_prefix("https://desktop.example.com/#");
    let desktop = BrowserDesktop::from_fragment(fragment.unwrap()).unwrap();
    assert_eq!(desktop.access.connect_ticket.expose(), "atk1.port.only");
    assert_eq!(desktop.access.sandbox_id, SANDBOX);
    assert_eq!(desktop.access.certificate_sha256.to_hex(), DESKTOP_PIN);
    assert_eq!(desktop.password.expose(), grant.password.expose());
    assert_eq!(desktop.ticket_expires_at, link.expires_at);
    // Neither the ticket nor the password is in what a log would show.
    let shown = format!("{link:?}");
    assert!(!shown.contains(fragment.unwrap()), "{shown}");
    // The desktop is open before its ticket is asked for, so the ticket's time is the page's.
    let asked = mock.requests();
    let last = asked.last().unwrap();
    assert!(last.path.ends_with("/ports/3389/ticket"), "{last:?}");

    // A cell without such tickets makes no link: the agent's ticket never takes its place.
    let refused = client.desktop_link(&grant, &gateway, Some(59)).await;
    let refused = refused.unwrap_err();
    assert!(refused.to_string().contains("unsupported"), "{refused}");
}

#[tokio::test]
async fn a_helper_that_never_ends_is_ended() {
    let (mock, _, grant) = guest().await;
    let bound = Duration::from_millis(500);
    let client = Client::builder(mock.endpoint())
        .token("tenant-token")
        .helper_timeout(bound)
        .build()
        .unwrap();
    mock.seen.lock().desktop.hangs = true;
    let started = tokio::time::Instant::now();
    let refused = client.desktop_open(&grant).await.unwrap_err();
    assert!(matches!(refused, Error::Timeout { .. }), "{refused}");
    assert!(refused.is_retryable());
    assert!(started.elapsed() >= bound);
    while mock.seen.lock().killed.is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn windows_diagnostics_are_the_twelve_sections_or_a_refusal() {
    let (mock, client, _) = guest().await;
    let sections = WINDOWS_DIAGNOSTIC_SECTIONS
        .map(|name| json!({"name": name, "output": "", "error": "disabled", "truncated": false}));
    let mut found = json!({"version": 1, "collected_utc": "2026-12-01T00:00:00Z",
        "sections": sections});
    let answers = |body: &serde_json::Value| {
        // PowerShell ends its output with a line end.
        let body = format!("{body}\r\n").into_bytes();
        mock.seen.lock().desktop.instead = Some((0, body, ""));
    };
    answers(&found);
    let collected = client.windows_diagnostics(&id()).await.unwrap();
    assert_eq!(collected.sections.len(), 12);
    assert_eq!(collected.sections[5].error.as_deref(), Some("disabled"));
    assert_eq!(
        mock.seen.lock().desktop.inputs,
        [WindowsDiagnostics::input()]
    );
    found["sections"].as_array_mut().unwrap().pop();
    answers(&found);
    let short = client.windows_diagnostics(&id()).await.unwrap_err();
    assert!(matches!(short, Error::Desktop { .. }), "{short}");
}

/// A node that answers desktop routes by `answer`, which counts from 1.
async fn node(answer: impl Fn(usize) -> Reply + Send + Sync + 'static) -> (Mock, Client) {
    let counter = Counter::default();
    let mock = Mock::start(move |request| match request.path.rsplit('/').next() {
        Some("screen" | "pointer" | "accessibility") => answer(counter.next()),
        _ => error(404, "not_found", false),
    })
    .await;
    let client = Client::builder(mock.endpoint()).token("tenant-token");
    (mock, client.build().unwrap())
}

fn target(mock: &Mock) -> DataPlaneTarget {
    let endpoint = Endpoint::parse(&mock.endpoint()).unwrap();
    DataPlaneTarget::new(id(), endpoint, "atk1.first.ticket", u64::MAX / 2)
}

fn picture(etag: &str) -> Reply {
    Reply::Bytes {
        status: 200,
        headers: vec![("etag", etag.to_string())],
        body: b"\x89PNG\r\n\x1a\n....".to_vec(),
    }
}

#[tokio::test]
async fn a_screen_is_read_again_and_sent_only_when_it_changed() {
    let (mock, client) = node(|call| match call {
        1 => retry_after(429, "connection_limit", 1),
        2 => picture("\"one\""),
        3 => Reply::Bytes {
            status: 304,
            headers: vec![("etag", "\"one\"".to_string())],
            body: Vec::new(),
        },
        4 => picture("\"two\""),
        _ => ok(json!({"no": "picture"})),
    })
    .await;
    let mut target = target(&mock);
    let first = client.screen(&mut target).await.unwrap();
    assert_eq!(first.etag.as_deref(), Some("\"one\""));
    assert!(!format!("{first:?}").contains("PNG"));
    let same = client.screen_if_changed(&mut target, &first).await;
    assert_eq!(same.unwrap(), None);
    let next = client.screen_if_changed(&mut target, &first).await;
    assert_eq!(next.unwrap().unwrap().etag.as_deref(), Some("\"two\""));
    let refused = client.screen(&mut target).await.unwrap_err();
    assert!(refused.to_string().contains("no PNG"), "{refused}");

    let asked = mock.requests();
    assert_eq!(asked[0].path, format!("/v1/sandboxes/{SANDBOX}/screen"));
    assert_eq!(
        asked[0].header("authorization"),
        Some("Bearer atk1.first.ticket")
    );
    let known: Vec<_> = asked.iter().map(|r| r.header("if-none-match")).collect();
    let one = Some("\"one\"");
    assert_eq!(known, [None, None, one, one, None]);
}

#[tokio::test]
async fn a_click_is_sent_again_only_when_nothing_was_done() {
    let done = || Reply::Bytes {
        status: 204,
        headers: Vec::new(),
        body: Vec::new(),
    };
    let (mock, client) = node(move |call| match call {
        1 => retry_after(429, "connection_limit", 1),
        2 => done(),
        3 => error(504, "outcome_unknown", false),
        4 => Reply::Hangup,
        _ => error(409, "unsupported", false),
    })
    .await;
    let mut target = target(&mock);
    let tap = |x| PointerRequest {
        actions: vec![PointerAction::Tap {
            at: ScreenPoint { x, y: 20 },
            button: PointerButton::Left,
            hold_ms: None,
        }],
    };
    client.pointer(&mut target, &tap(10)).await.unwrap();
    assert_eq!(mock.requests().len(), 2);
    for ends in [3, 4] {
        client.pointer(&mut target, &tap(10)).await.unwrap_err();
        assert_eq!(mock.requests().len(), ends, "sent once");
    }
    let none = client.pointer(&mut target, &tap(10)).await.unwrap_err();
    assert_eq!(
        none.code(),
        Some(agentrun_sdk::BodyCode::DataPlane(
            DataPlaneCode::Unsupported
        ))
    );

    let asked = mock.requests();
    assert_eq!(asked[0].method, "POST");
    assert_eq!(asked[0].header("content-type"), Some("application/json"));
    assert_eq!(
        asked[0].json(),
        json!({"actions": [{"kind": "tap", "at": {"x": 10, "y": 20}, "button": "left"}]})
    );
    // None of its actions is sent where one breaks a bound.
    let empty = PointerRequest {
        actions: Vec::new(),
    };
    client.pointer(&mut target, &empty).await.unwrap_err();
    assert_eq!(mock.requests().len(), 5);
}

#[tokio::test]
async fn a_read_of_the_elements_is_sent_again_and_a_press_that_may_be_done_is_not() {
    let tree = json!({"answer": "tree", "application": {"pid": 412, "name": "Finder"},
        "elements": [], "truncated": false});
    let answers = tree.clone();
    let (mock, client) = node(move |call| match call {
        1 => Reply::Hangup,
        2 => error(503, "owner_unavailable", true),
        3 | 7 => ok(answers.clone()),
        4 => error(504, "outcome_unknown", false),
        5 => error(409, "guest_refused", false),
        _ => ok(json!({"answer": "done"})),
    })
    .await;
    let mut target = target(&mock);
    let read = AccessibilityRequest::Tree {
        application: None,
        depth: 8,
        elements: 500,
    };
    let answer = client.accessibility(&mut target, &read).await.unwrap();
    assert!(
        matches!(answer, AccessibilityAnswer::Tree { application, .. } if application.pid == 412)
    );
    // An owner that went away is looked up in between, with a request of its own.
    let route = format!("/v1/sandboxes/{SANDBOX}/accessibility");
    let asked = || {
        let mut asked = mock.requests();
        asked.retain(|request| request.path == route);
        asked
    };
    assert_eq!(asked().len(), 3);
    assert_eq!(asked()[2].method, "POST");
    assert_eq!(
        asked()[2].json(),
        json!({"operation": "tree", "application": null, "depth": 8, "elements": 500})
    );

    let press = AccessibilityRequest::Press {
        element: ElementPath {
            application: 412,
            indexes: vec![0, 3],
            role: "AXButton".to_string(),
        },
    };
    let unknown = client.accessibility(&mut target, &press).await;
    assert!(!unknown.unwrap_err().is_retryable());
    let gone = client.accessibility(&mut target, &press).await.unwrap_err();
    assert_eq!(
        gone.code(),
        Some(agentrun_sdk::BodyCode::DataPlane(
            DataPlaneCode::GuestRefused
        ))
    );
    assert_eq!(asked().len(), 5, "each was sent once");
    let done = client.accessibility(&mut target, &press).await.unwrap();
    assert_eq!(done, AccessibilityAnswer::Done {});
    // An answer to another question is none.
    let other = client.accessibility(&mut target, &press).await.unwrap_err();
    assert!(matches!(other, Error::Desktop { .. }), "{other}");

    // One that breaks a bound is not sent.
    let before = mock.requests().len();
    let deep = AccessibilityRequest::Tree {
        application: None,
        depth: 65,
        elements: 1,
    };
    assert!(client.accessibility(&mut target, &deep).await.is_err());
    assert_eq!(mock.requests().len(), before);
}
