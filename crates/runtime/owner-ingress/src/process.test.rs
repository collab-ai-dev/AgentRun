use std::time::Duration;

use super::*;
use crate::channel::tests::{next_answer, state, to_net};
use crate::service::tests::harness;
use crate::upgrade::Inherited;

#[tokio::test]
async fn a_failed_candidate_is_killed_and_the_process_serves_on() {
    let h = harness();
    let directory = tempfile::tempdir().unwrap();
    let mut inherited = Inherited::default();
    let listeners = Listeners::take_or_bind(
        &mut inherited,
        &(),
        "127.0.0.1:0".parse().unwrap(),
        &directory.path().join("net.sock"),
    )
    .unwrap();
    let data = listeners.data.local_addr().unwrap();
    let mode = std::fs::metadata(directory.path().join("net.sock")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(mode.permissions().mode() & 0o777, 0o600);

    let process = Arc::new(NetworkProcess::new(
        Arc::clone(&h.ingress),
        None,
        ListenerTransport::cleartext(),
        PathBuf::from("true"),
        Vec::new(),
    ));
    let (upgrades, receiver) = tokio::sync::mpsc::channel(1);
    let stop = CancellationToken::new();
    let running = tokio::spawn({
        let process = Arc::clone(&process);
        let stop = stop.clone();
        async move { process.run(listeners, inherited, receiver, stop).await }
    });
    upgrades.send(()).await.unwrap();
    // The request is taken and its candidate started in one step of the process; how long the
    // candidate lives is the host's.
    let given_back = async {
        while upgrades.capacity() == 0 || !process.guard.try_begin() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(15), given_back)
        .await
        .expect("the failed upgrade gave its right back");
    assert!(
        !running.is_finished(),
        "a candidate that never answers changes nothing"
    );
    assert!(tokio::net::TcpStream::connect(data).await.is_ok());
    process.guard.release();
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(15), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

async fn scrape(address: std::net::SocketAddr) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream
        .write_all(b"GET /metrics HTTP/1.1\r\nHost: metrics\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut answer = String::new();
    tokio::time::timeout(Duration::from_secs(20), stream.read_to_string(&mut answer))
        .await
        .unwrap()
        .unwrap();
    answer
}

#[tokio::test]
async fn the_process_serves_its_metrics_on_the_listener_it_binds_or_inherits() {
    static REGISTRY: agentrun_metrics::Registry = agentrun_metrics::Registry::new();
    crate::metrics::register(&REGISTRY);
    let h = harness();
    let directory = tempfile::tempdir().unwrap();
    let mut inherited = Inherited::default();
    let mut listeners = Listeners::take_or_bind(
        &mut inherited,
        &(),
        "127.0.0.1:0".parse().unwrap(),
        &directory.path().join("net.sock"),
    )
    .unwrap();
    assert!(listeners.metrics.is_none(), "nothing was inherited");
    let any = "127.0.0.1:0".parse().unwrap();
    listeners
        .take_or_bind_metrics(&mut inherited, &(), any)
        .unwrap();
    let address = listeners.metrics.as_ref().unwrap().local_addr().unwrap();
    // What a restart's process inherits: the descriptors the unit kept, by name.
    let kept = listeners.duplicate().unwrap();

    let process = Arc::new(
        NetworkProcess::new(
            Arc::clone(&h.ingress),
            None,
            ListenerTransport::cleartext(),
            PathBuf::from("true"),
            Vec::new(),
        )
        .with_metrics(&REGISTRY, MetricsAccess::default()),
    );
    let (_upgrades, receiver) = tokio::sync::mpsc::channel(1);
    let stop = CancellationToken::new();
    let running = tokio::spawn({
        let process = Arc::clone(&process);
        let stop = stop.clone();
        async move { process.run(listeners, inherited, receiver, stop).await }
    });
    let answer = scrape(address).await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(
        answer.contains("# TYPE agentrun_net_sessions_open gauge\n"),
        "{answer}"
    );
    for series in [
        "agentrun_net_session_refusals_total{reason=\"state\"} ",
        "agentrun_net_session_route_waits_total{outcome=\"moved\"} ",
        "agentrun_net_wakes_total{outcome=\"resumed\"} ",
        "agentrun_net_relay_bytes_total{direction=\"up\"} ",
        "agentrun_events_total{event=\"invalid_request_id\"} ",
        "# TYPE agentrun_http_requests_total counter\n",
        "# TYPE agentrun_http_request_duration_seconds histogram\n",
        "agentrun_log_events_dropped_total ",
    ] {
        assert!(answer.contains(series), "{series}: {answer}");
    }
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(15), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    // The next process takes the three listeners by name and serves the same address.
    let mut inherited = Inherited::of([
        (DATA_LISTENER, kept.data),
        (CHANNEL_LISTENER, kept.channel),
        (METRICS_LISTENER, kept.metrics.unwrap()),
    ]);
    let mut listeners = Listeners::take_or_bind(
        &mut inherited,
        &(),
        "127.0.0.1:0".parse().unwrap(),
        &directory.path().join("net.sock"),
    )
    .unwrap();
    listeners
        .take_or_bind_metrics(&mut inherited, &(), any)
        .unwrap();
    assert!(inherited.is_empty());
    assert_eq!(
        listeners.metrics.as_ref().unwrap().local_addr().unwrap(),
        address
    );
    let (_upgrades, receiver) = tokio::sync::mpsc::channel(1);
    let stop = CancellationToken::new();
    let running = tokio::spawn({
        let process = Arc::clone(&process);
        let stop = stop.clone();
        async move { process.run(listeners, inherited, receiver, stop).await }
    });
    let answer = scrape(address).await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(15), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

/// A candidate that takes the state, says that it serves and stays until its predecessor goes.
/// It accepts nothing.
const CANDIDATE: &str = r#"
fd=${AGENTRUN_NET_UPGRADE##*handoff=}; fd=${fd%%,*}
printf P >&"$fd"; head -c 1 <&"$fd" >/dev/null; printf R >&"$fd"; cat <&"$fd" >/dev/null
"#;

/// What a process asked of its unit.
#[derive(Debug, Default)]
struct Asked {
    said: parking_lot::Mutex<Vec<String>>,
    /// The service manager takes its time to hear of a main process.
    slow: AtomicBool,
}

impl Asked {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.said.lock())
    }
}

impl Unit for Asked {
    fn main_process(&self, pid: u32) {
        let me = pid == std::process::id();
        let who = if me { "this process" } else { "the candidate" };
        self.said.lock().push(format!("main is {who}"));
        if self.slow.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    fn keep(&self, name: &str, _fd: std::os::fd::BorrowedFd<'_>) {
        self.said.lock().push(format!("keep {name}"));
    }

    fn forget(&self, name: &str) {
        self.said.lock().push(format!("forget {name}"));
    }
}

#[test]
fn a_kept_listener_is_used_only_where_the_process_is_configured() {
    let directory = tempfile::tempdir().unwrap();
    let (here, there) = (
        directory.path().join("net.sock"),
        directory.path().join("moved.sock"),
    );
    let asked = Asked::default();
    let any: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let mut none = Inherited::default();
    let first = Listeners::take_or_bind(&mut none, &asked, any, &here).unwrap();
    assert_eq!(asked.take(), ["keep data", "keep net"]);
    let port = first.data.local_addr().unwrap().port();
    let kept = |listeners: &Listeners| {
        let kept = listeners.duplicate().unwrap();
        Inherited::of([(DATA_LISTENER, kept.data), (CHANNEL_LISTENER, kept.channel)])
    };

    // The same places: nothing is bound, and nothing asked.
    let bound = SocketAddr::from(([127, 0, 0, 1], port));
    let again = Listeners::take_or_bind(&mut kept(&first), &asked, bound, &here).unwrap();
    assert_eq!(again.data.local_addr().unwrap(), bound);
    assert!(asked.take().is_empty());

    // Only one of the two was kept: the other alone is bound.
    let mut half = kept(&first);
    drop(half.take(CHANNEL_LISTENER));
    let halved = Listeners::take_or_bind(&mut half, &asked, bound, &here).unwrap();
    assert_eq!(halved.data.local_addr().unwrap(), bound);
    assert_eq!(asked.take(), ["keep net"]);

    // A candidate moves no listener: its predecessor may serve on.
    let mut candidate = kept(&first);
    candidate.from_predecessor = true;
    let refused = Listeners::take_or_bind(&mut candidate, &asked, bound, &there);
    assert!(
        matches!(refused, Err(crate::IngressError::ListenerMoved { .. })),
        "{refused:?}"
    );
    assert!(asked.take().is_empty());

    // Moved to every address of the same port, which the old one covers a part of.
    let mut moved = kept(&first);
    drop((first, again, halved));
    let everywhere = SocketAddr::from(([0, 0, 0, 0], port));
    let listeners = Listeners::take_or_bind(&mut moved, &asked, everywhere, &there).unwrap();
    assert_eq!(listeners.data.local_addr().unwrap(), everywhere);
    assert_eq!(
        asked.take(),
        ["forget data", "keep data", "forget net", "keep net"]
    );
    std::os::unix::net::UnixStream::connect(&there).unwrap();
}

/// Linux: elsewhere the kernel's own limit is below the queue.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn an_inherited_listener_queues_as_many_as_one_that_the_process_binds() {
    let directory = tempfile::tempdir().unwrap();
    let kept = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    rustix::net::listen(&kept, 1).unwrap();
    let at = kept.local_addr().unwrap();
    let mut inherited = Inherited::of([(DATA_LISTENER, OwnedFd::from(kept))]);
    let socket = directory.path().join("net.sock");
    let _listeners = Listeners::take_or_bind(&mut inherited, &(), at, &socket).unwrap();
    // Nobody accepts.
    let mut dials = tokio::task::JoinSet::new();
    for _ in 0..24 {
        dials.spawn(tokio::net::TcpStream::connect(at));
    }
    let dialled = tokio::time::timeout(Duration::from_millis(900), dials.join_all())
        .await
        .expect("a dial past the queue is asked for again after a second");
    assert!(dialled.iter().all(std::result::Result::is_ok));
}

/// The process under a test's control connection, whose hot upgrade runs `script`.
struct Upgrading {
    unit: Arc<Asked>,
    socket: PathBuf,
    control: tokio::net::UnixStream,
    upgrades: tokio::sync::mpsc::Sender<()>,
    running: tokio::task::JoinHandle<Result<()>>,
    stop: CancellationToken,
    /// The channel's listener, as a candidate that serves would hold it.
    _held: std::os::unix::net::UnixListener,
    _directory: tempfile::TempDir,
}

async fn upgrading(script: &str) -> Upgrading {
    use tokio::io::AsyncWriteExt as _;
    let h = harness();
    let directory = tempfile::tempdir().unwrap();
    let socket = directory.path().join("net.sock");
    let mut inherited = Inherited::default();
    let listeners =
        Listeners::take_or_bind(&mut inherited, &(), "127.0.0.1:0".parse().unwrap(), &socket)
            .unwrap();
    let held = listeners.channel.try_clone().unwrap();
    let unit = Arc::new(Asked::default());
    let process = NetworkProcess::new(
        Arc::clone(&h.ingress),
        None,
        ListenerTransport::cleartext(),
        PathBuf::from("bash"),
        vec!["-c".into(), script.into()],
    )
    .in_unit(Arc::clone(&unit) as Arc<dyn Unit>);
    let (upgrades, receiver) = tokio::sync::mpsc::channel(1);
    let stop = CancellationToken::new();
    let stopped = stop.clone();
    let running =
        tokio::spawn(async move { process.run(listeners, inherited, receiver, stopped).await });
    let mut control = tokio::net::UnixStream::connect(&socket).await.unwrap();
    let route = crate::support::running(crate::support::sandbox(1), crate::support::run(1, 1));
    control
        .write_all(&to_net(state(vec![route.to_wire()])))
        .await
        .unwrap();
    Upgrading {
        unit,
        socket,
        control,
        upgrades,
        running,
        stop,
        _held: held,
        _directory: directory,
    }
}

impl Upgrading {
    /// The sandbox's SDK route closes at `epoch`, with nothing in flight on it.
    async fn close_sdk(&mut self, epoch: u64) {
        use tokio::io::AsyncWriteExt as _;
        let route = crate::support::running(crate::support::sandbox(1), crate::support::run(1, 1));
        let mut route = route.to_wire();
        route.sdk = Some(wire::SdkRoute {
            port: 49_983,
            epoch,
            credential: None,
        });
        let change = wire::to_net::Message::Route(wire::RouteChange { route: Some(route) });
        self.control.write_all(&to_net(change)).await.unwrap();
    }

    /// What the process says next that is not a beat, within `wait`.
    async fn says(&mut self, wait: Duration) -> Option<wire::from_net::Message> {
        tokio::time::timeout(wait, next_answer(&mut self.control))
            .await
            .ok()
    }
}

#[tokio::test]
async fn a_process_that_hands_over_says_so_once_its_successor_alone_accepts() {
    use tokio::io::AsyncWriteExt as _;
    let mut up = upgrading(CANDIDATE).await;
    up.close_sdk(1).await;
    let said = up.says(Duration::from_secs(10)).await;
    assert!(matches!(
        said,
        Some(wire::from_net::Message::SdkClosed(closed)) if closed.epoch == 1
    ));
    up.upgrades.send(()).await.unwrap();
    let said = up.says(Duration::from_secs(10)).await;
    assert!(
        matches!(said, Some(wire::from_net::Message::HandedOver(_))),
        "{said:?}"
    );
    assert_eq!(up.unit.take(), ["main is the candidate"]);
    // The next connection waits for the successor, which holds the same listener.
    let mut next = tokio::net::UnixStream::connect(&up.socket).await.unwrap();
    next.write_all(&to_net(state(Vec::new()))).await.unwrap();
    let beats = crate::channel::BEAT_INTERVAL * 2;
    assert!(
        tokio::time::timeout(beats, next_answer(&mut next))
            .await
            .is_err()
    );
    // Of its successor's calls it knows nothing: it calls no route drained any more.
    up.close_sdk(2).await;
    assert!(up.says(beats).await.is_none());
    tokio::time::timeout(Duration::from_secs(15), up.running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn a_drain_that_a_failed_upgrade_held_back_is_said_after_it() {
    // The candidate takes the state, stays a moment and ends without a word.
    let failing = CANDIDATE.replace("printf R >&\"$fd\"; cat <&\"$fd\" >/dev/null", "sleep 1");
    assert_ne!(failing, CANDIDATE);
    let mut up = upgrading(&failing).await;
    up.close_sdk(1).await;
    assert!(up.says(Duration::from_secs(10)).await.is_some());
    up.upgrades.send(()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    up.close_sdk(2).await;
    assert!(up.says(Duration::from_millis(200)).await.is_none());
    let said = up.says(Duration::from_secs(10)).await;
    assert!(matches!(
        said,
        Some(wire::from_net::Message::SdkClosed(closed)) if closed.epoch == 2
    ));
    assert!(!up.running.is_finished());
    up.stop.cancel();
    up.running.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_candidate_that_ends_before_the_handoff_leaves_the_unit_its_main_process() {
    // The candidate says that it serves and is gone when the predecessor answers.
    let failing = CANDIDATE.replace("; cat <&\"$fd\" >/dev/null", "; exec {fd}>&-");
    assert_ne!(failing, CANDIDATE);
    let mut up = upgrading(&failing).await;
    up.unit.slow.store(true, Ordering::Relaxed);
    up.upgrades.send(()).await.unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(10);
    let mut asked = Vec::new();
    while asked.len() < 2 {
        assert!(std::time::Instant::now() < until, "{asked:?}");
        asked.extend(up.unit.take());
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(asked, ["main is the candidate", "main is this process"]);
    up.close_sdk(1).await;
    assert!(
        up.says(Duration::from_secs(10)).await.is_some(),
        "it serves on"
    );
    assert!(!up.running.is_finished());
    up.stop.cancel();
    up.running.await.unwrap().unwrap();
}

/// The channel's path is a setting. What lies there and is no socket is somebody's file.
#[test]
fn a_start_takes_the_place_of_an_earlier_socket_and_of_nothing_else() {
    let directory = tempfile::tempdir().unwrap();
    let channel = directory.path().join("net.sock");
    let any: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let start = || Listeners::take_or_bind(&mut Inherited::default(), &(), any, &channel);

    std::fs::write(&channel, "a report").unwrap();
    let refused = start().unwrap_err();
    assert!(
        format!("{refused:?}").contains("is no socket"),
        "{refused:?}"
    );
    assert_eq!(std::fs::read_to_string(&channel).unwrap(), "a report");
    std::fs::remove_file(&channel).unwrap();

    drop(std::os::unix::net::UnixListener::bind(&channel).unwrap());
    assert!(channel.exists(), "a process that ended leaves its socket");
    let _listeners = start().unwrap();
    std::os::unix::net::UnixStream::connect(&channel).unwrap();
}

/// The unit's store may hold the listener of a process that asked for a short queue. Linux alone:
/// the most that another host queues is its own setting, and small.
#[cfg(target_os = "linux")]
#[test]
fn a_kept_listener_queues_as_many_as_a_new_one() {
    const CLIENTS: usize = 300;
    let limit = std::fs::read_to_string("/proc/sys/net/core/somaxconn").unwrap();
    if limit.trim().parse::<usize>().unwrap() < CLIENTS {
        eprintln!(
            "skipped: the host queues {} connections at most",
            limit.trim()
        );
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let short = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = short.local_addr().unwrap();
    let mut inherited = Inherited::of([(DATA_LISTENER, OwnedFd::from(short))]);
    let channel = directory.path().join("net.sock");
    let _listeners = Listeners::take_or_bind(&mut inherited, &(), address, &channel).unwrap();
    // Nobody accepts: a client past the queue would wait a second for its next try.
    let within = Duration::from_millis(900);
    let clients: Vec<_> = (0..CLIENTS)
        .map(|n| {
            std::net::TcpStream::connect_timeout(&address, within)
                .unwrap_or_else(|error| panic!("client {n}: {error}"))
        })
        .collect();
    drop(clients);
}
