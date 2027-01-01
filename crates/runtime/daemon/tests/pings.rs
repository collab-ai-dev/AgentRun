#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A guest's pings against a kernel: the hub's real rules, an admission of the egress worker in it,
//! and a far host behind a router. Two guests of one snapshot ping the same address with the same
//! identifier, each gets its own replies, and one that pings too fast gets a few. A guest that
//! solicits a router is told the node's resolver, and its neighbour is told nothing.
//!
//! Needs Linux (a TUN driver, network namespaces, nf_tables, ping sockets), root and the `ip` tool.
//! Skipped, saying why, where one is missing.

// The tests of datagrams and connections use the rest of it.
#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod guests;

#[cfg(target_os = "linux")]
#[test]
fn each_guest_gets_the_answers_to_its_own_pings() {
    use std::net::IpAddr;
    use std::time::Duration;

    use agentrun_egress::WorkerSettings;
    use guests::{ICMP, Wanted, address, request, with};

    let wanted = [("ping-a", ""), ("ping-b", ""), ("ping-c", "93.184.0.0/16")];
    let wanted = wanted.map(|(name, denied)| Wanted {
        denied,
        ..Wanted::open(name)
    });
    with(
        "ping",
        WorkerSettings::default(),
        wanted.into(),
        async |all| {
            let [a, b, c] = [0, 1, 2].map(|at: usize| &all.guests[at]);
            let ping = |to: IpAddr, bytes: Vec<u8>| all.packet(to, ICMP, bytes);
            let answer = |from: IpAddr, mut bytes: Vec<u8>| {
                bytes[0] = if from.is_ipv4() { 0 } else { 129 };
                all.answer(from, ICMP, bytes)
            };

            for (far, beyond) in [
                ("93.184.215.14", "93.184.215.99"),
                ("2606:2800::14", "2606:2800::99"),
            ] {
                let (far, beyond) = (address(far), address(beyond));
                // Two guests that agree in all but what they say: one answer each, its own.
                let (from_a, from_b) = (request(far, 7, 1, b"of a"), request(far, 7, 1, b"of b"));
                a.send(&ping(far, from_a.clone()), 64);
                b.send(&ping(far, from_b.clone()), 64);
                assert_eq!(a.received(1).await, [answer(far, from_a)]);
                assert_eq!(b.received(1).await, [answer(far, from_b)]);
                // A large one travels as fragments both ways, and none is lost of it.
                let large = request(far, 7, 2, &[7; 3_000]);
                a.send(&ping(far, large.clone()), 64);
                assert_eq!(a.received(1).await, [answer(far, large)]);
                // The router's error to a request whose hops it uses up quotes the guest's own.
                let traced = request(beyond, 9, 1, b"");
                a.send(&ping(beyond, traced.clone()), 1);
                let errors = a.received(1).await;
                assert_eq!(errors.len(), 1, "{errors:?}");
                let kind = if far.is_ipv4() { 11 } else { 3 };
                assert_eq!(errors[0].bytes[..2], [kind, 0]);
                assert_eq!((errors[0].from, errors[0].to), (beyond, all.own(beyond)));
                let quoted = &errors[0].bytes[8 + if far.is_ipv4() { 20 } else { 40 }..];
                assert_eq!((quoted[0], &quoted[4..8]), (traced[0], &traced[4..8]));
                // The gateway answers its own.
                let gateway = if far.is_ipv4() {
                    all.ipv4.gateway
                } else {
                    all.ipv6.gateway
                };
                let near = request(gateway, 7, 3, b"near");
                b.send(&ping(gateway, near.clone()), 64);
                assert_eq!(b.received(1).await, [answer(gateway, near)]);
            }

            // An address its node denies, and an ICMP message that is no echo request.
            let far = address("93.184.215.14");
            c.send(&ping(far, request(far, 7, 1, b"denied")), 64);
            let mut timestamp = request(far, 7, 1, &[0; 12]);
            timestamp[0] = 13;
            b.send(&ping(far, timestamp), 64);
            assert_eq!(c.received(0).await, []);
            assert_eq!(b.received(0).await, []);

            // A burst: what the hub lets through at once is answered, and the rest is dropped.
            for sequence in 0..40 {
                b.send(&ping(far, request(far, 8, sequence, b"fast")), 64);
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            let answered = b.received(40).await.len();
            assert!((10..=22).contains(&answered), "{answered} answers");
            // Its neighbour does not notice.
            let calm = request(far, 7, 4, b"calm");
            a.send(&ping(far, calm.clone()), 64);
            assert_eq!(a.received(1).await, [answer(far, calm)]);

            // An admission that ends answers no more.
            a.admission.cut.cancel();
            tokio::time::sleep(Duration::from_millis(20)).await;
            a.send(&ping(far, request(far, 7, 5, b"late")), 64);
            assert_eq!(a.received(0).await, []);
            // Each session of it has a decision and one end; a refused one has no end.
            let records = all.records("ping-a");
            assert!(records.len() >= 8, "{records:?}");
            for session in records.chunks(2) {
                let [decision, end] = session else {
                    panic!("{records:?}");
                };
                assert_eq!(decision["flow"], end["flow"]);
                assert_eq!(
                    (&decision["event"], &end["event"]),
                    (&"decision".into(), &"end".into())
                );
                assert_eq!(decision["decision"], "allow");
                assert_eq!(end["protocol"], "icmp");
                assert!(end.get("port").is_none(), "{end}");
                assert_eq!(end["reason"], "cut");
                assert!(end["bytes_up"].as_u64() >= Some(8), "{end}");
            }
            let refused = all.records("ping-c");
            assert_eq!(refused.len(), 1, "{refused:?}");
            assert_eq!(refused[0]["reason"], "deny_set");
        },
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_guest_that_solicits_a_router_is_told_the_resolver_and_its_neighbour_is_not() {
    use std::net::{IpAddr, Ipv6Addr};
    use std::time::Duration;

    use agentrun_egress::WorkerSettings;
    use agentrun_egress::advert::{ALL_NODES, ALL_ROUTERS, GATEWAY, advertisement};
    use agentrun_net::{GATEWAY_MAC, link_local};
    use guests::{FAR, ICMP, Packet, Wanted, address, with};

    assert_eq!(GATEWAY, link_local(GATEWAY_MAC));
    let IpAddr::V6(resolver) = address(FAR[1]) else {
        panic!("the far host has no IPv6 address");
    };
    let settings = WorkerSettings {
        dns_resolver: (resolver, 53).into(),
        guests_solicit: true,
        ..WorkerSettings::default()
    };
    let wanted = ["asks-a", "asks-b"].map(Wanted::open);
    with("asks", settings, wanted.into(), async move |all| {
        let [a, b] = [0, 1].map(|at: usize| &all.guests[at]);
        let solicitation = Packet {
            from: Ipv6Addr::UNSPECIFIED.into(),
            to: ALL_ROUTERS.into(),
            protocol: ICMP,
            bytes: vec![133, 0, 0, 0, 0, 0, 0, 0],
        };
        let told = Packet {
            from: GATEWAY.into(),
            to: ALL_NODES.into(),
            protocol: ICMP,
            bytes: advertisement(resolver).into(),
        };
        // One that has passed a router is none of the link.
        a.send(&solicitation, 254);
        assert_eq!(a.received(0).await, []);
        // Ten at once get one answer.
        for _ in 0..10 {
            a.send(&solicitation, 255);
        }
        let told = [told];
        assert_eq!(a.received(1).await, told);
        assert_eq!(b.received(0).await, []);
        tokio::time::sleep(Duration::from_millis(1_100)).await;
        a.send(&solicitation, 255);
        assert_eq!(a.received(1).await, told);
        assert_eq!(b.received(0).await, []);
    });
}

#[cfg(target_os = "linux")]
#[test]
fn all_guests_together_ping_at_the_rate_of_the_hub() {
    use std::time::Duration;

    use agentrun_egress::WorkerSettings;
    use agentrun_net::HubLimits;
    use guests::{FAR, ICMP, Wanted, address, request, with_limits};

    let limits = HubLimits {
        all_echoes_per_second: 6,
        ..HubLimits::default()
    };
    let wanted = ["many-a", "many-b"].map(Wanted::open);
    let settings = WorkerSettings::default();
    with_limits("many", settings, limits, wanted.into(), async |all| {
        let far = address(FAR[0]);
        // Each is far below its own rate.
        for guest in &all.guests {
            for sequence in 0..5 {
                let bytes = request(far, 7, sequence, b"");
                guest.send(&all.packet(far, ICMP, bytes), 64);
                tokio::time::sleep(Duration::from_millis(3)).await;
            }
        }
        let mut answered = 0;
        for guest in &all.guests {
            answered += guest.received(5).await.len();
        }
        assert!((6..=7).contains(&answered), "{answered} answers");
    });
}
