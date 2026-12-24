//! A headless Chromium with a profile of its own, driven over its debug socket.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const WAIT: Duration = Duration::from_secs(30);

/// A browser with a profile of its own, and the one page it shows, driven over its debug socket.
pub struct Chromium {
    page: WebSocketStream<TcpStream>,
    next: u64,
    /// Every event since the last [`Chromium::open`].
    events: Vec<Value>,
    _process: Child,
    _profile: tempfile::TempDir,
}

impl Chromium {
    pub async fn start(program: &Path) -> Self {
        let profile = tempfile::tempdir().unwrap();
        let process = Command::new(program)
            .args([
                "--headless=new",
                "--remote-debugging-port=0",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-sync",
                // The keys of the person at this computer are not its business.
                "--use-mock-keychain",
                "--password-store=basic",
            ])
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let written = profile.path().join("DevToolsActivePort");
        let port = until("debug port of the browser", async || {
            let text = std::fs::read_to_string(&written).ok()?;
            text.lines().next()?.parse::<u16>().ok()
        })
        .await;
        let path = until("page of the browser", async || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
            let ask = format!("GET /json/list HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\n\r\n");
            stream.write_all(ask.as_bytes()).await.ok()?;
            // The browser keeps the connection, so its list ends where the JSON does.
            let mut answer = Vec::new();
            let targets: Value = loop {
                if stream.read_buf(&mut answer).await.ok()? == 0 {
                    return None;
                }
                let text = String::from_utf8_lossy(&answer);
                let body = text.split_once("\r\n\r\n").map(|(_, body)| body);
                if let Some(Ok(list)) = body.map(serde_json::from_str) {
                    break list;
                }
            };
            let page = targets.as_array()?.iter().find(|t| t["type"] == "page")?;
            let url = page["webSocketDebuggerUrl"].as_str()?;
            Some(url[url.find("/devtools")?..].to_string())
        })
        .await;
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let request = format!("ws://127.0.0.1:{port}{path}");
        let request = request.into_client_request().unwrap();
        let (page, _) = tokio_tungstenite::client_async(request, stream)
            .await
            .unwrap();
        let mut chromium = Chromium {
            page,
            next: 0,
            events: Vec::new(),
            _process: process,
            _profile: profile,
        };
        for domain in ["Runtime", "Page", "Log", "Network"] {
            chromium.call(&format!("{domain}.enable"), json!({})).await;
        }
        let watch = "globalThis.violations = []; addEventListener('securitypolicyviolation', \
                     (e) => violations.push(`${e.violatedDirective} ${e.blockedURI}`));";
        chromium
            .call(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source": watch}),
            )
            .await;
        chromium
    }

    pub async fn call(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        let text = json!({"id": id, "method": method, "params": params}).to_string();
        self.page.send(Message::Text(text.into())).await.unwrap();
        loop {
            let message = tokio::time::timeout(WAIT, self.page.next()).await;
            let Message::Text(text) = message.expect(method).unwrap().unwrap() else {
                continue;
            };
            let mut value: Value = serde_json::from_str(&text).unwrap();
            if value["id"] == id {
                assert!(value["error"].is_null(), "{method}: {value}");
                return value["result"].take();
            }
            self.events.push(value);
        }
    }

    pub async fn eval(&mut self, script: &str) -> Value {
        let params = json!({"expression": script, "awaitPromise": true, "returnByValue": true});
        let mut result = self.call("Runtime.evaluate", params).await;
        assert!(result["exceptionDetails"].is_null(), "{script}: {result}");
        result["result"]["value"].take()
    }

    /// Loads `url` as a new document.
    pub async fn open(&mut self, url: &str) {
        // An address that differs behind the # alone would load nothing.
        self.call("Page.navigate", json!({"url": "about:blank"}))
            .await;
        self.events.clear();
        self.call("Page.navigate", json!({ "url": url })).await;
    }

    /// Waits until the page's state says `part`.
    pub async fn says(&mut self, part: &str) {
        let end = tokio::time::Instant::now() + WAIT;
        loop {
            let state = self
                .eval("document.getElementById('state')?.textContent ?? ''")
                .await;
            if state.as_str().unwrap_or_default().contains(part) {
                return;
            }
            assert!(
                tokio::time::Instant::now() < end,
                "the page says {state}, not {part:?}: {:?}",
                self.complaints()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub fn of(&self, method: &str) -> impl Iterator<Item = &Value> {
        let events = self.events.iter();
        events
            .filter(move |event| event["method"] == method)
            .map(|event| &event["params"])
    }

    /// What the browser's console and its log hold.
    fn complaints(&self) -> Vec<String> {
        let thrown = self
            .of("Runtime.exceptionThrown")
            .map(|e| e["exceptionDetails"].to_string());
        let logged = self
            .of("Log.entryAdded")
            .map(|e| e["entry"]["text"].to_string());
        let called = self
            .of("Runtime.consoleAPICalled")
            .map(|e| e["args"].to_string());
        thrown.chain(logged).chain(called).collect()
    }

    /// The bytes that came over the network, heads included.
    pub fn received(&self) -> u64 {
        self.of("Network.loadingFinished")
            .filter_map(|e| e["encodedDataLength"].as_f64())
            .map(|bytes| bytes as u64)
            .sum()
    }
}

/// Polls `ask` until it answers.
pub async fn until<T>(what: &str, mut ask: impl AsyncFnMut() -> Option<T>) -> T {
    let end = tokio::time::Instant::now() + WAIT;
    loop {
        if let Some(answer) = ask().await {
            return answer;
        }
        assert!(tokio::time::Instant::now() < end, "no {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Waits until `script` answers a text.
pub async fn until_text(browser: &mut Chromium, script: &str) -> String {
    let end = tokio::time::Instant::now() + WAIT;
    loop {
        if let Value::String(text) = browser.eval(script).await {
            return text;
        }
        assert!(tokio::time::Instant::now() < end, "{script}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
