#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A guest's datagrams against a kernel: the hub's real rules, an admission of the egress worker in
//! it, and a far host behind a router. A datagram reaches the destination its guest named and is
//! answered as from there, a query is answered by the network's servers whatever address it went
//! to, what is no guest's packet never arrives, and a live update ends the flows it denies alone.
//!
//! Needs Linux (a TUN driver, network namespaces, nf_tables, transparent and ping sockets), root and
//! the `ip` tool. Skipped, saying why, where one is missing.

// The tests of pings and connections use the rest of it.
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod guests;

/// A policy that allows one name, which its records name.
#[cfg(target_os = "linux")]
const NAMES: &str = r#"{"allow": {"mode": "rules", "rules": [
    {"transport": "tcp", "domains": ["allowed.test"]}
]}, "deny": [], "audit": "metadata"}"#;

/// A policy that allows datagrams to the far host's IPv4 address alone.
#[cfg(target_os = "linux")]
const ONE_ADDRESS: &str = r#"{"allow": {"mode": "rules", "rules": [
    {"transport": "udp", "cidrs": ["93.184.215.14/32"]}
]}, "deny": [], "audit": "metadata"}"#;

/// What a server answers to `query` for an IPv4 address: the far host's.
#[cfg(target_os = "linux")]
fn far_answers(query: &[u8]) -> Vec<u8> {
    let parsed = agentrun_egress::dns::parse_query(query).unwrap();
    // The header, the labels with their lengths and the root, the type and the class.
    let end = 12 + parsed.question.name.len() + 2 + 4;
    let mut answer = query[..end].to_vec();
    answer[2..4].copy_from_slice(&[0x81, 0x80]);
    answer[4..12].copy_from_slice(&[0, 1, 0, 1, 0, 0, 0, 0]);
    answer.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
    answer.extend([93, 184, 215, 14]);
    answer
}

#[cfg(target_os = "linux")]
#[test]
fn a_guest_s_datagrams_reach_what_it_named_and_are_answered_as_from_there() {
    use std::net::IpAddr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use agentrun_egress::WorkerSettings;
    use agentrun_egress::dns::{build_query, parse_response, rcode, rtype};
    use agentrun_net::sys::apply_alone;
    use guests::{FAR, ICMP, OPEN, UDP, Wanted, address, datagram, frames, with};

    let settings = WorkerSettings {
        dns_resolver: (address(FAR[0]), 53).into(),
        udp_idle_secs: 1,
        ..WorkerSettings::default()
    };
    let wanted = |name, denied, policy| Wanted {
        name,
        denied,
        policy,
        inspected: true,
    };
    let guests = vec![
        wanted("udp-a", "", OPEN),
        wanted("udp-b", "", OPEN),
        wanted("udp-c", "93.184.0.0/16", OPEN),
        wanted("udp-d", "", NAMES),
    ];
    with("udp", settings, guests, async |all| {
        let heard = Arc::new(AtomicUsize::new(0));
        for far in FAR {
            let heard = Arc::clone(&heard);
            all.far_serves((address(far), 7_777).into(), move |said, _| {
                heard.fetch_add(1, Ordering::SeqCst);
                Some(said.to_vec())
            });
        }
        all.far_serves((address(FAR[0]), 53).into(), |query, _| {
            Some(far_answers(query))
        });
        let [a, b, c, d] = [0, 1, 2, 3].map(|at: usize| &all.guests[at]);
        let to =
            |to: IpAddr, port: u16, said: &[u8]| all.packet(to, UDP, datagram(5_000, port, said));
        let from = |from: IpAddr, port: u16, said: &[u8]| {
            all.answer(from, UDP, datagram(port, 5_000, said))
        };

        for far in FAR.map(address) {
            // Two guests that agree in all but what they say.
            a.send(&to(far, 7_777, b"of a"), 64);
            b.send(&to(far, 7_777, b"of b"), 64);
            assert_eq!(a.received(1).await, [from(far, 7_777, b"of a")]);
            assert_eq!(b.received(1).await, [from(far, 7_777, b"of b")]);
            // A large one travels as fragments both ways.
            a.send(&to(far, 7_777, &[7; 3_000]), 64);
            assert_eq!(a.received(1).await, [from(far, 7_777, &[7; 3_000])]);
            // A port that nobody holds: the far host's error quotes the guest's own datagram.
            a.send(&to(far, 9, b"nobody"), 64);
            let errors = a.received(1).await;
            assert_eq!(errors.len(), 1, "{errors:?}");
            let unreachable = if far.is_ipv4() { [3, 3] } else { [1, 4] };
            assert_eq!(errors[0].protocol, ICMP);
            assert_eq!(errors[0].bytes[..2], unreachable);
            assert_eq!((errors[0].from, errors[0].to), (far, all.own(far)));
            let quoted = &errors[0].bytes[8 + if far.is_ipv4() { 20 } else { 40 }..];
            assert_eq!(quoted[..4], datagram(5_000, 9, b"nobody")[..4]);
        }
        assert_eq!(heard.load(Ordering::SeqCst), 6);

        // What is no packet of the guest's own: another source, and another machine's address.
        let far = address(FAR[0]);
        let mut stranger = to(far, 7_777, b"stranger");
        stranger.from = address("169.254.0.22");
        a.send(&stranger, 64);
        let mut stranger = to(address(FAR[1]), 7_777, b"stranger");
        stranger.from = address("fd42:7362:6e62:ffff::3");
        a.send(&stranger, 64);
        for mut frame in frames(&to(far, 7_777, b"machine"), 64) {
            frame[12 + 6..12 + 12].copy_from_slice(&[2, 0, 0, 0, 0, 9]);
            a.write(&frame);
        }
        // What the node denies, and what the policy does not allow.
        c.send(&to(far, 7_777, b"denied"), 64);
        d.send(&to(far, 7_777, b"not allowed"), 64);
        // Its neighbour, by the address that the hub gives it.
        for neighbour in b.transit {
            c.send(&to(neighbour, 7_777, b"neighbour"), 64);
        }
        for guest in [a, b, d] {
            assert_eq!(guest.received(0).await, []);
        }
        let _ = c.received(0).await;
        assert_eq!(heard.load(Ordering::SeqCst), 6);

        // A query goes to the network's server, whatever address the guest asks, and is answered
        // as from that address; one for another name is refused there.
        let asked = address("198.51.100.7");
        for (name, code, answers) in [
            ("allowed.test", rcode::NOERROR, &[far][..]),
            ("other.test", rcode::REFUSED, &[]),
        ] {
            let query = build_query(11, name, rtype::A);
            d.send(&to(asked, 53, &query), 64);
            let received = d.received(1).await;
            assert_eq!(received.len(), 1, "{received:?}");
            assert_eq!((received[0].from, received[0].protocol), (asked, UDP));
            assert_eq!(received[0].bytes[..4], datagram(53, 5_000, b"")[..4]);
            let response = parse_response(&received[0].bytes[8..]).unwrap();
            assert_eq!((response.rcode, &response.addresses[..]), (code, answers));
        }

        // Each session that was allowed ended by its idle time, and counted what it carried.
        tokio::time::sleep(Duration::from_millis(1_300)).await;
        let records = all.records("udp-a");
        assert_eq!(records.len(), 8, "{records:?}");
        for session in records.chunks(2) {
            let [decision, end] = session else {
                panic!("{records:?}");
            };
            assert_eq!(decision["flow"], end["flow"]);
            assert_eq!(decision["decision"], "allow");
            assert_eq!(
                (&end["event"], &end["protocol"]),
                (&"end".into(), &"udp".into())
            );
            assert!(end.get("reason").is_none(), "{end}");
            let bytes = |name: &str| end[name].as_u64().unwrap();
            let carried = if end["port"] == 9 {
                (6, 0)
            } else {
                (3_004, 3_004)
            };
            assert_eq!((bytes("bytes_up"), bytes("bytes_down")), carried);
        }
        let reasons = |name: &str| -> Vec<String> {
            let records = all.records(name);
            let said = records.iter().map(|record| {
                let text = |field: &str| record[field].as_str().unwrap_or_default().to_owned();
                format!("{} {}", text("protocol"), text("reason"))
            });
            said.collect()
        };
        assert!(reasons("udp-c").contains(&"udp deny_set".to_owned()));
        assert_eq!(
            reasons("udp-d"),
            ["udp not_allowed", "dns ", "dns dns_query_denied"]
        );

        // A gate that is closed, and then an admission that is over.
        let close = all.tables.close(a.mark, a.generation);
        apply_alone(&mut all.rules, &close, "a closed gate").unwrap();
        let [a, b] = [&all.guests[0], &all.guests[1]];
        b.admission.cut.cancel();
        tokio::time::sleep(Duration::from_millis(20)).await;
        for guest in [a, b] {
            let late = datagram(5_001, 7_777, b"late");
            guest.send(&all.packet(far, UDP, late), 64);
            assert_eq!(guest.received(0).await, []);
        }
        assert_eq!(heard.load(Ordering::SeqCst), 6);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn a_live_update_ends_what_it_denies_and_leaves_the_rest_as_it_runs() {
    use std::net::IpAddr;

    use agentrun_egress::WorkerSettings;
    use agentrun_net::MarkRange;
    use agentrun_net::sys::apply_alone;
    use guests::{FAR, ICMP, UDP, Wanted, address, datagram, replacement, request, with};

    let wanted = Wanted::open("live-a");
    let guests = vec![wanted];
    with("live", WorkerSettings::default(), guests, async |all| {
        let [v4, v6] = FAR.map(address);
        for far in [v4, v6] {
            // The port a datagram came from tells which session carried it.
            all.far_serves((far, 7_777).into(), |_, peer| {
                Some(peer.port().to_be_bytes().to_vec())
            });
        }
        let next = MarkRange::DEFAULT.mark(100).unwrap();
        let transfer = all.tables.transfer(all.guests[0].mark, next);
        let say = async |all: &guests::Guests, far: IpAddr| -> Option<Vec<u8>> {
            let guest = &all.guests[0];
            guest.send(&all.packet(far, UDP, datagram(5_000, 7_777, b"?")), 64);
            let heard = guest.received(usize::from(far == v4)).await;
            assert!(heard.len() <= 1, "{heard:?}");
            heard.first().map(|answer| answer.bytes[8..].to_vec())
        };
        let ping = async |all: &guests::Guests, sequence: u16| {
            let guest = &all.guests[0];
            guest.send(&all.packet(v4, ICMP, request(v4, 7, sequence, b"")), 64);
            guest.received(0).await.len()
        };
        let (over4, over6) = (say(all, v4).await.unwrap(), say(all, v6).await.unwrap());
        assert_eq!(ping(all, 1).await, 1);
        let sockets = std::sync::Arc::clone(&all.guests[0].admission.sockets);
        // Prepared, its sockets have the next mark, which no gate knows; given up, they have the one
        // that stands.
        let update = replacement(&all.guests[0], next, ONE_ADDRESS);
        sockets.prepare(std::sync::Arc::clone(&update)).unwrap();
        sockets.put_back().unwrap();
        assert_eq!(say(all, v4).await.as_ref(), Some(&over4));
        assert_eq!(say(all, v6).await.as_ref(), Some(&over6));
        assert_eq!(ping(all, 2).await, 1);

        sockets.prepare(update).unwrap();
        apply_alone(&mut all.rules, &transfer, "a transfer").unwrap();
        let judged = sockets.publish().unwrap();
        assert_eq!((judged.kept, judged.denied), (1, 2));
        // The session that is still allowed is the one of before; the two others are over, and a
        // guest that tries again is refused.
        assert_eq!(say(all, v4).await, Some(over4));
        assert_eq!(say(all, v6).await, None);
        assert_eq!(ping(all, 3).await, 0);
        let records = all.records("live-a");
        let said = |event: &str, field: &str, value: &str| {
            let of = |r: &&serde_json::Value| r["event"] == event && r[field] == value;
            records.iter().filter(of).count()
        };
        assert_eq!(said("decision", "decision", "allow"), 3);
        assert_eq!(said("end", "reason", "cut"), 2, "{records:?}");
        let refused = records.iter().filter(|r| r["reason"] == "not_allowed");
        let refused: Vec<_> = refused.map(|r| (&r["protocol"], &r["admission"])).collect();
        let (udp, icmp, second) = ("udp".into(), "icmp".into(), 2.into());
        assert_eq!(refused, [(&udp, &second), (&icmp, &second)]);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn what_one_guest_sends_too_much_of_is_its_own_loss() {
    use agentrun_egress::WorkerSettings;
    use agentrun_net::{LISTENER4, LISTENER6};
    use guests::{FAR, ICMP, UDP, Wanted, address, datagram, frames, request, with};

    let wanted = ["much-a", "much-b"].map(Wanted::open);
    let settings = WorkerSettings::default();
    with("much", settings, wanted.into(), async |all| {
        let [a, b] = [0, 1].map(|at: usize| &all.guests[at]);
        for far in FAR.map(address) {
            all.far_serves((far, 7_777).into(), |said, _| Some(said.to_vec()));
            let large = all.packet(far, UDP, datagram(5_000, 7_777, &[7; 3_000]));
            // Fragments of datagrams that never come whole, more than the hub lets one guest have in
            // the reassembly that all share.
            let first = &frames(&large, 64)[0];
            for _ in 0..1_300 {
                a.write(first);
            }
            a.send(&large, 64);
            b.send(&large, 64);
            assert_eq!(b.received(1).await.len(), 1);
            assert_eq!(a.received(0).await, []);

            // An error for each datagram: a guest is told of some.
            for _ in 0..80 {
                b.send(&all.packet(far, UDP, datagram(5_000, 9, b"nobody")), 64);
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            }
            let errors = b.received(80).await;
            assert!(errors.iter().all(|error| error.protocol == ICMP));
            assert!((20..=45).contains(&errors.len()), "{}", errors.len());
        }

        // The worker's own address is nothing that a guest reaches by name.
        for listener in [LISTENER4.into(), LISTENER6.into()] {
            b.send(&all.packet(listener, UDP, datagram(5_000, 7_777, b"")), 64);
            b.send(
                &all.packet(listener, ICMP, request(listener, 7, 1, b"")),
                64,
            );
            assert_eq!(b.received(0).await, []);
        }
        let named = [LISTENER4.to_string(), LISTENER6.to_string()];
        let records = all.records("much-b");
        let to_listener = |r: &&serde_json::Value| named.iter().any(|n| r["ip"] == n.as_str());
        assert_eq!(records.iter().find(to_listener), None);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn an_answer_that_comes_late_passes_neither_gate_when_it_is_closed() {
    use std::time::Duration;

    use agentrun_egress::WorkerSettings;
    use agentrun_net::MarkRange;
    use agentrun_net::sys::apply_alone;
    use guests::{FAR, UDP, Wanted, address, datagram, with};

    let settings = WorkerSettings::default();
    with(
        "late",
        settings,
        vec![Wanted::open("late-a")],
        async |all| {
            const ANSWERS: Duration = Duration::from_millis(200);
            for far in FAR.map(address) {
                all.far_serves((far, 7_777).into(), |said, _| {
                    std::thread::sleep(ANSWERS);
                    Some(said.to_vec())
                });
            }
            let (mark, generation) = (all.guests[0].mark, all.guests[0].generation);
            let other = MarkRange::DEFAULT.mark(100).unwrap();
            // The admission's gate alone, and then the generation's alone.
            let gates = [
                (
                    all.tables.transfer(mark, other),
                    all.tables.transfer(other, mark),
                ),
                (
                    all.tables.close(other, generation),
                    all.tables.open(mark, generation, None),
                ),
            ];
            for (close, open) in gates {
                for far in FAR.map(address) {
                    let said = all.packet(far, UDP, datagram(5_000, 7_777, b"slow"));
                    all.guests[0].send(&said, 64);
                    assert_eq!(all.guests[0].received(1).await.len(), 1);
                    all.guests[0].send(&said, 64);
                    tokio::time::sleep(ANSWERS / 2).await;
                    apply_alone(&mut all.rules, &close, "a closed gate").unwrap();
                    tokio::time::sleep(ANSWERS).await;
                    assert_eq!(all.guests[0].received(0).await, []);
                    apply_alone(&mut all.rules, &open, "an open gate").unwrap();
                }
            }
        },
    );
}

/// What is not inspected goes to the worker by another set of the hub, and is judged and answered as
/// what is.
#[cfg(target_os = "linux")]
#[test]
fn a_guest_that_is_not_inspected_is_served_as_one_that_is() {
    use agentrun_egress::WorkerSettings;
    use guests::{FAR, ICMP, UDP, Wanted, address, datagram, request, with};

    let guest = Wanted {
        inspected: false,
        ..Wanted::open("plain-a")
    };
    with(
        "plain",
        WorkerSettings::default(),
        vec![guest],
        async |all| {
            let a = &all.guests[0];
            for far in FAR.map(address) {
                all.far_serves((far, 7_777).into(), |said, _| Some(said.to_vec()));
                a.send(&all.packet(far, UDP, datagram(5_000, 7_777, b"plain")), 64);
                let answer = all.answer(far, UDP, datagram(7_777, 5_000, b"plain"));
                assert_eq!(a.received(1).await, [answer]);
                let asked = request(far, 7, 1, b"plain");
                a.send(&all.packet(far, ICMP, asked.clone()), 64);
                let mut answer = all.answer(far, ICMP, asked);
                answer.bytes[0] = if far.is_ipv4() { 0 } else { 129 };
                assert_eq!(a.received(1).await, [answer]);
            }
            assert_eq!(all.records("plain-a").len(), 4);
        },
    );
}
