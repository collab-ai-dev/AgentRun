//! What an operator sees of the public ingress. The metric families belong to the process, so the
//! tests that count them run one at a time, in a binary of their own.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_dp_ingress::{CutSide, METRICS, RequestPhase, SdkOutcome, TicketCheck};
use parking_lot::Mutex;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tracing_subscriber::fmt::MakeWriter;

const HOST: &str = "ingress.example.com";

/// One test at a time.
static COUNTED: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    /// Everything the test's thread logs from now on, from `debug` up, as text.
    fn capture() -> (Self, tracing::subscriber::DefaultGuard) {
        let log = Log::default();
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter("agentrun=debug")
            .with_ansi(false)
            .with_writer(log.clone())
            .finish();
        (log, tracing::subscriber::set_default(subscriber))
    }

    fn lines(&self, level: &str) -> Vec<String> {
        String::from_utf8(self.0.lock().clone())
            .unwrap()
            .lines()
            .filter(|line| line.contains(level))
            .map(str::to_owned)
            .collect()
    }
}

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Log {
    type Writer = Log;

    fn make_writer(&self) -> Log {
        self.clone()
    }
}

async fn one_owner() -> (Harness, FakeOwner) {
    let owner = fake_owner().await;
    let control = FakeControl::default();
    control.route_tag_to(&owner.origin());
    (start(control, Options::default()).await, owner)
}

async fn until(what: &str, holds: impl Fn() -> bool) {
    let began = Instant::now();
    while !holds() {
        assert!(began.elapsed() < Duration::from_secs(5), "{what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn a_failed_request_writes_one_warning_that_names_it_and_no_secret() {
    let _one = COUNTED.lock().await;
    let (h, owner) = one_owner().await;
    let (log, _guard) = Log::capture();
    // The sandbox left its first node, and no API server says where it went.
    owner.set(Behavior::NotHere);
    let token = ticket(ID, 8080);
    let raw = get(
        h.address,
        HOST,
        &path_target(8080, "/private/file?q=1", &token),
        &[],
    )
    .await;
    assert_eq!(raw.status, 503, "{raw:?}");
    let warnings = log.lines(" WARN ");
    assert_eq!(warnings.len(), 1, "{warnings:#?}");
    let id = raw.header("x-agentrun-request-id").unwrap().to_owned();
    for named in [
        "code=owner_unavailable",
        "status=503",
        "method=GET",
        "route=\"path\"",
        "port=8080",
        ID,
    ] {
        assert!(warnings[0].contains(named), "{named} in {warnings:?}");
    }
    assert!(
        warnings[0].replace('-', "").contains(&id),
        "{id} in {warnings:?}"
    );

    // A relayed answer and a refused ticket are lines for whoever asks for them.
    owner.set(Behavior::Echo);
    get(
        h.address,
        HOST,
        &path_target(8080, "/private/file", &token),
        &[],
    )
    .await;
    get(
        h.address,
        HOST,
        &path_target(9090, "/private/file", &token),
        &[],
    )
    .await;
    assert_eq!(log.lines(" WARN ").len(), 1);
    let requests: Vec<String> = log
        .lines(" DEBUG ")
        .into_iter()
        .filter(|line| line.contains("request_id="))
        .collect();
    assert_eq!(requests.len(), 2, "{requests:#?}");
    for line in log.lines("") {
        for secret in ["cap=", "atk1", token.as_str(), "private"] {
            assert!(!line.contains(secret), "{secret} in {line}");
        }
    }
}

#[tokio::test]
async fn a_thousand_refusals_write_ten_lines_a_second_and_the_count_of_the_others() {
    let _one = COUNTED.lock().await;
    let h = start(
        FakeControl::default(),
        Options {
            admission: relays(0),
            ..Options::default()
        },
    )
    .await;
    let (log, _guard) = Log::capture();
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let request = format!("GET {target} HTTP/1.1\r\nHost: {HOST}\r\n");
    let began = Instant::now();
    let mut stream = TcpStream::connect(h.address).await.unwrap();
    let (mut read, mut write) = stream.split();
    let mut text = String::new();
    let asked = format!("{request}\r\n").repeat(999) + &request + "Connection: close\r\n\r\n";
    let (_, wrote) = tokio::join!(
        async { read.read_to_string(&mut text).await.unwrap() },
        write.write_all(asked.as_bytes())
    );
    wrote.unwrap();
    assert_eq!(text.matches("HTTP/1.1 429").count(), 1_000);

    let counts = || -> Vec<u64> {
        log.lines("held_back=")
            .iter()
            .map(|line| {
                let count = line.split("held_back=").nth(1).unwrap();
                count.split(' ').next().unwrap().parse().unwrap()
            })
            .collect()
    };
    let refusals = || log.lines(" refused a request ").len();
    until("every refusal is a line or counted", || {
        refusals() as u64 + counts().iter().sum::<u64>() == 1_000
    })
    .await;
    // On a slow machine the refusals take more than one window.
    let windows = began.elapsed().as_secs() as usize + 1;
    assert!(refusals() <= 10 * windows, "{} in {windows}", refusals());
    assert!(counts().len() <= windows);
    assert!(log.lines("held_back=")[0].contains("code=connection_limit"));
}

#[tokio::test]
async fn a_tickets_second_check_is_remembered_and_each_phase_is_timed() {
    let _one = COUNTED.lock().await;
    let (h, _owner) = one_owner().await;
    let checks = |check| METRICS.ticket_checks_total.get(check);
    let phases = || {
        [
            RequestPhase::Verify,
            RequestPhase::Lookup,
            RequestPhase::Connect,
            RequestPhase::Head,
        ]
        .map(|phase| METRICS.phase_duration_seconds.count_of(phase))
    };
    let (full, remembered) = (checks(TicketCheck::Full), checks(TicketCheck::Remembered));
    let (refused, before) = (checks(TicketCheck::Refused), phases());
    let target = path_target(8080, "/", &ticket(ID, 8080));
    for _ in 0..2 {
        assert_eq!(get(h.address, HOST, &target, &[]).await.status, 200);
    }
    assert_eq!(checks(TicketCheck::Full), full + 1);
    assert_eq!(checks(TicketCheck::Remembered), remembered + 1);
    assert_eq!(checks(TicketCheck::Refused), refused);
    assert_eq!(phases(), before.map(|count| count + 2));

    let target = path_target(8080, "/", &foreign_ticket(8080));
    assert_eq!(get(h.address, HOST, &target, &[]).await.status, 401);
    assert_eq!(checks(TicketCheck::Refused), refused + 1);
    assert_eq!(METRICS.relay_limit.value(), 64);
}

#[tokio::test]
async fn a_request_to_the_sdk_origin_is_counted_by_how_it_ended() {
    let _one = COUNTED.lock().await;
    let (h, _owner) = one_owner().await;
    let counts = || {
        [
            SdkOutcome::PassedOn,
            SdkOutcome::RefusedTicket,
            SdkOutcome::RefusedCall,
            SdkOutcome::NoOwner,
            SdkOutcome::LateOwner,
            SdkOutcome::Full,
        ]
        .map(|outcome| METRICS.sdk_calls_total.get(outcome))
    };
    let before = counts();
    let host = format!("49983-{ID}.{SDK_DOMAIN}");
    let good = format!("X-Access-Token: {}", ticket(ID, 49983));
    let foreign = format!("X-Access-Token: {}", foreign_ticket(49983));
    let other_port = format!("X-Access-Token: {}", ticket(ID, 8080));
    for (header, status) in [(&good, 200), (&foreign, 401), (&other_port, 403)] {
        let raw = get(h.address, &host, "/files", &[header]).await;
        assert_eq!(raw.status, status, "{raw:?}");
    }
    // The path origin is another's.
    let target = path_target(8080, "/", &ticket(ID, 8080));
    assert_eq!(get(h.address, HOST, &target, &[]).await.status, 200);
    let mut expected = before;
    for ended in &mut expected[..3] {
        *ended += 1;
    }
    assert_eq!(counts(), expected);
}

/// The sides that ended relays: owner, client, stop.
fn cut() -> [u64; 3] {
    [CutSide::Owner, CutSide::Client, CutSide::Stop].map(|side| METRICS.relays_cut_total.get(side))
}

/// A client that has the head and the first piece of an answer that goes on.
async fn half_read(h: &Harness) -> TcpStream {
    let mut stream = TcpStream::connect(h.address).await.unwrap();
    let target = path_target(8080, "/", &ticket(ID, 8080));
    stream
        .write_all(format!("GET {target} HTTP/1.1\r\nHost: {HOST}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut read = [0; 4096];
    let mut text = Vec::new();
    while !text.ends_with(b"xxxxx\r\n") {
        let size = stream.read(&mut read).await.unwrap();
        assert!(size > 0, "{}", String::from_utf8_lossy(&text));
        text.extend_from_slice(&read[..size]);
    }
    stream
}

#[tokio::test]
async fn a_relay_that_ends_early_is_counted_by_who_ended_it() {
    let _one = COUNTED.lock().await;
    let (h, owner) = one_owner().await;
    let mut expected = cut();

    // Whole answers are none, with and without a body.
    let target = path_target(8080, "/", &ticket(ID, 8080));
    assert_eq!(get(h.address, HOST, &target, &[]).await.status, 200);
    let head = format!("HEAD {target} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n");
    assert_eq!(send_raw(h.address, head.as_bytes()).await.status, 200);
    owner.set(Behavior::Drip(3, Duration::from_millis(1)));
    assert_eq!(get(h.address, HOST, &target, &[]).await.status, 200);
    assert_eq!(cut(), expected);

    owner.set(Behavior::Broken);
    let mut client = half_read(&h).await;
    let mut rest = Vec::new();
    let _ = client.read_to_end(&mut rest).await;
    assert!(
        !rest.ends_with(b"0\r\n\r\n"),
        "the client sees a broken body"
    );
    expected[0] += 1;
    assert_eq!(cut(), expected);

    owner.set(Behavior::Quiet);
    drop(half_read(&h).await);
    expected[1] += 1;
    until("the client's leave is counted", || cut() == expected).await;

    let _client = half_read(&h).await;
    h.drain.stop(stop(0, 50), std::future::pending()).await;
    expected[2] += 1;
    until("the drain's end is counted", || cut() == expected).await;
}

#[tokio::test]
async fn a_body_that_cannot_be_sent_again_is_counted() {
    let _one = COUNTED.lock().await;
    let (h, owner) = one_owner().await;
    owner.set(Behavior::NotHereAfterBody);
    let before = METRICS.body_resend_refused_total.value();
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let large = "a".repeat(agentrun_dp_ingress::KEPT_BYTES + 1);
    let refused = post(h.address, HOST, &target, &[], &large).await;
    assert_eq!(refused.status, 503);
    assert_eq!(METRICS.body_resend_refused_total.value(), before + 1);
}
