use std::os::fd::AsRawFd;

use agentrun_network_policy::{DomainName, FlowTransport};

use super::*;
use crate::support::{binding, judge, live_sockets, policy};

const POLICY: &str = r#"{"allow": {"mode": "rules", "rules": [
    {"transport": "tcp", "domains": ["kept.test"]},
    {"transport": "tcp", "cidrs": ["192.0.2.100/32"]}
]}, "deny": []}"#;

const NOTHING: &str = r#"{"allow": {"mode": "none"}, "deny": []}"#;

/// The marks of sockets, by descriptor, and those that a socket does not take.
#[derive(Clone, Default)]
struct Marks {
    given: Arc<Mutex<AHashMap<i32, u32>>>,
    refused: Arc<Mutex<Vec<(i32, u32)>>>,
}

impl Marks {
    fn tagger(&self) -> Arc<SocketTagger> {
        let marks = self.clone();
        Arc::new(move |socket: &OwnedFd, mark| {
            let asked = (socket.as_raw_fd(), mark);
            if marks.refused.lock().contains(&asked) {
                return Err(io::Error::other("no mark"));
            }
            marks.given.lock().insert(asked.0, mark);
            Ok(())
        })
    }

    /// A socket made with `mark`, and its number.
    fn socket(&self, mark: u32) -> (Marked, i32) {
        let socket = OwnedFd::from(tempfile::tempfile().unwrap());
        let number = socket.as_raw_fd();
        self.given.lock().insert(number, mark);
        (Marked::new(socket, mark), number)
    }

    fn of(&self, number: i32) -> u32 {
        self.given.lock()[&number]
    }
}

/// Flows of the admission 1, with their marks.
struct Flows {
    sockets: Arc<LiveSockets>,
    marks: Marks,
}

struct Flow {
    guard: LiveFlowGuard,
    guest: i32,
    upstream: Option<i32>,
}

impl Flows {
    fn new() -> Self {
        let marks = Marks::default();
        let sockets = live_sockets(1, judge(policy(POLICY), ""), marks.tagger());
        Flows { sockets, marks }
    }

    /// A flow that proved `proof` and has an upstream connection, unless it proved nothing.
    fn flow(&self, proof: Option<Proof>) -> Flow {
        let (guest, number) = self.marks.socket(1);
        let guard = self.sockets.register(Some(guest), CancellationToken::new());
        let upstream = proof.map(|proof| {
            guard.prove(proof);
            self.connected(&guard)
        });
        Flow {
            guard,
            guest: number,
            upstream,
        }
    }

    /// Gives the flow an upstream connection, made with the mark it is dialed with.
    fn connected(&self, guard: &LiveFlowGuard) -> i32 {
        let dial = guard.dial();
        let (upstream, number) = self.marks.socket(dial.mark());
        let mark = upstream.mark;
        dial.hold(Some(upstream.socket), mark).connected();
        number
    }

    fn listener(&self) -> (LiveFlowGuard, i32) {
        let (socket, number) = self.marks.socket(1);
        let cut = CancellationToken::new();
        (self.sockets.register_listener(socket, cut), number)
    }

    fn prepare(&self, mark: u32, json: &str) -> Result<Judged, Unmarked> {
        let next = binding(mark, judge(policy(json), ""));
        self.sockets.prepare(Arc::new(next))
    }

    /// The marks of the flow's sockets.
    fn marks_of(&self, flow: &Flow) -> (u32, Option<u32>) {
        let upstream = flow.upstream.map(|number| self.marks.of(number));
        (self.marks.of(flow.guest), upstream)
    }
}

fn address(ip: &str) -> Proof {
    Proof::Address {
        transport: FlowTransport::Tcp(443),
        destination: ip.parse().unwrap(),
    }
}

fn reached(ip: &str) -> Proof {
    Proof::Reached {
        transport: FlowTransport::Tcp(443),
        destination: ip.parse().unwrap(),
    }
}

#[test]
fn an_update_takes_over_what_passes_and_cuts_the_rest_once_it_is_published() {
    let flows = Flows::new();
    let kept = [
        flows.flow(Some(address("192.0.2.100"))),
        flows.flow(Some(Proof::Named {
            transport: FlowTransport::Tcp(443),
            destination: "198.51.100.4".parse().unwrap(),
            name: VerifiedName {
                name: DomainName::parse("kept.test").unwrap(),
                aliases: Arc::default(),
            },
        })),
        flows.flow(Some(Proof::Node)),
        flows.flow(Some(reached("192.0.2.100"))),
    ];
    let denied = flows.flow(Some(address("192.0.2.7")));
    let unproven = flows.flow(None);
    let kept_connection = flows.flow(Some(reached("192.0.2.7")));
    assert_eq!(flows.sockets.len(), 7);

    let judged = flows.prepare(2, POLICY).unwrap();
    assert_eq!(judged, Judged { kept: 6, denied: 1 });
    let prepared = || {
        for flow in &kept {
            assert_eq!(flows.marks_of(flow), (2, Some(2)));
        }
        assert_eq!(flows.marks_of(&unproven), (2, None));
        // What the new policy denies keeps the mark that no gate passes once it is committed.
        assert_eq!(flows.marks_of(&denied), (1, Some(1)));
        assert_eq!(flows.marks_of(&kept_connection), (2, Some(1)));
        assert!(!denied.guard.cut().is_cancelled());
        assert!(!kept_connection.guard.is_left_behind());
    };
    prepared();

    // Given up, it has changed nothing.
    flows.sockets.put_back().unwrap();
    for flow in kept.iter().chain([&denied, &kept_connection]) {
        assert_eq!(flows.marks_of(flow), (1, Some(1)));
        assert!(!flow.guard.cut().is_cancelled());
    }
    assert_eq!(flows.marks_of(&unproven), (1, None));
    assert_eq!(flows.sockets.publish(), None);
    assert_eq!(flows.sockets.binding().identity.mark, 1);

    flows.prepare(2, POLICY).unwrap();
    prepared();
    let published = flows.sockets.publish().unwrap();
    assert_eq!(published, Judged { kept: 6, denied: 1 });
    assert_eq!(flows.sockets.binding().identity.mark, 2);
    assert!(denied.guard.cut().is_cancelled());
    for flow in kept.iter().chain([&unproven, &kept_connection]) {
        assert!(!flow.guard.cut().is_cancelled());
    }
    // The connection that may not go on is closed, and the flow makes another.
    assert!(kept_connection.guard.is_left_behind());
    assert!(!kept[3].guard.is_left_behind());
    let another = flows.connected(&kept_connection.guard);
    assert_eq!(flows.marks.of(another), 2);
    assert!(!kept_connection.guard.is_left_behind());

    drop(denied);
    assert_eq!(
        flows.sockets.len(),
        6,
        "a flow that ends leaves the registry"
    );
}

/// What a flow does while an update is under way: each socket has the mark that its fate asks for.
#[test]
fn what_comes_between_the_steps_of_an_update_is_judged_as_well() {
    let flows = Flows::new();
    let connecting = flows.flow(None);
    flows.prepare(2, POLICY).unwrap();
    // Accepted by the listener before it had the replacement's mark.
    let late = flows.flow(None);
    assert_eq!(flows.marks_of(&late), (2, None));
    // A verdict of before the update, whose connection is made only now.
    let passes = |ip: &str| {
        connecting.guard.prove(address(ip));
        let upstream = flows.connected(&connecting.guard);
        (flows.marks.of(connecting.guest), flows.marks.of(upstream))
    };
    assert_eq!(passes("192.0.2.100"), (2, 2));
    assert_eq!(passes("192.0.2.7"), (1, 1));
    let judged = flows.sockets.publish().unwrap();
    assert_eq!(judged, Judged { kept: 1, denied: 1 });
    assert!(connecting.guard.cut().is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn a_verdict_waits_for_the_end_of_an_update_and_not_for_ever() {
    const LONG: Duration = Duration::from_secs(10);
    let flows = Flows::new();
    let asked = || {
        let sockets = Arc::clone(&flows.sockets);
        let began = Instant::now();
        tokio::spawn(async move {
            sockets.ready(LONG).await;
            began.elapsed()
        })
    };
    assert_eq!(asked().await.unwrap(), Duration::ZERO);
    let ends: [fn(&LiveSockets); 2] = [
        |sockets| assert!(sockets.publish().is_some()),
        |sockets| sockets.put_back().unwrap(),
    ];
    for (mark, end) in [2, 3].into_iter().zip(ends) {
        flows.prepare(mark, POLICY).unwrap();
        let (first, second) = (asked(), asked());
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!first.is_finished() && !second.is_finished());
        end(&flows.sockets);
        assert_eq!(first.await.unwrap().as_millis(), 300);
        assert_eq!(second.await.unwrap().as_millis(), 300);
    }
    flows.prepare(4, POLICY).unwrap();
    assert_eq!(asked().await.unwrap(), LONG);
}

#[test]
fn the_deny_set_ends_what_the_new_policy_would_allow() {
    let flows = Flows::new();
    let flow = flows.flow(Some(address("192.0.2.100")));
    let next = binding(2, judge(policy(POLICY), "192.0.2.0/24"));
    let judged = flows.sockets.prepare(Arc::new(next)).unwrap();
    assert_eq!(judged, Judged { kept: 0, denied: 1 });
    flows.sockets.publish().unwrap();
    assert!(flow.guard.cut().is_cancelled());
}

#[test]
fn a_socket_that_does_not_take_its_mark_fails_the_preparation_and_changes_nothing() {
    let flows = Flows::new();
    let running: Vec<Flow> = (0..5).map(|_| flows.flow(Some(Proof::Node))).collect();
    let listeners = [flows.listener(), flows.listener()];
    let unchanged = || {
        for flow in &running {
            assert_eq!(flows.marks_of(flow), (1, Some(1)));
            assert!(!flow.guard.cut().is_cancelled());
        }
        assert!(
            listeners
                .iter()
                .all(|(_, number)| flows.marks.of(*number) == 1)
        );
        assert_eq!(flows.sockets.binding().identity.mark, 1);
        assert_eq!(flows.sockets.publish(), None);
    };
    let one_of_each = [running[2].upstream.unwrap(), listeners[1].1];
    for (number, which) in one_of_each.into_iter().zip(["a flow", "a listener"]) {
        *flows.marks.refused.lock() = vec![(number, 2)];
        let error = flows.prepare(2, NOTHING).unwrap_err().to_string();
        assert!(
            error.contains(which) && error.contains("no mark"),
            "{error}"
        );
        unchanged();
    }
    flows.marks.refused.lock().clear();
    let judged = flows.prepare(2, NOTHING).unwrap();
    assert_eq!(judged.kept, 5, "a listener is no flow");
}

#[test]
fn a_listener_that_does_not_go_back_is_an_error_until_it_does() {
    let flows = Flows::new();
    let flow = flows.flow(Some(Proof::Node));
    let ((_first, one), (_second, two)) = (flows.listener(), flows.listener());
    flows.prepare(2, POLICY).unwrap();
    flows.marks.refused.lock().push((one, 1));
    for _ in 0..2 {
        flows.sockets.put_back().unwrap_err();
        assert!(!flow.guard.cut().is_cancelled());
        assert_eq!(flows.marks_of(&flow), (1, Some(1)));
        assert_eq!((flows.marks.of(one), flows.marks.of(two)), (2, 1));
    }
    flows.marks.refused.lock().clear();
    flows.sockets.put_back().unwrap();
    assert_eq!(flows.marks.of(one), 1);
    // A flow that does not go back has no mark that passes: it ends.
    flows.prepare(2, POLICY).unwrap();
    flows.marks.refused.lock().push((flow.guest, 1));
    flows.sockets.put_back().unwrap();
    assert!(flow.guard.cut().is_cancelled());
}

/// A connect that nobody waits for any more leaves no socket behind.
#[test]
fn a_flow_lets_go_of_a_connection_that_was_not_made() {
    let flows = Flows::new();
    let flow = flows.flow(None);
    let dial = flow.guard.dial();
    let (socket, _) = flows.marks.socket(1);
    let dialing = dial.hold(Some(socket.socket), 1);
    let held = || flow.guard.with(|flow| flow.upstream.is_some()).unwrap();
    assert!(held());
    drop(dialing);
    assert!(!held());
}

/// The end of a flow's connections: Linux counts what a peer did not acknowledge.
#[cfg(target_os = "linux")]
mod ends {
    use std::time::{Duration, Instant};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    use super::*;
    use crate::relay::tests::pair;
    use crate::support::no_marks;

    const LONG: Duration = Duration::from_secs(30);

    /// A flow whose guest was sent `length` bytes that it did not read, its own streams let go.
    async fn sent(sockets: &Arc<LiveSockets>, length: usize) -> (LiveFlowGuard, TcpStream) {
        let (mut client, guest) = pair().await;
        let side = crate::sys::descriptor_of(&client).map(|socket| Marked::new(socket, 1));
        let flow = sockets.register(side, CancellationToken::new());
        // As much as the two queues take, where that is less.
        let sent = vec![9; length];
        let written = client.write_all(&sent);
        let _ = tokio::time::timeout(Duration::from_millis(300), written).await;
        (flow, guest)
    }

    #[tokio::test]
    async fn a_flow_ends_once_a_slow_reader_has_all() {
        let sockets = live_sockets(1, judge(policy(POLICY), ""), no_marks());
        let (flow, mut guest) = sent(&sockets, 8 << 20).await;
        let ending = tokio::spawn(flow.close(true, LONG));
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(sockets.len(), 1, "its bytes wait for the guest");
        let mut got = Vec::new();
        guest.read_to_end(&mut got).await.unwrap();
        assert!(got.len() > 1 << 16);
        ending.await.unwrap();
        assert!(sockets.is_empty());
    }

    #[tokio::test]
    async fn a_flow_whose_peer_takes_nothing_ends_with_a_reset() {
        let sockets = live_sockets(1, judge(policy(POLICY), ""), no_marks());
        let (flow, mut guest) = sent(&sockets, 8 << 20).await;
        let began = Instant::now();
        let still = Duration::from_millis(400);
        flow.close(true, still).await;
        assert!(began.elapsed() >= still && began.elapsed() < LONG / 2);
        assert!(sockets.is_empty());
        let mut got = Vec::new();
        assert!(guest.read_to_end(&mut got).await.is_err());
    }

    #[tokio::test]
    async fn a_broken_flow_gives_what_it_has_and_then_a_reset() {
        let sockets = live_sockets(1, judge(policy(POLICY), ""), no_marks());
        let (flow, mut guest) = sent(&sockets, 5_000).await;
        flow.close(false, LONG).await;
        let mut got = vec![0; 5_000];
        guest.read_exact(&mut got).await.unwrap();
        assert!(guest.read(&mut got).await.is_err(), "no clean end");
    }

    #[tokio::test]
    async fn a_cut_flow_waits_for_nobody() {
        let sockets = live_sockets(1, judge(policy(POLICY), ""), no_marks());
        let (flow, _guest) = sent(&sockets, 8 << 20).await;
        flow.cut().cancel();
        let began = Instant::now();
        flow.close(true, LONG).await;
        assert!(began.elapsed() < Duration::from_secs(1));
        assert!(sockets.is_empty());
    }

    #[tokio::test]
    async fn a_flow_that_is_over_ends_at_once() {
        let sockets = live_sockets(1, judge(policy(POLICY), ""), no_marks());
        let (flow, mut guest) = sent(&sockets, 0).await;
        let ending = tokio::spawn(flow.close(true, LONG));
        assert_eq!(guest.read(&mut [0; 1]).await.unwrap(), 0);
        tokio::time::timeout(Duration::from_secs(1), ending)
            .await
            .unwrap()
            .unwrap();
    }
}
