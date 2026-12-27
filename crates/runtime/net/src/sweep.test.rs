use std::net::IpAddr;
use std::time::{Duration, Instant};

use agentrun_network_policy::{Cidr, Family};

use super::*;
use crate::conntrack::{CtEntry, CtZones, SockEntry};
use crate::ipam::{Ipam, IpamSettings};

fn generations(count: usize) -> Vec<crate::ipam::SlotGeneration> {
    let mut ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(Cidr::parse("10.240.0.0/16").unwrap()),
        ipv6_pool: Some(Cidr::parse("fd42:7362:6e61::/48").unwrap()),
        max_network_slots: 64,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    let now = Instant::now();
    (0..count).map(|_| ipam.allocate(now).unwrap()).collect()
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn entry(source: &str, zone: u16) -> CtEntry {
    CtEntry {
        family: if source.contains(':') {
            Family::V6
        } else {
            Family::V4
        },
        source: ip(source),
        zones: CtZones {
            original: zone,
            ..CtZones::default()
        },
        mark: 0,
        tcp_state: None,
        id: None,
        tuple: Vec::new(),
    }
}

#[test]
fn a_pass_is_due_by_count_age_or_a_spent_pool() {
    let now = Instant::now();
    assert!(!pass_due(0, None, now, true));
    assert!(!pass_due(3, Some(now), now, false));
    assert!(pass_due(SWEEP_BATCH, Some(now), now, false));
    assert!(pass_due(1, Some(now), now + SWEEP_AGE, false));
    assert!(pass_due(1, Some(now), now, true));
}

#[test]
fn a_pass_owns_its_sockets_zones_and_sources() {
    let gens = generations(2);
    let pass = SweepPass::new(vec![gens[1]]);
    let port = gens[1].listener_port();
    let socket = |local: &str, port: u16| SockEntry {
        family: Family::V4,
        protocol: 6,
        state: 6,
        local: ip(local),
        local_port: port,
        remote: ip("169.254.0.21"),
        remote_port: 50_000,
        id: [0; 48],
    };
    assert!(pass.owns_socket(&socket("192.0.0.8", port)));
    assert!(!pass.owns_socket(&socket("192.0.0.8", gens[0].listener_port())));
    assert!(!pass.owns_socket(&socket("10.0.0.1", port)));
    let zone = gens[1].zone.get();
    assert_eq!(pass.zone_of(&entry("169.254.0.21", zone)), Some(zone));
    let other = gens[0].zone.get();
    assert_eq!(pass.zone_of(&entry("169.254.0.21", other)), None);
    let stale = pass.clone().with_stale([other], [ip("10.240.9.9")]);
    assert_eq!(stale.zone_of(&entry("169.254.0.21", other)), Some(other));
    assert!(stale.owns_root_entry(&entry("10.240.9.9", 0)));
    assert_eq!(stale.generations(), pass.generations());
    assert_eq!(stale.remnants().count(), pass.remnants().count() + 2);
    let transit = gens[1].transit_v4.unwrap().to_string();
    assert!(pass.owns_root_entry(&entry(&transit, 0)));
    assert_eq!(pass.sources(Family::V4).len(), 1);
    assert_eq!(pass.sources(Family::V6).len(), 1);
}

#[test]
fn the_purge_keeps_what_held_generations_account_for() {
    let gens = generations(2);
    let purge = Purge::new(
        [gens[0].zone.get()],
        gens[0].transit(),
        vec![Cidr::parse("10.240.0.0/16").unwrap()],
    );
    let (held, stale) = (gens[0].zone.get(), gens[1].zone.get());
    assert_eq!(purge.stale_zone(&entry("169.254.0.21", held)), None);
    assert_eq!(purge.stale_zone(&entry("169.254.0.21", stale)), Some(stale));
    assert_eq!(purge.stale_zone(&entry("169.254.0.21", 0)), None);
    let uplink = [ip("10.240.0.0"), ip("10.240.0.1")];
    let held = gens[0].transit_v4.unwrap().to_string();
    let stale = gens[1].transit_v4.unwrap().to_string();
    assert!(!purge.purges_root_entry(&entry(&held, 0), &uplink));
    assert!(purge.purges_root_entry(&entry(&stale, 0), &uplink));
    assert!(!purge.purges_root_entry(&entry("10.240.0.1", 0), &uplink));
    assert!(!purge.purges_root_entry(&entry("192.168.1.1", 0), &uplink));
}

#[test]
fn halves_find_every_item_that_fails_alone() {
    let items: Vec<usize> = (0..40).collect();
    for first in 0..items.len() {
        for second in first..items.len() {
            let halved = in_halves(&items, 16, 25, |part| {
                !part.contains(&first) && !part.contains(&second)
            });
            let mut alone = vec![first, second];
            alone.dedup();
            assert_eq!(halved.alone, alone);
            assert!(halved.again.is_empty());
            assert_eq!(halved.done.len(), items.len() - alone.len());
        }
    }
}

#[test]
fn where_nothing_goes_through_nothing_failed_alone_and_the_requests_are_bounded() {
    let items: Vec<usize> = (0..4_096).collect();
    let mut asked = 0;
    let halved = in_halves(&items, 16, 25, |_| {
        asked += 1;
        false
    });
    assert_eq!(asked, 25);
    assert!(halved.done.is_empty() && halved.alone.is_empty());
    let mut again = halved.again.clone();
    again.sort_unstable();
    assert_eq!(again, items);
    // What was not come to goes first next time.
    assert_ne!(halved.again[0], 0);
    // A request that goes through is asked once.
    let mut asked = 0;
    let halved = in_halves(&items, 16, 25, |_| {
        asked += 1;
        true
    });
    assert_eq!((asked, halved.done), (4_096 / 16, items));
}
