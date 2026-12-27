#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A guest's TCP connections against a kernel: the hub's real rules, an admission of the egress
//! worker in it, a guest with a network stack of its own and a far host behind a router. A name
//! that the policy allows passes, over HTTP and TLS and both address families, and another name at
//! the same address does not; a live update leaves the connections it allows as they run and ends
//! the others.
//!
//! Needs Linux (a TUN driver, network namespaces, nf_tables, transparent sockets), root and the `ip`
//! tool. Skipped, saying why, where one is missing.

// The tests of pings and datagrams use the rest of it.
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod guests;

/// What a server answers to `query`: the far host's address of the family it asks for, whatever the
/// name.
#[cfg(target_os = "linux")]
fn far_answers(query: &[u8]) -> Option<Vec<u8>> {
    use std::net::IpAddr;

    use agentrun_egress::dns::{parse_query, rtype};

    let question = parse_query(query).ok()?.question;
    let address = guests::FAR.map(guests::address).into_iter();
    let address = address.filter(|address| match address {
        IpAddr::V4(_) => question.qtype == rtype::A,
        IpAddr::V6(_) => question.qtype == rtype::AAAA,
    });
    let addresses: Vec<Vec<u8>> = address
        .map(|address| match address {
            IpAddr::V4(address) => address.octets().to_vec(),
            IpAddr::V6(address) => address.octets().to_vec(),
        })
        .collect();
    // The header, the labels with their lengths and the root, the type and the class.
    let end = 12 + question.name.len() + 2 + 4;
    let mut answer = query.get(..end)?.to_vec();
    answer[2..4].copy_from_slice(&[0x81, 0x80]);
    answer[4..12].copy_from_slice(&[0, 1, 0, addresses.len() as u8, 0, 0, 0, 0]);
    for address in addresses {
        answer.extend([0xc0, 12]);
        answer.extend(question.qtype.to_be_bytes());
        answer.extend([0, 1, 0, 0, 0, 60, 0, address.len() as u8]);
        answer.extend(address);
    }
    Some(answer)
}

/// A TLS ClientHello that names `name`.
#[cfg(target_os = "linux")]
fn hello(name: &str) -> Vec<u8> {
    /// `bytes` after their length in two bytes.
    fn sized(bytes: &[u8]) -> Vec<u8> {
        [&(bytes.len() as u16).to_be_bytes()[..], bytes].concat()
    }
    let names = sized(&[&[0][..], &sized(name.as_bytes())].concat());
    let extensions = [&[0, 0][..], &sized(&names)].concat();
    let body = [
        &[3, 3][..],
        &[7; 32],
        &[0, 0, 2, 0x13, 0x01, 1, 0],
        &sized(&extensions),
    ];
    let body = body.concat();
    let handshake = [&[1, 0][..], &sized(&body)].concat();
    [&[22, 3, 1][..], &sized(&handshake)].concat()
}

/// What the far host answers to `said` on a connection of the guest to `to`: everything until its
/// end, or what came within two seconds.
#[cfg(target_os = "linux")]
async fn asked(stack: &guests::Stack, to: std::net::SocketAddr, said: Vec<u8>) -> String {
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;
    use std::time::Duration;

    let wait = Duration::from_secs(2);
    let ask = move || {
        let mut heard = Vec::new();
        if let Ok(mut stream) = TcpStream::connect_timeout(&to, wait) {
            stream.set_read_timeout(Some(wait)).unwrap();
            let _ = stream.write_all(&said);
            let _ = stream.read_to_end(&mut heard);
        }
        String::from_utf8_lossy(&heard).into_owned()
    };
    stack.run(ask).await
}

#[cfg(target_os = "linux")]
#[test]
fn an_allowed_name_passes_and_another_at_the_same_address_does_not() {
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use agentrun_egress::WorkerSettings;
    use guests::{FAR, Wanted, address, with};

    let settings = WorkerSettings {
        dns_resolver: (address(FAR[0]), 53).into(),
        ..WorkerSettings::default()
    };
    let wanted = Wanted {
        name: "names-a",
        denied: "",
        policy: r#"{"allow": {"mode": "rules", "rules": [
            {"transport": "tcp", "domains": ["allowed.test"]}
        ]}, "deny": [], "audit": "metadata"}"#,
    };
    with("names", settings, vec![wanted], async |all| {
        let served = Arc::new(AtomicUsize::new(0));
        all.far_serves((address(FAR[0]), 53).into(), |query, _| far_answers(query));
        for far in FAR.map(address) {
            let count = Arc::clone(&served);
            all.far_accepts((far, 80).into(), move |mut stream: TcpStream| {
                let mut head = [0; 4_096];
                if stream.read(&mut head).is_ok_and(|length| length > 0) {
                    count.fetch_add(1, Ordering::SeqCst);
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nserved",
                    );
                }
            });
            let count = Arc::clone(&served);
            // Its answer is no TLS: the worker looks at what the guest says alone.
            all.far_accepts((far, 443).into(), move |mut stream: TcpStream| {
                let mut hello = [0; 4_096];
                if stream.read(&mut hello).is_ok_and(|length| length > 0) {
                    count.fetch_add(1, Ordering::SeqCst);
                    let _ = stream.write_all(b"served");
                }
            });
        }
        let stack = all.stack(0);
        let request = |name: &str| {
            let head = format!("GET / HTTP/1.1\r\nHost: {name}\r\nConnection: close\r\n\r\n");
            head.into_bytes()
        };
        let mut reached = 0;
        for far in FAR.map(address) {
            for (port, said) in [
                (80, &request as &dyn Fn(&str) -> Vec<u8>),
                (443, &hello as &dyn Fn(&str) -> Vec<u8>),
            ] {
                let to = (far, port).into();
                let heard = asked(&stack, to, said("allowed.test")).await;
                assert!(heard.ends_with("served"), "{to}: {heard:?}");
                reached += 1;
                assert_eq!(served.load(Ordering::SeqCst), reached);
                let heard = asked(&stack, to, said("denied.test")).await;
                assert!(!heard.contains("served"), "{to}: {heard:?}");
                assert_eq!(served.load(Ordering::SeqCst), reached, "{to}");
            }
        }
        drop(stack);
        let records = all.records("names-a");
        let of = |event: &str, field: &str, value: &str| {
            let of = |r: &&serde_json::Value| r["event"] == event && r[field] == value;
            records.iter().filter(of).count()
        };
        assert_eq!(of("decision", "decision", "allow"), 4, "{records:?}");
        assert_eq!(of("decision", "reason", "not_allowed"), 4, "{records:?}");
        assert_eq!(
            of("end", "protocol", "http") + of("end", "protocol", "tls"),
            4
        );
    });
}

#[cfg(target_os = "linux")]
#[test]
fn a_live_update_leaves_the_connection_it_allows_and_ends_the_other() {
    use std::io::{Read as _, Write as _};
    use std::net::{SocketAddr, TcpStream};
    use std::sync::Arc;
    use std::time::Duration;

    use agentrun_egress::WorkerSettings;
    use agentrun_net::MarkRange;
    use agentrun_net::sys::apply_alone;
    use guests::{FAR, OPEN, Stack, Wanted, address, replacement, with};

    /// Whether the far host sends back what the guest says on `stream`.
    async fn echoes(stack: &Stack, stream: &Arc<TcpStream>, said: &'static [u8]) -> bool {
        let stream = Arc::clone(stream);
        let ask = move || {
            let mut heard = vec![0; said.len()];
            let (mut to, mut from) = (&*stream, &*stream);
            to.write_all(said).is_ok() && from.read_exact(&mut heard).is_ok() && heard == said
        };
        stack.run(ask).await
    }
    /// A connection of the guest to `to`.
    async fn connected(stack: &Stack, to: SocketAddr) -> Option<Arc<TcpStream>> {
        let wait = Duration::from_secs(2);
        let connect = move || {
            let stream = TcpStream::connect_timeout(&to, wait).ok()?;
            stream.set_read_timeout(Some(wait)).ok()?;
            Some(Arc::new(stream))
        };
        stack.run(connect).await
    }

    let wanted = Wanted {
        name: "moves-a",
        denied: "",
        policy: OPEN,
    };
    let settings = WorkerSettings::default();
    with("moves", settings, vec![wanted], async |all| {
        let [v4, v6] = FAR.map(|far| SocketAddr::from((address(far), 7_008)));
        for far in [v4, v6] {
            all.far_accepts(far, |mut stream: TcpStream| {
                let mut buffer = [0; 4_096];
                while let Ok(length) = stream.read(&mut buffer) {
                    if length == 0 || stream.write_all(&buffer[..length]).is_err() {
                        return;
                    }
                }
            });
        }
        let stack = all.stack(0);
        let kept = connected(&stack, v4).await.unwrap();
        let cut = connected(&stack, v6).await.unwrap();
        assert!(echoes(&stack, &kept, b"one\n").await);
        assert!(echoes(&stack, &cut, b"one\n").await);

        let next = MarkRange::DEFAULT.mark(100).unwrap();
        let transfer = all.tables.transfer(all.guests[0].mark, next);
        let update = replacement(
            &all.guests[0],
            next,
            r#"{"allow": {"mode": "rules", "rules": [
                {"transport": "tcp", "cidrs": ["93.184.215.14/32"]}
            ]}, "deny": [], "audit": "metadata"}"#,
        );
        let sockets = Arc::clone(&all.guests[0].admission.sockets);
        // One that is given up changes nothing.
        sockets.prepare(Arc::clone(&update)).unwrap();
        sockets.put_back().unwrap();
        assert!(echoes(&stack, &kept, b"two\n").await);
        assert!(echoes(&stack, &cut, b"two\n").await);

        sockets.prepare(update).unwrap();
        apply_alone(&mut all.rules, &transfer, "a transfer").unwrap();
        let judged = sockets.publish().unwrap();
        assert_eq!((judged.kept, judged.denied), (1, 1));
        assert!(echoes(&stack, &kept, b"three\n").await);
        assert!(!echoes(&stack, &cut, b"three\n").await);
        // The listeners went over with it: a new connection is taken, and judged by the new policy.
        let fresh = connected(&stack, v4).await.unwrap();
        assert!(echoes(&stack, &fresh, b"four\n").await);
        if let Some(refused) = connected(&stack, v6).await {
            assert!(!echoes(&stack, &refused, b"four\n").await);
        }
        // A closed gate stops what was allowed.
        let close = all.tables.close(next, all.guests[0].generation);
        apply_alone(&mut all.rules, &close, "a closed gate").unwrap();
        assert!(!echoes(&stack, &kept, b"five\n").await);
        assert!(connected(&stack, v4).await.is_none());
    });
}

/// Writes little by little to `stream`, whose other end reads nothing, until it takes no more.
#[cfg(target_os = "linux")]
fn fill(stream: &std::net::TcpStream) {
    use std::io::Write as _;
    use std::time::{Duration, Instant};

    stream.set_nodelay(true).unwrap();
    stream.set_nonblocking(true).unwrap();
    let mut last = Instant::now();
    while last.elapsed() < Duration::from_millis(500) {
        let took = { stream }.write(&[0; 700]).unwrap_or(0);
        if took > 0 {
            last = Instant::now();
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// What the kernel holds for each open TCP socket that `ss` finds with `options`, in bytes: its
/// queues both ways, and what it has set aside for more.
#[cfg(target_os = "linux")]
fn held(options: &[&str]) -> Vec<u64> {
    let mut ss = std::process::Command::new("ss");
    let told = ss.args(["-tmnHO", "state", "established"]).args(options);
    let told = String::from_utf8(told.output().unwrap().stdout).unwrap();
    let of = |line: &str| {
        let (_, memory) = line.split_once("skmem:(").unwrap();
        let (memory, _) = memory.split_once(')').unwrap();
        let fields = memory.split(',').map(|field| {
            let digit = field.find(|c: char| c.is_ascii_digit()).unwrap();
            let (name, number) = field.split_at(digit);
            (name, number.parse::<u64>().unwrap())
        });
        let counted = fields.filter(|(name, _)| ["r", "f", "w", "bl"].contains(name));
        counted.map(|(_, bytes)| bytes).sum()
    };
    told.lines().map(of).collect()
}

#[cfg(target_os = "linux")]
#[test]
fn connections_that_nobody_reads_take_what_a_node_counts_for_them() {
    use std::io::{Read as _, Write as _};
    use std::net::{SocketAddr, TcpStream};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use agentrun_egress::WorkerSettings;
    use agentrun_node_config::WORKER_FLOW_KIB;
    use guests::{FAR, OPEN, Wanted, address, with};

    const FLOWS: usize = 16;

    let wanted = |name| Wanted {
        name,
        denied: "",
        policy: OPEN,
    };
    let guests = vec![wanted("full-a"), wanted("full-b")];
    with("full", WorkerSettings::default(), guests, async |all| {
        let [full, echo] = [7_008, 7_009].map(|port| SocketAddr::from((address(FAR[0]), port)));
        let over = Arc::new(AtomicBool::new(false));
        let until = Arc::clone(&over);
        all.far_accepts(full, move |stream: TcpStream| {
            fill(&stream);
            while !until.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        all.far_accepts(echo, |mut stream: TcpStream| {
            let mut said = [0; 6];
            let _ = stream.read_exact(&mut said);
            let _ = stream.write_all(&said);
        });
        let (busy, quiet) = (all.stack(0), all.stack(1));
        let open = move || {
            let connect = |_| TcpStream::connect_timeout(&full, Duration::from_secs(2)).unwrap();
            let streams: Vec<TcpStream> = (0..FLOWS).map(connect).collect();
            std::thread::scope(|scope| {
                for stream in &streams {
                    scope.spawn(|| fill(stream));
                }
            });
            streams
        };
        let streams = busy.run(open).await;
        let (guests, servers) = (held(&["-N", &all.hub]), held(&[]));
        assert_eq!((guests.len(), servers.len()), (FLOWS, FLOWS));
        let most = |held: &[u64]| held.iter().max().copied().unwrap();
        let least = |held: &[u64]| held.iter().min().copied().unwrap();
        assert!(most(&guests) + most(&servers) <= WORKER_FLOW_KIB * 1_024);
        // They are full: what a flow takes at the worst is what was measured.
        assert!(least(&guests).min(least(&servers)) >= 32 * 1_024);

        // Another guest is served as before.
        let asks = move || {
            let mut stream = TcpStream::connect_timeout(&echo, Duration::from_secs(2)).ok()?;
            stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
            let mut heard = [0; 6];
            stream.write_all(b"quiet\n").ok()?;
            stream.read_exact(&mut heard).ok()?;
            Some(heard)
        };
        assert_eq!(quiet.run(asks).await.as_ref(), Some(b"quiet\n"));
        over.store(true, Ordering::Relaxed);
        drop(streams);
    });
}
