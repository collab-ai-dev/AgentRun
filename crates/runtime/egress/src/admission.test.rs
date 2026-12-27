use std::sync::Arc;

use agentrun_node_channel::net::v1 as wire;

use super::*;
use crate::judge::{Denials, Policy};

pub(crate) fn listener(address: [u8; 4], port: u32) -> wire::Listener {
    wire::Listener {
        address: address.to_vec(),
        port,
    }
}

/// The places of a sandbox of at most `max` flows in a worker with room for them.
pub(crate) fn places(max: u32) -> Arc<FlowBudget> {
    WorkerBudget::new(2 * max.max(1), 1).sandbox(max)
}

pub(crate) fn admit(mark: u32) -> wire::Admit {
    wire::Admit {
        identity: Some(wire::AdmissionIdentity {
            network_epoch: "e1".into(),
            sandbox_id: "sbx".into(),
            generation: 3,
            admission: 4,
            mark,
            policy_digest: String::new(),
        }),
        jail: None,
        interface: "tap0".into(),
        listeners: vec![listener([10, 240, 0, 1], 15_001)],
        forwards: vec![wire::Forward {
            guest: Some(listener([169, 254, 0, 21], 2_049)),
            host: Some(listener([127, 0, 0, 1], 40_000)),
        }],
        exports: None,
        counters: Some(wire::LinkCounters {
            rx_bytes: 100,
            rx_packets: 2,
            tx_bytes: 50,
            tx_packets: 1,
        }),
    }
}

fn judge() -> Judge {
    Judge {
        denials: Arc::new(Denials::of_lists("", "").unwrap()),
        policy: Arc::new(Policy::allow_all()),
    }
}

#[test]
fn an_admit_becomes_an_admission() {
    let admission = Admission::from_admit(&admit(7), judge(), places(2), 1_000).unwrap();
    assert_eq!(
        admission.key(),
        AdmissionKey {
            epoch: "e1".into(),
            mark: 7
        }
    );
    assert_eq!(admission.execution().generation, 3);
    assert!(admission.is_listener("10.240.0.1:15001".parse().unwrap()));
    let forward = admission
        .forward_of("169.254.0.21:2049".parse().unwrap())
        .unwrap();
    assert_eq!(forward.host, "127.0.0.1:40000".parse().unwrap());
    assert_eq!(admission.baseline.unwrap().since_ms, 1_000);
}

#[test]
fn malformed_admits_are_refused() {
    let mut no_identity = admit(1);
    no_identity.identity = None;
    assert_eq!(
        Admission::from_admit(&no_identity, judge(), places(1), 0).unwrap_err(),
        AdmitRefusal::Identity
    );
    let mut bad = admit(1);
    bad.listeners.push(wire::Listener {
        address: vec![1, 2, 3],
        port: 1,
    });
    assert_eq!(
        Admission::from_admit(&bad, judge(), places(1), 0).unwrap_err(),
        AdmitRefusal::Address
    );
    let mut many = admit(1);
    many.forwards = (0..17).map(|_| many.forwards[0].clone()).collect();
    assert_eq!(
        Admission::from_admit(&many, judge(), places(1), 0).unwrap_err(),
        AdmitRefusal::Forwards
    );
}

#[test]
fn usage_counts_from_the_baseline_and_a_lower_counter_counts_zero() {
    let baseline = Baseline {
        counters: Counters {
            rx_bytes: 100,
            rx_packets: 2,
            tx_bytes: 50,
            tx_packets: 1,
        },
        since_ms: 5,
    };
    let traffic = baseline.traffic(&Counters {
        rx_bytes: 160,
        rx_packets: 3,
        tx_bytes: 40,
        tx_packets: 4,
    });
    assert_eq!(
        traffic.from_guest_bytes, 60,
        "what the TAP received is what the guest sent"
    );
    assert_eq!(traffic.from_guest_packets, 1);
    assert_eq!(traffic.to_guest_bytes, 0);
    assert_eq!(traffic.to_guest_packets, 3);
    assert_eq!(traffic.since_ms, 5);
}

#[test]
fn the_flow_budget_refuses_past_its_bound() {
    let budget = WorkerBudget::new(100, 1).sandbox(2);
    let a = budget.take().unwrap();
    let _b = budget.take().unwrap();
    assert_eq!(budget.take().unwrap_err(), FlowRefusal::SandboxFlows);
    drop(a);
    assert_eq!(budget.open(), 1);
    assert!(budget.take().is_ok());
}

/// The flows `budget` takes until it is refused, at most `most`.
fn fill(budget: &Arc<FlowBudget>, most: usize) -> Vec<FlowPermit> {
    std::iter::from_fn(|| budget.take().ok())
        .take(most)
        .collect()
}

#[test]
fn greedy_sandboxes_leave_every_other_its_part() {
    let worker = WorkerBudget::new(2_048, 50);
    let budgets: Vec<_> = (0..50).map(|_| worker.sandbox(512)).collect();
    let mut held: Vec<_> = budgets[..3].iter().map(|b| fill(b, 10_000)).collect();
    // Three parts of 20 and the common places, 1,048.
    assert_eq!(held.iter().map(Vec::len).sum::<usize>(), 1_108);
    assert_eq!(budgets[2].take().unwrap_err(), FlowRefusal::WorkerFlows);
    for budget in &budgets[3..] {
        let part = fill(budget, 10_000);
        assert_eq!(part.len(), 20);
        held.push(part);
    }
    assert_eq!(held.iter().map(Vec::len).sum::<usize>(), 2_048);
    drop(held);
    assert_eq!(fill(&budgets[7], 10_000).len(), 512);
}

#[test]
fn a_sandbox_admitted_while_an_earlier_one_ends_gets_its_part_after_it() {
    let worker = WorkerBudget::new(8, 1);
    let old = worker.sandbox(8);
    let mut ending = fill(&old, 8);
    drop(old);
    let new = worker.sandbox(8);
    assert_eq!(new.take().unwrap_err(), FlowRefusal::WorkerFlows);
    // One common place came free, then the old budget is gone with its part.
    ending.truncate(7);
    let first = new.take().unwrap();
    drop(ending);
    let more = fill(&new, 8);
    assert_eq!(more.len(), 7);
    assert_eq!(new.take().unwrap_err(), FlowRefusal::SandboxFlows);
    drop((first, more));
    assert_eq!(fill(&new, 100).len(), 8);
}

#[test]
fn places_taken_and_given_back_at_once_never_pass_the_total() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let worker = WorkerBudget::new(64, 4);
    let budgets: Vec<_> = (0..4).map(|_| worker.sandbox(40)).collect();
    let live = AtomicU32::new(0);
    std::thread::scope(|scope| {
        for thread in 0..8 {
            let (budget, live) = (&budgets[thread % 4], &live);
            scope.spawn(move || {
                for round in 0..5_000 {
                    let held = fill(budget, 1 + (round + thread) % 13);
                    let now = live.fetch_add(held.len() as u32, Ordering::SeqCst);
                    assert!(now + held.len() as u32 <= 64);
                    live.fetch_sub(held.len() as u32, Ordering::SeqCst);
                }
            });
        }
    });
    assert!(budgets.iter().all(|budget| budget.open() == 0));
    // Nothing leaked: one sandbox takes its part of 8 and the common 32.
    assert_eq!(fill(&budgets[0], 100).len(), 40);
}
