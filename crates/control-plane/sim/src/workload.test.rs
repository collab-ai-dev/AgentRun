use super::*;

#[test]
fn every_workload_has_its_name_and_valid_defaults() {
    for workload in Workload::ALL {
        let parsed: Workload = workload.name().parse().unwrap();
        assert_eq!(parsed, workload);
        assert_eq!(workload.to_string(), workload.name());
        let config = SimConfig::of(workload, 3);
        assert_eq!(config.seed, 3);
        assert_eq!(config.workload, workload);
        config.check().unwrap();
    }
    assert_eq!("deadline".parse::<Workload>().unwrap(), Workload::Deadline);
    assert!("nope".parse::<Workload>().is_err());
}

#[test]
fn each_workload_meets_its_faults() {
    let f = |w| SimConfig::of(w, 1).faults;
    assert!(f(Workload::Deadline).silent.enabled());
    assert!(f(Workload::Node).crash.enabled() && f(Workload::Node).lost_reply_ppm > 0);
    assert!(
        f(Workload::Quota).derived_outage.enabled() && f(Workload::Quota).replica_crash.enabled()
    );
    assert!(f(Workload::Store).store_error_ppm > 0 && f(Workload::Store).admin_crash.enabled());
    assert!(
        SimConfig::of(Workload::Store, 1).admins >= 2,
        "two admin workers compete for the tenure"
    );
    assert!(
        SimConfig::of(Workload::Warm, 1)
            .tenants
            .iter()
            .any(|t| t.warm_count > 0)
    );
    let scheduling = SimConfig::of(Workload::Scheduling, 1);
    assert!(scheduling.tenants.iter().any(|t| t.weight > 1));
    assert!(
        SimConfig::of(Workload::Quota, 1)
            .tenants
            .iter()
            .all(|t| t.quota.is_some())
    );
}

#[test]
fn a_configuration_outside_its_bounds_is_refused() {
    let base = SimConfig::of(Workload::Scheduling, 1);
    let refused = |f: &dyn Fn(&mut SimConfig)| {
        let mut c = base.clone();
        f(&mut c);
        c.check().is_err()
    };
    assert!(refused(&|c| c.nodes = 0));
    assert!(refused(&|c| c.replicas = 0));
    assert!(refused(&|c| c.admins = 0));
    assert!(refused(&|c| c.tenants.clear()));
    assert!(refused(&|c| c
        .tenants
        .iter_mut()
        .for_each(|t| t.arrivals = 0)));
    assert!(refused(&|c| c.tenants[0].weight = 0));
    assert!(refused(&|c| c.create_timeout_ms = 10));
    assert!(refused(&|c| c.ttl_secs = 0));
    assert!(refused(&|c| c.load = Duration::ZERO));
    assert!(refused(&|c| c.scripted.push(Scripted {
        at: Duration::from_secs(1),
        fault: Fault::Crash,
        target: 99,
        length: Duration::from_secs(1),
    })));
    assert!(refused(&|c| c.scripted.push(Scripted {
        at: Duration::from_secs(600),
        fault: Fault::Crash,
        target: 0,
        length: Duration::from_secs(1),
    })));
}

#[test]
fn a_scripted_fault_names_the_actor_it_hits() {
    let s = |fault, target| Scripted {
        at: Duration::ZERO,
        fault,
        target,
        length: Duration::ZERO,
    };
    assert_eq!(s(Fault::Silent, 2).actor(), Some(crate::SimActor::Node(2)));
    assert_eq!(
        s(Fault::ReplicaCrash, 1).actor(),
        Some(crate::SimActor::Replica(1))
    );
    assert_eq!(
        s(Fault::AdminCrash, 0).actor(),
        Some(crate::SimActor::Admin(0))
    );
    assert_eq!(s(Fault::StoreOutage, 0).actor(), None);
}

#[test]
fn episodes_are_off_unless_they_have_a_period() {
    assert!(!Episodes::NONE.enabled());
    assert!(Episodes::new(Duration::from_secs(1), Duration::ZERO, Duration::ZERO).enabled());
}

#[test]
fn creates_arrive_at_the_rate_asked_for() {
    let start = UnixMs(1_000);
    for (rate, secs) in [(300u64, 200u64), (5_000, 60), (3, 20_000)] {
        let mut arrivals = Arrivals::new(rate, start, SimRng::new(rate));
        let end = start.plus(secs * 1_000);
        let mut last = start;
        let mut came = 0u64;
        loop {
            let at = arrivals.next_at();
            assert!(at >= last);
            last = at;
            if at >= end {
                break;
            }
            came += 1;
        }
        let expected = rate * secs;
        let deviation = (expected as f64).sqrt();
        assert!(
            (came as f64 - expected as f64).abs() <= 3.0 * deviation,
            "{rate}/s for {secs} s brought {came}, not {expected}"
        );
    }
}
