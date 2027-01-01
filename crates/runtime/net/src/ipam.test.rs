use std::net::{Ipv4Addr, Ipv6Addr};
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

fn clean(generation: SlotGeneration) -> Retired {
    Retired {
        generation,
        dirty: false,
    }
}

fn done(generations: &[Retired]) -> Halved<Retired> {
    Halved {
        done: generations.to_vec(),
        alone: Vec::new(),
        again: Vec::new(),
    }
}

fn again(generations: &[Retired]) -> Halved<Retired> {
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
    ipam.retire(generations[2], false, now);
    assert_eq!(ipam.waiting_for_sweep(), 1);
    assert_eq!(ipam.oldest_retired(), Some(now));
    assert!(ipam.allocate(now).is_err());
    let batch = ipam.sweep_batch(64);
    assert_eq!(batch, vec![clean(generations[2])]);
    ipam.pass_ended(&again(&batch), now);
    assert_eq!(ipam.waiting_for_sweep(), 1);
    let batch = ipam.sweep_batch(64);
    ipam.pass_ended(&done(&batch), now);
    assert_eq!(ipam.counts().cooling, 1);
    // The zone is free now, the addresses not yet.
    assert!(ipam.allocate(now + Duration::from_secs(1)).is_err());
    let next = ipam.allocate(now + Duration::from_secs(30)).unwrap();
    assert_eq!(ipam.given_early(), 0);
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
    ipam.retire(first, false, now);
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
    assert_eq!(
        subnets,
        vec![1, 2, 3, 4, 6, 7],
        "the held one is passed over"
    );
    assert!(ipam.held_zones().any(|zone| zone.get() == 9));
    assert_eq!(ipam.held_zones().count(), 7);
}

/// The process after this one goes on where this one stopped, held generations or not.
#[test]
fn a_restart_goes_on_where_the_last_process_stopped() {
    let settings = settings("10.240.0.0/27", "fd42::/48", 100);
    let mut ipam = Ipam::new(&settings).unwrap();
    let now = Instant::now();
    for _ in 0..5 {
        ipam.allocate(now).unwrap();
    }
    let (zone, subnet) = ipam.position();
    assert_eq!((zone, subnet), (6, 6));
    let mut next = Ipam::new(&settings).unwrap();
    next.go_on_at(zone, subnet);
    next.hold(Zone::new(7).unwrap(), 6).unwrap();
    let given: Vec<_> = (0..14)
        .map(|_| next.allocate(now).unwrap())
        .map(|given| (given.zone.get(), given.subnet))
        .collect();
    assert_eq!(given[..3], [(6, 7), (8, 8), (9, 9)]);
    // Past the last subnet it goes on at the first, which is the uplink's neighbour.
    assert_eq!(
        given[9..],
        [(16, 1), (17, 2), (18, 3), (19, 4), (20, 5)][..]
    );
    assert!(next.allocate(now).is_err());
    // Numbers that fit no pool are brought inside, and the last zone is followed by the first.
    let mut last = Ipam::new(&settings).unwrap();
    last.go_on_at(u16::MAX, 1 << 30);
    assert_eq!(last.allocate(now).unwrap().zone.get(), u16::MAX);
    assert_eq!(last.allocate(now).unwrap().zone.get(), 1);
}

/// Where the pools hold nothing else, an address serves again two seconds after its sweep.
#[test]
fn a_spent_pool_gives_a_cooled_address_early() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/29", "fd42::/48", 1)).unwrap();
    let now = Instant::now();
    let given: Vec<_> = (0..3).map(|_| ipam.allocate(now).unwrap()).collect();
    ipam.retire(given[0], false, now);
    assert!(ipam.comes_back());
    let batch = ipam.sweep_batch(64);
    ipam.pass_ended(&done(&batch), now);
    assert!(ipam.comes_back());
    assert!(
        ipam.allocate(now + EARLY_REUSE - Duration::from_millis(1))
            .is_err()
    );
    let again = ipam.allocate(now + EARLY_REUSE).unwrap();
    assert_eq!((again.subnet, ipam.given_early()), (given[0].subnet, 1));
    assert!(!ipam.comes_back());
}

/// The time a pass is due by itself is the first at which it is due.
#[test]
fn a_pass_is_due_at_its_time_and_not_before() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/16", "fd42::/48", 200)).unwrap();
    let start = Instant::now();
    assert_eq!(ipam.sweep_at(start, true), None, "nothing waits");
    let step = Duration::from_millis(1);
    let first = ipam.allocate(start).unwrap();
    ipam.retire(first, true, start);
    let due = ipam.sweep_at(start, false).unwrap();
    assert_eq!(due, start + SWEEP_AGE);
    assert!(ipam.sweep_due(due, false) && !ipam.sweep_due(due - step, false));
    assert_eq!(ipam.sweep_at(start, true), Some(start), "a spent pool");
    // Eighty whose pass failed are due after its wait, not after their age.
    for _ in 0..79 {
        let next = ipam.allocate(start).unwrap();
        ipam.retire(next, false, start);
    }
    let batch = ipam.sweep_batch(4_096);
    assert_eq!(
        (batch.len(), batch[0].dirty, batch[1].dirty),
        (80, true, false)
    );
    ipam.pass_ended(&again(&batch), start);
    let due = ipam.sweep_at(start, false).unwrap();
    assert_eq!(due, start + SWEEP_RETRY);
    assert!(ipam.sweep_due(due, false) && !ipam.sweep_due(due - step, true));
    assert_eq!(ipam.sweep_batch(1)[0], batch[0], "still to be cleaned");
}

#[test]
fn every_zone_is_given_out_once_before_any_comes_again() {
    let mut zones = Numbers::new(1 << 16);
    zones.insert(0);
    let mut next = 40_000;
    for _ in 1..1u32 << 16 {
        let zone = zones.free_from(next).unwrap();
        assert!(zone != 0 && zones.insert(zone));
        next = (zone + 1) % (1 << 16);
    }
    assert_eq!(zones.free_from(next), None);
    assert!(zones.remove(77) && !zones.remove(77));
    assert_eq!(zones.free_from(40_000), Some(77));
    // A length that ends within a word.
    let mut few = Numbers::new(70);
    assert!((0..69).all(|number| few.insert(number)));
    assert_eq!(few.free_from(3), Some(69));
    assert!(!few.insert(70));
    assert_eq!(few.iter().count(), 69);
}

#[test]
fn a_pass_of_which_nothing_went_through_is_tried_again_ever_later() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/16", "fd42::/48", 200)).unwrap();
    let start = Instant::now();
    let generations: Vec<_> = (0..100).map(|_| ipam.allocate(start).unwrap()).collect();
    for generation in &generations {
        ipam.retire(*generation, false, start);
    }
    let retired: Vec<_> = generations.iter().copied().map(clean).collect();
    assert!(ipam.sweep_due(start, false), "more than a batch waits");
    let mut now = start;
    for wait in [1, 2, 4, 8, 10, 10] {
        let batch = ipam.sweep_batch(4_096);
        assert_eq!(batch, retired, "their order is kept");
        ipam.pass_ended(&again(&batch), now);
        now += Duration::from_secs(wait);
        assert!(!ipam.sweep_due(now - Duration::from_millis(1), true));
        assert!(ipam.sweep_due(now, false), "{wait} s later");
    }
    // One that goes through ends the wait.
    let batch = ipam.sweep_batch(4_096);
    ipam.pass_ended(&done(&batch), now);
    let live = ipam.allocate(now).unwrap();
    ipam.retire(live, false, now);
    assert!(!ipam.sweep_due(now, false));
    assert!(ipam.sweep_due(now, true));
}

#[test]
fn a_generation_that_fails_alone_is_set_apart_and_comes_back_when_a_sweep_goes_through() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/28", "fd42::/48", 1)).unwrap();
    let now = Instant::now();
    let generations: Vec<_> = (0..7).map(|_| ipam.allocate(now).unwrap()).collect();
    for generation in &generations[..3] {
        ipam.retire(*generation, false, now);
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
    assert_eq!(pass.generations(), [batch[1].generation]);
    // It is kept as long as one of its objects is.
    let kept = BTreeSet::from([batch[1].generation.zone.get()]);
    assert_eq!(ipam.apart_ended(&kept, later), 0);
    assert!(ipam.apart_pass(later).is_none());
    assert!(
        ipam.held_zones()
            .any(|zone| zone == batch[1].generation.zone)
    );
    let last = later + SWEEP_APART;
    assert!(ipam.apart_pass(last).is_some());
    assert_eq!(ipam.apart_ended(&BTreeSet::new(), last), 1);
    assert!(
        !ipam
            .held_zones()
            .any(|zone| zone == batch[1].generation.zone)
    );
    assert_eq!(ipam.counts().apart, 0);
    assert_eq!(ipam.counts().cooling, 2);
    assert!(ipam.apart_pass(last + SWEEP_APART).is_none());
}

#[test]
fn what_the_purge_could_not_delete_holds_back_its_zone_alone() {
    let mut ipam = Ipam::new(&settings("10.240.0.0/28", "fd42::/48", 1)).unwrap();
    let now = Instant::now();
    let held = ipam.hold(Zone::new(9).unwrap(), 5).unwrap();
    assert!(ipam.hold_back(1, now));
    assert!(!ipam.hold_back(1, now), "once");
    assert!(!ipam.hold_back(0, now), "no guest's");
    assert!(
        !ipam.hold_back(held.zone.get(), now),
        "a generation holds it"
    );
    assert_eq!(ipam.set_apart(), 1);
    let given: Vec<_> = (0..6).map(|_| ipam.allocate(now).unwrap()).collect();
    assert!(given.iter().all(|g| g.zone.get() != 1));
    let later = now + SWEEP_APART;
    let pass = ipam.apart_pass(later).unwrap();
    assert!(pass.generations().is_empty() && !pass.is_empty());
    assert_eq!(pass.zones().collect::<Vec<_>>(), [1]);
    // The kernel keeps it, then lets it go.
    assert_eq!(ipam.apart_ended(&BTreeSet::from([1]), later), 0);
    let last = later + SWEEP_APART;
    assert_eq!(ipam.apart_ended(&BTreeSet::new(), last), 1);
    assert!(!ipam.held_zones().any(|zone| zone.get() == 1));
}
