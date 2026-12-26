//! Pages of two sandboxes in one real browser: what keeps them apart is the browser's rule of
//! origins, which no test without a browser can show.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::path::PathBuf;

use chromium::{Chromium, until_text};
use serde_json::json;
use support::*;
// What the browser's driver is built with. It stands beside the drill of the desktop's page.
use {futures_util as _, tokio_tungstenite as _};

#[allow(dead_code, reason = "the drill of the desktop's page asks more of it")]
#[path = "../../desktop-gateway/tests/drill/chromium.rs"]
mod chromium;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a drill: a Chromium at AGENTRUN_BROWSER"]
async fn a_page_of_one_sandbox_reads_nothing_of_another() {
    let owner = fake_owner().await;
    let control = FakeControl::default();
    control.route_tag_to(&owner.origin());
    // A browser leads every name below `localhost` to this host, and keeps `Secure` cookies there.
    let options = Options {
        browser_domain: Some("apps.localhost".to_owned()),
        ..Options::default()
    };
    let h = start(control, options).await;
    let (one, two) = (ID.to_owned(), sibling(2));
    let origin = |id: &str| format!("http://8080-{id}.apps.localhost:{}", h.address.port());
    let program = std::env::var_os("AGENTRUN_BROWSER").expect("AGENTRUN_BROWSER");
    let mut browser = Chromium::start(&PathBuf::from(program)).await;

    for id in [&two, &one] {
        let link = format!("{}/?cap={}&a=1", origin(id), ticket(id, 8080));
        browser.open(&link).await;
        // The ticket has left the address, and the page's scripts do not see its cookie.
        let shown = "document.readyState === 'complete' && location.href";
        assert_eq!(
            until_text(&mut browser, shown).await,
            format!("{}/?a=1", origin(id))
        );
        assert_eq!(browser.eval("document.cookie").await, "");
        assert_eq!(browser.eval("localStorage.length").await, 0);
        browser.eval("localStorage.setItem('mine', 'x')").await;
        let own = "fetch('/again').then((answer) => answer.status)";
        assert_eq!(browser.eval(own).await, 200, "{:?}", owner.last());
    }

    // The page of the first asks for the second's, whose cookie this browser holds.
    let other = origin(&two);
    let read = format!(
        "fetch('{other}/secret', {{credentials: 'include'}}).then((a) => a.text(), (e) => e.name)"
    );
    assert_eq!(browser.eval(&read).await, "TypeError");
    let frame = format!(
        "new Promise((done) => {{
            const frame = document.createElement('iframe');
            frame.onload = () => {{
                try {{ done(frame.contentWindow.localStorage.length); }} catch (e) {{ done(e.name); }}
            }};
            frame.src = '{other}/';
            document.body.append(frame);
        }})"
    );
    assert_eq!(browser.eval(&frame).await, json!("SecurityError"));
}
