use super::*;

fn arm(every_secs: Option<f64>) -> Arm {
    Arm {
        load: Load::Commit,
        kept: Kept::Data,
        every_secs,
    }
}

fn sample(
    round: u32,
    arm: &Arm,
    per_second: f64,
    longest_us: f64,
    takes: &[Option<u16>],
) -> Sample {
    Sample {
        round,
        arm: arm.name(),
        guest: Loaded {
            requests: 1,
            per_second,
            p50_us: 100.0,
            p99_us: 200.0,
            p999_us: 300.0,
            longest_us,
            longest_at_ms: 1.0,
            flushes: 2,
            write_caches: vec!["write through".to_owned()],
        },
        takes: (takes.iter())
            .map(|refused| Taken {
                at_ms: 0.0,
                took_ms: 4.0,
                refused: *refused,
            })
            .collect(),
        late: 1,
        versions: takes.len(),
        layers: 3,
        load_average: None,
    }
}

#[test]
fn a_rate_is_judged_against_the_same_round() {
    let (base, every) = (arm(None), arm(Some(1.0)));
    let mut samples = Vec::new();
    // The host gets faster from round to round, and the versions cost a tenth in each.
    for (round, rate) in [(0, 100.0), (1, 200.0), (2, 400.0)] {
        samples.push(sample(round, &every, rate * 0.9, 9_000.0, &[None, None]));
        samples.push(sample(round, &base, rate, 1_000.0, &[]));
    }
    let report = judge(&[base, every], samples);
    assert!(report.unsound.is_empty(), "{:?}", report.unsound);
    let cell = &report.cells[1];
    assert!((cell.rate_ratio.unwrap() - 0.9).abs() < 1e-9);
    assert_eq!(cell.per_second, Some(180.0));
    assert_eq!(
        (cell.takes, cell.refused, cell.late, cell.flushes),
        (6, 0, 3, 6)
    );
    assert_eq!(cell.longest_us.unwrap().p50, 9_000.0);
    assert_eq!(report.cells[0].rate_ratio, None);
    let mut metrics = Metrics::default();
    report.figures(&mut metrics);
    assert_eq!(
        metrics.get("commit/data/every-1s/take-max").unwrap().value,
        4.0
    );
    assert!(metrics.get("commit/data/no-takes/take-max").is_none());
}

#[test]
fn a_busy_host_and_a_refused_take_make_a_run_unsound() {
    let (base, every) = (arm(None), arm(Some(1.0)));
    let samples = vec![
        sample(0, &base, 100.0, 7_500.0, &[]),
        sample(0, &every, 90.0, 9_000.0, &[None, Some(503)]),
    ];
    let report = judge(&[base, every], samples);
    assert_eq!(report.unsound.len(), 2, "{:?}", report.unsound);
    assert!(report.unsound[0].contains("the host was busy"));
    assert!(report.unsound[0].contains("7.5 ms"));
    assert!(report.unsound[1].contains("1 takes of commit/data/every-1s"));
    assert!(report.text().contains("9000 to 9000"));
}

#[test]
fn the_guard_has_no_takes_and_each_disk_a_base() {
    let args = Args {
        loads: vec![Load::Commit],
        disks: vec![Kept::None, Kept::Root],
        every_secs: vec![10.0, 1.0],
        rounds: 1,
        seconds: 1,
        file_mib: 1,
        keep_last: 5,
    };
    let names: Vec<String> = arms(&args).iter().map(Arm::name).collect();
    assert_eq!(
        names,
        [
            "commit/none/no-takes",
            "commit/root/no-takes",
            "commit/root/every-10s",
            "commit/root/every-1s"
        ]
    );
    assert_eq!(arms(&args)[1].file(), "/var/tmp/load");
    assert_eq!(arm(None).file(), "/work/load");
}
