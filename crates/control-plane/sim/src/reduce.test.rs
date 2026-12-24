use super::*;
use crate::event::Fault;
use crate::workload::{Batch, Workload};

/// A defect that needs a node of three, two creates and one lost reply, planted over the real
/// run: it is there at the first moment that all of them are.
fn planted(config: &SimConfig, kind: Option<ViolationKind>) -> Result<Option<Found>> {
    assert!(kind.is_none_or(|kind| kind == ViolationKind::Orphan));
    let mut sim = Simulation::new(config.clone())?;
    while sim.step()? {
        let is_there = sim.stats.arrivals >= 2
            && sim.stats.lost_replies >= 1
            && sim.nodes.len() >= 3
            && sim.begun.iter().any(|begun| begun.fault == Fault::Crash);
        if is_there {
            return Ok(Some(Found {
                kind: ViolationKind::Orphan,
                detail: "planted".to_owned(),
                after: Duration::from_millis(sim.clock.now().since(sim.start)),
                faults: sim.begun.clone(),
            }));
        }
    }
    Ok(None)
}

fn arrivals_of(config: &SimConfig) -> u64 {
    crate::run(config.clone()).unwrap().stats.arrivals
}

#[test]
fn what_a_violation_does_not_need_goes_and_a_second_reduction_finds_nothing() {
    let config = SimConfig {
        load: Duration::from_secs(30),
        settle: Duration::from_secs(5),
        rate_per_sec: 2,
        ..SimConfig::of(Workload::Node, 3)
    };
    let reduced = reduce(&config, planted).unwrap().expect("it is planted");
    let left = &reduced.config;
    assert_eq!((left.nodes, left.replicas, left.tenants.len()), (3, 1, 1));
    // One lost reply in fifty: some creates are needed until one of them loses it.
    let (creates, before) = (arrivals_of(left), arrivals_of(&config));
    assert!(creates * 3 <= before, "{creates} creates of {before}");
    assert_eq!(left.scripted.len(), 1, "{:?}", left.scripted);
    assert_eq!(left.scripted[0].fault, Fault::Crash);
    let losses = left.faults;
    assert!(losses.lost_reply_ppm > 0, "the reply must be lost");
    assert_eq!(
        (losses.lost_request_ppm, losses.silent),
        (0, Episodes::NONE)
    );
    assert_eq!(
        left.settle, config.settle,
        "the time to settle is never cut"
    );

    let again = reduce(left, planted).unwrap().expect("it is still there");
    assert_eq!(again.config, *left);
}

#[test]
fn a_run_that_breaks_nothing_is_not_reduced() {
    let config = SimConfig {
        load: Duration::from_secs(2),
        settle: Duration::from_secs(40),
        nodes: 2,
        ..SimConfig::of(Workload::Scheduling, 1)
    };
    let mut runs = 0;
    let reduced = reduce(&config, |config, kind| {
        runs += 1;
        first_violation(config, kind)
    });
    assert_eq!((reduced.unwrap(), runs), (None, 1));
}

/// Of every workload: a cut answers runs that are smaller and can be set up, or none.
#[test]
fn every_cut_leaves_a_run_that_is_smaller_and_whole() {
    for workload in Workload::ALL {
        let mut config = SimConfig::of(workload, 1);
        config.scripted = (0..3)
            .map(|target| Scripted {
                at: Duration::from_secs(1 + target as u64),
                fault: Fault::Silent,
                target,
                length: Duration::from_secs(1),
            })
            .collect();
        config.batches = vec![Batch {
            at: Duration::ZERO,
            tenant: config.tenants.len() - 1,
            creates: 3,
            every: Duration::from_millis(1),
        }];
        let of = Reduced {
            found: Found {
                kind: ViolationKind::Quota,
                detail: String::new(),
                after: Duration::from_secs(2),
                faults: config.scripted.clone(),
            },
            config,
            runs: 0,
        };
        for (i, cut) in CUTS.into_iter().enumerate() {
            for run in cut(&of) {
                assert_ne!(run, of.config, "{workload}: cut {i} takes nothing");
                run.check()
                    .unwrap_or_else(|e| panic!("{workload}: cut {i}: {e}"));
            }
        }
    }
}

#[test]
fn a_run_survives_its_file_and_a_word_nobody_knows_is_refused() {
    for workload in Workload::ALL {
        let mut config = SimConfig::of(workload, 9);
        config.scripted = vec![Scripted {
            at: Duration::from_millis(1_500),
            fault: Fault::NodeFails(crate::node::NodeFailure::Refuses),
            target: 0,
            length: Duration::from_secs(3),
        }];
        let text = serde_json::to_string(&config).unwrap();
        assert_eq!(serde_json::from_str::<SimConfig>(&text).unwrap(), config);
        let misspelled = text.replacen("\"nodes\"", "\"node\"", 1);
        assert!(serde_json::from_str::<SimConfig>(&misspelled).is_err());
    }
}

#[test]
fn a_name_in_a_line_is_a_whole_word() {
    assert!(names_it("event Beat { node: 1, incarnation", "node: 1"));
    assert!(!names_it("event Beat { node: 12, incarnation", "node: 1"));
    assert!(names_it("node: 12, node: 1", "node: 1"));
}

/// The reader gets the lines about the sandbox that the text names, and every fault.
#[test]
fn a_trace_keeps_what_the_violation_names() {
    let config = SimConfig {
        load: Duration::from_secs(3),
        settle: Duration::from_secs(40),
        ..SimConfig::of(Workload::Node, 3)
    };
    let mut sim = Simulation::new(config.clone()).unwrap();
    while sim.lives.is_empty() {
        assert!(sim.step().unwrap());
    }
    let sandbox = sim.lives.keys().next().unwrap().to_string();
    let named = names_in(&sim, &format!("{sandbox} ran twice"));
    // The sandbox, its create, its node by its name and by its place.
    assert_eq!(named.len(), 4, "{named:?}");
    assert!(names_in(&sim, "nothing of the run").is_empty());

    let whole = Reduced {
        found: Found {
            kind: ViolationKind::Quota,
            detail: "no name".to_owned(),
            after: config.load,
            faults: Vec::new(),
        },
        config,
        runs: 1,
    };
    let mut of_one = whole.clone();
    of_one.found.detail = format!("{sandbox} ran twice");
    let (all, some) = (trace(&whole).unwrap(), trace(&of_one).unwrap());
    assert!(
        some.len() * 2 < all.len(),
        "{} of {}",
        some.len(),
        all.len()
    );
    assert!(some.iter().any(|line| line.contains(&sandbox)));
}
