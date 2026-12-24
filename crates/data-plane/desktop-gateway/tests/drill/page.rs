//! The built page in a real browser, against this gateway and the fake owner and guest: what a
//! unit test cannot see is whether the browser accepts the page under the gateway's own headers,
//! and whether the RDP client reaches the guest.

use std::path::PathBuf;

use agentrun_desktop_protocol::BrowserDesktop;
use serde_json::json;

use super::*;
use chromium::{Chromium, until, until_text};

#[path = "chromium.rs"]
mod chromium;

/// Waits for the end of a session: its screen is hidden and the state says why.
async fn until_ended(browser: &mut Chromium) {
    let ended = "document.getElementById('screen').hidden && \
                 document.getElementById('state').textContent";
    let state = until_text(browser, ended).await;
    eprintln!("a session ended with {state:?}");
    assert!(!state.is_empty() && state != "Connecting", "{state}");
}

impl Harness {
    /// The fragment of a link for the guest, changed by `change`.
    async fn fragment(&self, change: impl FnOnce(&mut BrowserDesktop)) -> String {
        let now = std::time::SystemTime::now();
        let now = now.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let mut desktop = BrowserDesktop {
            access: self.access().await,
            username: "agentrun-d1".to_string(),
            password: Secret::new(format!("Aa1!{}", "0f".repeat(32))),
            ticket_expires_at: now + 3600,
        };
        change(&mut desktop);
        desktop.to_fragment().unwrap().expose().to_string()
    }

    fn connections(&self) -> usize {
        self.guest.connections.load(Ordering::SeqCst)
    }

    async fn reached(&self, connections: usize) {
        until("connection to the guest", async || {
            (self.connections() >= connections).then_some(())
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a drill: a Chromium at AGENTRUN_BROWSER, and at AGENTRUN_DESKTOP_PAGE the page that build.mjs wrote"]
async fn the_page_opens_a_desktop_in_a_browser() {
    let from = |name: &str| PathBuf::from(std::env::var_os(name).expect(name));
    let h = Harness::start_page(&from("AGENTRUN_DESKTOP_PAGE")).await;
    let mut browser = Chromium::start(&from("AGENTRUN_BROWSER")).await;
    let origin = format!("http://{}", h.address);

    // Without a link the page says what it is for.
    browser.open(&origin).await;
    browser.says("opens a desktop from a link").await;
    assert_eq!(browser.eval("violations").await, json!([]));

    // Links that reach no login: another certificate, another owner, a refused ticket, an ended
    // one, and one that is none.
    let elsewhere = "http://169.254.169.254:80";
    let refusals = [
        (
            h.fragment(|d| d.access.certificate_sha256 = [7; 32].into())
                .await,
            "closed or copied",
        ),
        (
            h.fragment(|d| d.access.data_plane_endpoint = elsewhere.to_string())
                .await,
            "does not open that desktop",
        ),
        (
            h.fragment(|d| d.access.connect_ticket = Secret::new("atk1.other.signature"))
                .await,
            "can no longer connect",
        ),
        (
            h.fragment(|d| d.ticket_expires_at = 1).await,
            "can no longer connect",
        ),
        ("bm9uZQ".to_string(), "opens a desktop from a link"),
    ];
    for (fragment, words) in &refusals {
        browser.open(&format!("{origin}/#{fragment}")).await;
        browser.says(words).await;
        assert_eq!(browser.eval("location.href").await, format!("{origin}/"));
    }
    assert_eq!(h.guest.live.load(Ordering::SeqCst), 0);

    // The good one, in a browser that holds nothing of the page yet.
    browser.call("Network.clearBrowserCache", json!({})).await;
    let good = h.fragment(|_| {}).await;
    let before = h.connections();
    browser.open(&format!("{origin}/#{good}")).await;
    h.reached(before + 1).await;
    // The client speaks CredSSP inside the guest's TLS: a DER sequence.
    until("login of the client", async || {
        let read = h.guest.first_read.lock().await;
        read.first().is_some_and(|byte| *byte == 0x30).then_some(())
    })
    .await;
    // The fake guest answers with an echo, which is no login: the session ends in words, and the
    // screen is gone.
    until_ended(&mut browser).await;
    let first = browser.received();
    assert_eq!(browser.eval("violations").await, json!([]));
    // No request names the link, and nothing keeps it.
    assert_eq!(browser.eval("location.href").await, format!("{origin}/"));
    for sent in browser.of("Network.requestWillBeSent") {
        let sent = &sent["request"];
        assert!(sent["urlFragment"].is_null() || sent["url"] == format!("{origin}/"));
        assert!(!sent["url"].as_str().unwrap().contains(&good), "{sent}");
        assert!(!sent["headers"].to_string().contains(&good), "{sent}");
    }
    let kept = "[document.cookie, localStorage.length, sessionStorage.length]";
    assert_eq!(browser.eval(kept).await, json!(["", 0, 0]));

    // A second visit asks for the page alone.
    browser.open(&origin).await;
    browser.says("opens a desktop from a link").await;
    let second = browser.received();
    eprintln!("the first visit received {first} bytes, the second {second}");
    assert!(second < 10 << 10, "{second}");

    // A new link in the open page is followed, and leaves the address too.
    let before = h.connections();
    browser.eval(&format!("location.hash = '#{good}'")).await;
    h.reached(before + 1).await;
    assert_eq!(browser.eval("location.hash").await, "");
    until_ended(&mut browser).await;

    // One of another sandbox asks before it leaves an open session.
    *h.guest.pace.lock().await = [Duration::from_secs(3), Duration::ZERO];
    let before = h.connections();
    browser.eval(&format!("location.hash = '#{good}'")).await;
    h.reached(before + 1).await;
    let other = h
        .fragment(|d| d.access.sandbox_id = OTHER_SANDBOX.to_string())
        .await;
    browser.eval(&format!("location.hash = '#{other}'")).await;
    let asked = "document.getElementById('ask').open && \
                 document.getElementById('question').textContent";
    let question = until_text(&mut browser, asked).await;
    assert!(
        question.contains(SANDBOX) && question.contains(OTHER_SANDBOX),
        "{question}"
    );
    browser.eval("document.getElementById('no').click()").await;
    let requests = h.owner.requests.load(Ordering::SeqCst);
    until_ended(&mut browser).await;
    assert_eq!(h.owner.requests.load(Ordering::SeqCst), requests);

    // A script that something writes into the page does not run.
    browser
        .eval(
            "{ const s = document.createElement('script'); s.textContent = 'globalThis.ran = 1'; \
             document.body.append(s); }",
        )
        .await;
    assert_eq!(browser.eval("typeof ran").await, "undefined");
    let violations = browser.eval("violations.join()").await;
    let violations = violations.as_str().unwrap();
    assert!(violations.contains("script-src"), "{violations}");
}
