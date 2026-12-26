//! A Windows desktop through the guest's one-shot helper: the request on its standard input, its
//! descriptor, and each way it may refuse.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use agentrun_desktop_protocol::BrowserDesktop;
use agentrun_sdk::{
    BrowserOrigin, Client, DesktopGrant, DesktopState, Error, ErrorExt, HelperExit, SandboxId,
    new_desktop_grant,
};
use serde_json::json;
use support::agent::{DESKTOP_PIN, Hello};
use support::{Mock, Reply, SANDBOX, error, ok, ticket};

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
