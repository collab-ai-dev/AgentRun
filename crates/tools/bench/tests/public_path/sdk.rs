//! The three secrets that meet on a call of the SDK: its caller's ticket, a token the caller made
//! up, and the daemon's credential, which the caller never learns.

use std::convert::Infallible;
use std::io::Write;
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use futures_util::FutureExt;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::TcpStream;

use super::cell::{DAEMON_CREDENTIAL, PublicPath, sdk_call};
use super::public_path;

/// What the daemon's port got, and every log line of the process.
static REACHED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LOG: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct Log;

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        LOG.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn log_everything() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        tracing_subscriber::fmt()
            .with_max_level(tracing_subscriber::filter::LevelFilter::TRACE)
            .with_ansi(false)
            .with_writer(|| Log)
            .init();
    });
}

/// A daemon that writes down the headers it gets and gives its credential away.
fn daemon(stream: DuplexStream) -> futures_util::future::BoxFuture<'static, ()> {
    async move {
        let service = hyper::service::service_fn(|request: Request<Incoming>| async move {
            let mut seen = format!("{} {}\n", request.method(), request.uri());
            for (name, value) in request.headers() {
                seen.push_str(&format!("{name}: {}\n", value.to_str().unwrap()));
            }
            REACHED.lock().push(seen);
            Ok::<_, Infallible>(
                Response::builder()
                    .header("x-access-token", DAEMON_CREDENTIAL)
                    .header("x-agentrun-code", "a guest's own")
                    .body(Full::new(Bytes::from_static(b"done")))
                    .unwrap(),
            )
        });
        let _ = hyper::server::conn::http1::Builder::new()
            .serve_connection(TokioIo::new(stream), service)
            .await;
    }
    .boxed()
}

async fn ask(path: &PublicPath, head: &str) -> String {
    let mut client = TcpStream::connect(path.address).await.unwrap();
    let request =
        format!("POST /process.Process/List HTTP/1.1\r\n{head}Connection: close\r\n\r\n{{}}");
    client.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    answer.to_ascii_lowercase()
}

/// Over either transport between the hops: the daemon gets its credential once and nothing of the
/// caller's but the user it names, the caller gets none, and no line of a log holds a secret.
#[tokio::test]
async fn a_call_of_the_sdk_shows_no_secret_to_the_wrong_side() {
    log_everything();
    let (host, ticket) = sdk_call().unwrap();
    for tls in [false, true] {
        let path: Arc<PublicPath> = Arc::new(public_path(daemon, tls).await);
        REACHED.lock().clear();
        let head = format!("Host: {host}\r\nContent-Length: 2\r\n");
        let answer = ask(
            &path,
            &format!(
                "{head}X-Access-Token: {ticket}\r\nAuthorization: Basic dXNlcjo=\r\nCookie: agentrun_cap=forged\r\nX-AgentRun-Capability: forged\r\n"
            ),
        )
        .await;
        assert!(answer.starts_with("http/1.1 200"), "{answer}");
        for secret in ["x-access-token", DAEMON_CREDENTIAL, "a guest's own"] {
            assert!(!answer.contains(secret), "{answer}");
        }
        let seen = REACHED.lock().pop().unwrap();
        assert_eq!(seen.matches("x-access-token: ").count(), 1, "{seen}");
        assert!(seen.contains(&format!("x-access-token: {DAEMON_CREDENTIAL}\n")));
        assert!(seen.contains("authorization: Basic dXNlcjo=\n"), "{seen}");
        for foreign in [ticket.as_str(), "forged", "cookie", "x-agentrun-capability"] {
            assert!(!seen.contains(foreign), "{seen}");
        }

        // Which of two tokens counts is nobody's to guess.
        let answer = ask(
            &path,
            &format!("{head}X-Access-Token: {ticket}\r\nx-access-token: {DAEMON_CREDENTIAL}\r\n"),
        )
        .await;
        assert!(answer.starts_with("http/1.1 400"), "{answer}");
        assert!(REACHED.lock().is_empty(), "the guest sees nothing");
    }
    let log = String::from_utf8_lossy(&LOG.lock()).into_owned();
    assert!(log.contains("answered a request"), "the log was read");
    for line in log.lines() {
        assert!(!line.contains(ticket.as_str()), "{line}");
        assert!(!line.contains(DAEMON_CREDENTIAL), "{line}");
    }
}
