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

fn done(generations: &[SlotGeneration]) -> Halved<SlotGeneration> {
    Halved {
        done: generations.to_vec(),
        alone: Vec::new(),
        again: Vec::new(),
    }
}

fn again(generations: &[SlotGeneration]) -> Halved<SlotGeneration> {
    Halved {
        done: Vec::new(),
        alone: Vec::new(),
        again: generations.to_vec(),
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
    ipam.pass_ended(&again(&batch), now);
    assert_eq!(ipam.waiting_for_sweep(), 1);
    let batch = ipam.sweep_batch(64);
    ipam.pass_ended(&done(&batch), now);
    assert_eq!(ipam.counts().cooling, 1);
    // The zone is free now, the addresses not yet.
    assert!(ipam.allocate(now + Duration::from_secs(29)).is_err());
    let next = ipam.allocate(now + Duration::from_secs(30)).unwrap();
    assert_eq!(next.subnet, generations[2].subnet);
    assert_ne!(next.zone, generations[2].zone);
    assert_eq!(
        ipam.counts(),
        IpamCounts {
            live: 7,
            sweeping: 0,
            cooling: 0,
            free: 0,
            apart: 0,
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
    ipam.pass_ended(&done(&batch), now);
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

#[test]
fn a_pass_of_which_nothing_went_through_is_tried_again_ever_later() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/16", "fd42::/48", 200)).unwrap();
    let start = Instant::now();
    let generations: Vec<_> = (0..100).map(|_| ipam.allocate(start).unwrap()).collect();
    for generation in &generations {
        ipam.retire(*generation, start);
    }
    assert!(ipam.sweep_due(start, false), "more than a batch waits");
    let mut now = start;
    for wait in [1, 2, 4, 8, 10, 10] {
        let batch = ipam.sweep_batch(4_096);
        assert_eq!(batch, generations, "their order is kept");
        ipam.pass_ended(&again(&batch), now);
        now += Duration::from_secs(wait);
        assert!(!ipam.sweep_due(now - Duration::from_millis(1), true));
        assert!(ipam.sweep_due(now, false), "{wait} s later");
    }
    // One that goes through ends the wait.
    let batch = ipam.sweep_batch(4_096);
    ipam.pass_ended(&done(&batch), now);
    let live = ipam.allocate(now).unwrap();
    ipam.retire(live, now);
    assert!(!ipam.sweep_due(now, false));
    assert!(ipam.sweep_due(now, true));
}

#[test]
fn a_generation_that_fails_alone_is_set_apart_and_comes_back_when_a_sweep_goes_through() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/28", "fd42::/48", 1)).unwrap();
    let now = Instant::now();
    let generations: Vec<_> = (0..7).map(|_| ipam.allocate(now).unwrap()).collect();
    for generation in &generations[..3] {
        ipam.retire(*generation, now);
    }
    let batch = ipam.sweep_batch(64);
    ipam.pass_ended(
        &Halved {
            done: vec![batch[0]],
            alone: vec![batch[1]],
            again: vec![batch[2]],
        },
        now,
    );
    assert_eq!(ipam.set_apart(), 1);
    assert_eq!(ipam.waiting_for_sweep(), 1);
    assert_eq!(ipam.counts().sweeping, 2);
    assert_eq!(ipam.counts().apart, 1);
    // What the pass did not come to is due a second later, what was set apart ten.
    assert!(!ipam.sweep_due(now, true));
    assert!(ipam.sweep_due(now + SWEEP_RETRY, false));
    assert!(ipam.apart_pass(now + SWEEP_RETRY).is_none());
    let later = now + SWEEP_APART;
    let pass = ipam.apart_pass(later).unwrap();
    assert_eq!(pass.generations(), [batch[1]]);
    // It is kept as long as one of its objects is.
    let kept = BTreeSet::from([Remnant::Source(IpAddr::V4(batch[1].transit_v4.unwrap()))]);
    assert_eq!(ipam.apart_ended(&kept, later), 0);
    assert!(ipam.apart_pass(later).is_none());
    assert!(ipam.held_zones().any(|zone| zone == batch[1].zone));
    let last = later + SWEEP_APART;
    assert!(ipam.apart_pass(last).is_some());
    assert_eq!(ipam.apart_ended(&BTreeSet::new(), last), 1);
    assert!(!ipam.held_zones().any(|zone| zone == batch[1].zone));
    assert_eq!(ipam.counts().apart, 0);
    assert_eq!(ipam.counts().cooling, 2);
    assert!(ipam.apart_pass(last + SWEEP_APART).is_none());
}

#[test]
fn what_the_purge_could_not_delete_holds_back_its_zone_or_its_subnet_alone() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/28", "fd42::/48", 1)).unwrap();
    let now = Instant::now();
    let held = ipam.hold(Zone::new(9).unwrap(), 5).unwrap();
    assert!(ipam.hold_back(Remnant::Zone(1), now));
    assert!(!ipam.hold_back(Remnant::Zone(1), now), "once");
    assert!(ipam.hold_back(Remnant::Source("10.240.0.7".parse().unwrap()), now));
    // Another object of the same subnet, a held generation's, one no generation is given, and
    // one outside the pools.
    for (address, held) in [
        ("fd42::d", false),
        ("10.240.0.11", false),
        ("10.240.0.6", false),
        ("10.240.0.1", false),
        ("192.168.1.1", false),
        ("fd42::5", true),
    ] {
        let remnant = Remnant::Source(address.parse().unwrap());
        assert_eq!(ipam.hold_back(remnant, now), held, "{address}");
    }
    assert_eq!(ipam.set_apart(), 3);
    let counts = ipam.counts();
    assert_eq!((counts.live, counts.sweeping, counts.free), (1, 2, 4));
    let given: Vec<_> = (0..4).map(|_| ipam.allocate(now).unwrap()).collect();
    let subnets: Vec<u32> = given.iter().map(|g| g.subnet).collect();
    assert!(!subnets.contains(&1) && !subnets.contains(&3) && !subnets.contains(&held.subnet));
    assert!(given.iter().all(|g| g.zone.get() != 1));
    assert!(ipam.allocate(now).is_err());
    let later = now + SWEEP_APART;
    let pass = ipam.apart_pass(later).unwrap();
    assert!(pass.generations().is_empty() && !pass.is_empty());
    assert_eq!(pass.remnants().count(), 1 + 2 * 2);
    // The kernel lets go of one of them, then of all.
    let kept = BTreeSet::from([
        Remnant::Zone(1),
        Remnant::Source("10.240.0.7".parse().unwrap()),
    ]);
    assert_eq!(ipam.apart_ended(&kept, later), 1);
    let last = later + SWEEP_APART;
    assert_eq!(ipam.apart_ended(&BTreeSet::new(), last), 2);
    let cooled = last + Duration::from_secs(30);
    let mut back: Vec<u32> = (0..2)
        .map(|_| ipam.allocate(cooled).unwrap().subnet)
        .collect();
    back.sort_unstable();
    assert_eq!(back, [1, 3]);
}
