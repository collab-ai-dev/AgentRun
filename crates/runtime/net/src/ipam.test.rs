use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

use agentrun_network_policy::Cidr;

use super::*;
use crate::error::NetError;
use crate::marks::Zone;

fn settings(v4: &str, v6: &str, slots: u32) -> IpamSettings {
    IpamSettings {
        ipv4_pool: Some(Cidr::parse(v4).unwrap()),
        ipv6_pool: Some(Cidr::parse(v6).unwrap()),
        max_network_slots: slots,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    }
}

#[test]
fn the_pool_size_follows_the_bound_and_the_smaller_pool() {
    let ipam = Ipam::new(&settings("10.240.0.0/16", "fd42:7362:6e61::/48", 1_024)).unwrap();
    // 1,024 slots + the uplink + 512 a second over 40 seconds.
    assert_eq!(ipam.subnets(), 1_024 + 1 + 512 * 40);
    let small = Ipam::new(&settings("10.240.0.0/24", "fd42:7362:6e61::/48", 1_024)).unwrap();
    assert_eq!(small.subnets(), 128);
    assert!(Ipam::new(&settings("10.240.0.0/31", "fd42::/48", 4)).is_err());
    assert!(Ipam::new(&settings("192.0.0.0/24", "fd42::/48", 4)).is_err());
    assert!(Ipam::new(&settings("fd42::/48", "fd43::/48", 4)).is_err());
}

#[test]
fn the_uplink_holds_the_first_subnet_and_generations_the_second_address_of_theirs() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/16", "fd42:7362:6e61::/48", 16)).unwrap();
    let uplink = ipam.uplink();
    assert_eq!(
        uplink.v4,
        Some((Ipv4Addr::new(10, 240, 0, 0), Ipv4Addr::new(10, 240, 0, 1)))
    );
    let (root6, hub6) = uplink.v6.unwrap();
    assert_eq!(root6, "fd42:7362:6e61::".parse::<Ipv6Addr>().unwrap());
    assert_eq!(hub6, "fd42:7362:6e61::1".parse::<Ipv6Addr>().unwrap());
    let now = Instant::now();
    let first = ipam.allocate(now).unwrap();
    assert_eq!(first.subnet, 1);
    assert_eq!(first.zone.get(), 1);
    assert_eq!(first.transit_v4, Some(Ipv4Addr::new(10, 240, 0, 3)));
    assert_eq!(first.transit_v6, Some("fd42:7362:6e61::5".parse().unwrap()));
    assert_eq!(first.listener_port(), 1);
    let second = ipam.allocate(now).unwrap();
    assert_eq!(second.zone.get(), 2);
    assert_eq!(second.transit_v4, Some(Ipv4Addr::new(10, 240, 0, 5)));
}

#[test]
fn a_retired_generation_returns_only_after_the_sweep_and_the_delay() {
    let mut s = settings("10.240.0.0/28", "fd42::/48", 1);
    s.reuse_delay = Duration::from_secs(30);
    let mut ipam = Ipam::new(&s).unwrap();
    // A /28 holds 8 subnets: the uplink's and 7.
    let now = Instant::now();
    let generations: Vec<_> = (0..7).map(|_| ipam.allocate(now).unwrap()).collect();
    assert!(matches!(
        ipam.allocate(now),
        Err(NetError::PoolSpent { .. })
    ));
    assert_eq!(ipam.waiting_for_sweep(), 0);
    ipam.retire(generations[2], now);
    assert_eq!(ipam.waiting_for_sweep(), 1);
    assert_eq!(ipam.oldest_retired(), Some(now));
    assert!(ipam.allocate(now).is_err());
    let batch = ipam.sweep_batch(64);
    assert_eq!(batch, vec![generations[2]]);
    ipam.sweep_failed(&batch, now);
    assert_eq!(ipam.waiting_for_sweep(), 1);
    let batch = ipam.sweep_batch(64);
    ipam.swept(&batch, now);
    assert_eq!(ipam.counts().cooling, 1);
    // The zone is free now, the addresses not yet.
    assert!(ipam.allocate(now + Duration::from_secs(29)).is_err());
    let again = ipam.allocate(now + Duration::from_secs(30)).unwrap();
    assert_eq!(again.subnet, generations[2].subnet);
    assert_ne!(again.zone, generations[2].zone);
    assert_eq!(
        ipam.counts(),
        IpamCounts {
            live: 7,
            sweeping: 0,
            cooling: 0,
            free: 0
        }
    );
}

#[test]
fn zones_go_round_robin() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/16", "fd42::/48", 100)).unwrap();
    let now = Instant::now();
    let first = ipam.allocate(now).unwrap();
    ipam.retire(first, now);
    let batch = ipam.sweep_batch(1);
    ipam.swept(&batch, now);
    // Zone 1 is free again, but the cursor moves on.
    assert_eq!(ipam.allocate(now).unwrap().zone.get(), 2);
}

#[test]
fn a_restart_holds_recorded_generations_first() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/16", "fd42::/48", 100)).unwrap();
    let held = ipam.hold(Zone::new(9).unwrap(), 5).unwrap();
    assert_eq!(held.transit_v4, Some(Ipv4Addr::new(10, 240, 0, 11)));
    assert!(ipam.hold(Zone::new(9).unwrap(), 6).is_err());
    assert!(ipam.hold(Zone::new(10).unwrap(), 5).is_err());
    assert!(ipam.hold(Zone::new(10).unwrap(), 0).is_err());
    let now = Instant::now();
    let subnets: Vec<u32> = (0..6).map(|_| ipam.allocate(now).unwrap().subnet).collect();
    assert_eq!(subnets, vec![6, 7, 8, 9, 10, 11]);
    let later: Vec<u32> = (0..4).map(|_| ipam.allocate(now).unwrap().subnet).collect();
    assert_eq!(later, vec![12, 13, 14, 15]);
    assert!(ipam.held_zones().any(|zone| zone.get() == 9));
    let addresses = ipam.held_addresses();
    assert!(addresses.contains(&IpAddr::V4(Ipv4Addr::new(10, 240, 0, 11))));
    assert_eq!(addresses.len(), 2 * 11);
}
