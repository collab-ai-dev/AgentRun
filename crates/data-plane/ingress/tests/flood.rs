//! Drills of many connections: 10,000 that say nothing, and 5,000 of one address. They need more
//! descriptors than a test run usually has (`ulimit -n 40000`), so they run when they are asked for.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

use agentrun_dp_ingress::ClientBounds;
use support::*;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

const HOST: &str = "ingress.example.com";

async fn crowded(connections: usize, per_address: usize, bind: SocketAddr) -> Harness {
    let owner = fake_owner().await;
    let control = FakeControl::default();
    control.route_tag_to(&owner.origin());
    let options = Options {
        clients: ClientBounds {
            connections,
            per_address,
        },
        bind,
        ..Options::default()
    };
    start(control, options).await
}

/// `count` connections that send nothing. Each closes with a reset, so none keeps its port.
async fn silent(count: usize, to: SocketAddr) -> Vec<TcpStream> {
    let mut all = Vec::with_capacity(count);
    for _ in 0..count {
        let stream = TcpStream::connect(to).await.unwrap();
        stream.set_zero_linger().unwrap();
        all.push(stream);
    }
    all
}

/// How long a new client with a ticket waits for its answer.
async fn answered(to: SocketAddr) -> Duration {
    let started = Instant::now();
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let raw = get(to, HOST, &target, &[]).await;
    assert_eq!(raw.status, 200, "{raw:?}");
    started.elapsed()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a drill: 20,000 descriptors"]
async fn a_client_is_served_beside_ten_thousand_that_say_nothing() {
    let loopback = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let h = crowded(12_000, 0, loopback).await;
    let crowd = silent(10_000, h.address).await;
    let took = answered(h.address).await;
    eprintln!("beside {} silent connections: {took:?}", crowd.len());
    assert!(took < Duration::from_secs(1), "{took:?}");
}

/// One address opens 5,000 connections and leaves them; the client of another address is served as
/// before, for the first gives up its own oldest.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a drill: 10,000 descriptors"]
async fn a_flood_of_one_address_costs_no_other_address() {
    let every = SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0));
    let h = crowded(1_024, 256, every).await;
    let port = h.address.port();
    let at = |address: IpAddr| SocketAddr::new(address, port);
    let flood = tokio::spawn(silent(5_000, at(Ipv4Addr::LOCALHOST.into())));
    let mut slowest = Duration::ZERO;
    let mut asked = 0;
    while !flood.is_finished() {
        slowest = slowest.max(answered(at(Ipv6Addr::LOCALHOST.into())).await);
        asked += 1;
    }
    let mut crowd = flood.await.unwrap();
    let after = answered(at(Ipv6Addr::LOCALHOST.into())).await;
    eprintln!("during the flood {asked} requests, the slowest {slowest:?}; after it {after:?}");
    assert!(after < Duration::from_millis(50), "{after:?}");
    // The oldest went first, and the newest are still there.
    let ended = tokio::time::timeout(Duration::from_secs(5), crowd[0].read_u8()).await;
    assert!(ended.unwrap().is_err());
    let newest = tokio::time::timeout(Duration::from_millis(100), crowd[4_999].read_u8()).await;
    assert!(newest.is_err(), "{newest:?}");
}
