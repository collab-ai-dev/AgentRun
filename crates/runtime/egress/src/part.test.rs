use std::collections::HashSet;
use std::sync::Arc;

use super::*;
use crate::ports::MAX_PORTS;

/// The names of a host, and one of them held.
#[derive(Clone, Default)]
struct Names(Arc<Mutex<HashSet<(bool, usize)>>>);

struct Name(Names, (bool, usize));

impl Drop for Name {
    fn drop(&mut self) {
        self.0.0.lock().remove(&self.1);
    }
}

impl Claims for Names {
    type Claim = Name;

    fn claim(&self, v6: bool, number: usize) -> io::Result<Option<Name>> {
        let block = (v6, number);
        let free = self.0.lock().insert(block);
        Ok(free.then(|| Name(self.clone(), block)))
    }
}

/// Takes up to `most` ports of IPv4 and answers how many it got.
fn take(part: &Part<Names>, most: usize) -> usize {
    let now = Instant::now();
    let got = (0..most).take_while(|_| part.take(false, now).unwrap());
    got.count()
}

/// However many workers a host has and whatever they take, a quarter of its ports is left, and
/// the first ones leave those that come later some.
#[test]
fn workers_at_their_bound_leave_the_host_a_quarter_of_its_ports() {
    let host = Names::default();
    let worker = |n: usize| Part::new(host.clone(), DEFAULT_RANGE, n * 7_919);
    let greedy: Vec<_> = (0..4).map(worker).collect();
    let taken: Vec<_> = greedy.iter().map(|part| take(part, MAX_PORTS)).collect();
    assert_eq!(taken[0], MAX_PORTS, "one alone has all it may lease");
    assert!(taken[3] >= FEW * BLOCK, "{taken:?}");
    let later: Vec<_> = (4..10).map(worker).collect();
    let few: Vec<_> = later.iter().map(|part| take(part, MAX_PORTS)).collect();
    assert_eq!(few, [FEW * BLOCK; 6]);
    let more: Vec<_> = (10..100).map(worker).collect();
    let rest: usize = more.iter().map(|part| take(part, MAX_PORTS)).sum();
    let all = taken.iter().sum::<usize>() + few.iter().sum::<usize>() + rest;
    assert!(all <= DEFAULT_RANGE / 4 * 3, "{all}");
    assert!(all > DEFAULT_RANGE / 4 * 3 - BLOCK, "{all}");
    // The other family has its own.
    assert!(more[89].take(true, Instant::now()).unwrap());
}

#[test]
fn a_block_goes_back_once_nobody_needs_it() {
    let host = Names::default();
    let part = Part::new(host.clone(), DEFAULT_RANGE, 0);
    assert_eq!(take(&part, 2 * BLOCK + 1), 2 * BLOCK + 1);
    assert_eq!(part.held(false), (2 * BLOCK + 1, 3));
    // One spare block stays: ports come and go at its edge.
    for _ in 0..BLOCK {
        part.give_back(false);
    }
    assert_eq!(part.held(false), (BLOCK + 1, 3));
    part.give_back(false);
    assert_eq!(part.held(false), (BLOCK, 2));
    for _ in 0..BLOCK {
        part.give_back(false);
    }
    assert_eq!(part.held(false), (0, 0));
    assert!(host.0.lock().is_empty());
}

/// A worker that found nothing does not go through all the blocks for each datagram.
#[test]
fn a_worker_that_found_no_block_looks_again_after_a_while() {
    let host = Names::default();
    let first = Part::new(host.clone(), 4 * BLOCK, 0);
    let second = Part::new(host, 4 * BLOCK, 0);
    let now = Instant::now();
    assert_eq!(take(&first, 4 * BLOCK), 3 * BLOCK);
    assert!(!second.take(false, now).unwrap());
    drop(first);
    assert!(!second.take(false, now + AGAIN_AFTER / 2).unwrap());
    assert!(second.take(false, now + AGAIN_AFTER).unwrap());
}

#[test]
fn a_range_is_read_as_the_kernel_writes_it() {
    assert_eq!(ports_of("32768\t60999\n"), Some(DEFAULT_RANGE));
    assert_eq!(ports_of("1024 1024"), Some(1));
    for other in ["", "32768", "60999 32768", "a b"] {
        assert_eq!(ports_of(other), None, "{other}");
    }
}

/// Two holds of one host never have the same block, and it is free again with its socket.
// Needs Linux: only it has abstract names.
#[cfg(target_os = "linux")]
#[test]
fn a_block_of_the_host_has_one_owner() {
    // Past every block that a worker of this host may claim.
    let number = 1_000_000 + usize::try_from(std::process::id()).unwrap();
    let held = HostClaims.claim(true, number).unwrap();
    assert!(held.is_some());
    assert!(HostClaims.claim(true, number).unwrap().is_none());
    assert!(HostClaims.claim(false, number).unwrap().is_some());
    drop(held);
    assert!(HostClaims.claim(true, number).unwrap().is_some());
}
