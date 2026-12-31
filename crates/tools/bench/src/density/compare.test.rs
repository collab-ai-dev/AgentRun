use super::*;
use crate::density::place::Played;

fn args() -> CompareArgs {
    CompareArgs {
        base: PathBuf::new(),
        full: Vec::new(),
        head_secs: 0.0,
        ramp_secs: 0.0,
        base_first_window: 1,
        full_first_window: 1,
        others: Vec::new(),
        series: None,
        bins: 20,
        resamples: 200,
        seed: 1,
        limit_percent: 10.0,
        output: None,
    }
}

fn row(step: usize, kind: &str, at_secs: f64, guest_us: u64) -> Row {
    Row {
        window: 1,
        template: "17".to_owned(),
        recording: "a".to_owned(),
        step: step.to_string(),
        kind: kind.to_owned(),
        at_secs,
        took_us: guest_us + 2_000,
        guest_us: Some(guest_us),
        failed: false,
    }
}

/// A hundred calls over ten minutes, of 10 to 109 ms.
fn recorded() -> Table {
    Table {
        rows: (0..100)
            .map(|step| {
                row(
                    step,
                    "look",
                    step as f64 * 6.0,
                    (10_000 + 1_000 * step) as u64,
                )
            })
            .collect(),
        ..Table::default()
    }
}

fn times(table: &Table, factor: f64) -> Table {
    let mut slower = table.clone();
    for row in &mut slower.rows {
        row.guest_us = row.guest_us.map(|us| (us as f64 * factor) as u64);
    }
    slower
}

fn change(comparison: &Comparison, group: &str, quantile: f64) -> Change {
    (comparison.changes.iter())
        .find(|change| {
            change.group == group && change.clock == Clock::Guest && change.quantile == quantile
        })
        .unwrap()
        .clone()
}

#[test]
fn two_equal_runs_changed_nothing_and_held() {
    let base = recorded();
    for change in compared(&base, &base, &[], &args()).changes {
        assert_eq!(change.change_percent, 0.0);
    }
    // Calls that all take the same: whatever minutes are drawn, nothing changes.
    let steady = Table {
        rows: (0..100)
            .map(|step| row(step, "look", step as f64 * 6.0, 10_000))
            .collect(),
        ..Table::default()
    };
    let same = compared(&steady, &steady, &[], &args());
    let change = change(&same, OFFLINE, 0.5);
    assert_eq!(change.interval_percent, [0.0, 0.0]);
    assert_eq!(change.verdict, Verdict::Held);
    assert_eq!(same.exit_code(), EXIT_PASSED);
}

#[test]
fn a_run_that_is_a_fifth_slower_exceeds_the_limit() {
    let base = Table {
        rows: (0..100)
            .map(|step| row(step, "look", step as f64 * 6.0, 10_000))
            .collect(),
        ..Table::default()
    };
    let comparison = compared(&base, &times(&base, 1.2), &[], &args());
    for quantile in QUANTILES {
        let change = change(&comparison, OFFLINE, quantile);
        assert!((change.change_percent - 20.0).abs() < 0.1, "{change:?}");
        assert_eq!(change.verdict, Verdict::Exceeded);
    }
    assert_eq!(comparison.exit_code(), EXIT_CHECK_FAILED);
    assert_eq!(comparison.groups[0].step_ratio_p50, Some(1.2));
}

#[test]
fn a_call_weighs_the_same_however_often_it_was_played() {
    let base = recorded();
    let mut often = base.clone();
    for play in 1..10 {
        let mut again = base.rows[99].clone();
        again.at_secs += f64::from(play);
        often.rows.push(again);
    }
    let once = compared(&base, &base, &[], &args());
    let many = compared(&base, &often, &[], &args());
    for quantile in QUANTILES {
        assert_eq!(
            change(&once, OFFLINE, quantile).full_us,
            change(&many, OFFLINE, quantile).full_us
        );
    }
}

#[test]
fn a_call_beside_a_foreign_program_is_left_out() {
    let mut table = recorded();
    table.began_unix_ms = 1_000_000;
    // The program was seen 60 s into the run, and stands for the ten seconds after it.
    let others = foreign("unix_ms\twhat\twho\n1060000\tbuild\t/usr/bin/rustc\n");
    table.cut(1, 0.0, 0.0, &others);
    let left: Vec<f64> = (table.rows.iter())
        .map(|row| row.at_secs)
        .filter(|at| (50.0..80.0).contains(at))
        .collect();
    assert_eq!(left, [54.0, 72.0, 78.0]);
}

#[test]
fn the_start_of_a_run_and_of_its_windows_is_left_out() {
    let mut table = recorded();
    for row in &mut table.rows[50..] {
        row.window = 2;
    }
    let whole = table.clone();
    table.cut(1, 10.0, 60.0, &BTreeSet::new());
    let at: Vec<f64> = table.rows.iter().map(|row| row.at_secs).collect();
    assert_eq!((at[0], at.len()), (60.0, 100 - 10 - 2));
    assert!(!at.contains(&300.0) && !at.contains(&306.0) && at.contains(&312.0));
    let mut second = whole;
    second.cut(2, 0.0, 0.0, &BTreeSet::new());
    assert_eq!(second.rows.len(), 50);
}

#[test]
fn what_asks_the_network_moves_no_verdict() {
    let mut base = recorded();
    let mut full = base.clone();
    for step in 100..120 {
        base.rows
            .push(row(step, NETWORK, step as f64 * 6.0, 50_000));
        full.rows
            .push(row(step, NETWORK, step as f64 * 6.0, 5_000_000));
    }
    let comparison = compared(&base, &full, &[], &args());
    assert_eq!(change(&comparison, OFFLINE, 0.99).change_percent, 0.0);
    assert!(change(&comparison, NETWORK, 0.5).change_percent > 9_000.0);
}

#[test]
fn a_run_that_fails_its_calls_is_not_judged() {
    let base = recorded();
    let mut full = base.clone();
    full.rows[0].failed = true;
    full.rows[1].failed = true;
    let comparison = compared(&base, &full, &[], &args());
    assert!(comparison.not_judged.is_some());
    assert_eq!(comparison.exit_code(), EXIT_UNDECIDED);
    let offline = &comparison.groups[0];
    assert_eq!((offline.failed_full, offline.keys_of_base_alone), (2, 2));
}

#[test]
fn the_mix_is_compared_kind_by_kind_and_not_judged() {
    let mut base = Table::default();
    for step in 0..40 {
        for (kind, us) in [("look", 11_000), ("walk", 900_000)] {
            let mut call = row(0, kind, f64::from(step), us);
            call.template = "-".to_owned();
            call.recording = kind.to_owned();
            base.rows.push(call);
        }
    }
    let mut full = base.clone();
    for row in full.rows.iter_mut().filter(|row| row.kind == "walk") {
        row.guest_us = Some(1_350_000);
    }
    let comparison = compared(&base, &full, &[], &args());
    let changed: Vec<(&str, f64)> = (comparison.kinds.iter())
        .map(|row| (row.kind.as_str(), row.p50.change_percent))
        .collect();
    assert_eq!(changed, [("look", 0.0), ("walk", 50.0)]);
    assert_eq!(comparison.exit_code(), EXIT_PASSED);
}

#[test]
fn a_band_is_the_middle_of_what_its_calls_grew_to() {
    let base = Table {
        rows: vec![row(0, "look", 0.0, 10_000)],
        ..Table::default()
    };
    let full = Table {
        rows: (0..800)
            .map(|call| {
                let at = f64::from(call);
                row(0, "look", at, if call < 400 { 10_000 } else { 15_000 })
            })
            .collect(),
        ..Table::default()
    };
    let samples: Vec<Value> = (1..=80)
        .map(|n| {
            let busy = if n <= 40 { 30.0 } else { 90.0 };
            serde_json::json!({"at_secs": n * 10, "cpu": {"busy": busy}})
        })
        .collect();
    let bands = compared(&base, &full, &samples, &args()).bands;
    let read: Vec<(u32, f64)> = (bands.iter())
        .map(|band| (band.busy_cpus_from, band.ratio_p50))
        .collect();
    assert_eq!(read, [(20, 1.0), (80, 1.5)]);
}

#[test]
fn a_table_is_read_as_it_was_written() {
    let played = Played {
        window: 2,
        place: 7,
        template: "17".to_owned(),
        recording: "set/task\tone".to_owned(),
        step: 3,
        kind: "test".to_owned(),
        at_secs: 12.5,
        took_us: 9_000,
        guest_us: Some(7_000),
        exit: Some(1),
        failure: None,
    };
    let silent = Played {
        guest_us: None,
        exit: None,
        failure: Some("no answer".to_owned()),
        ..played.clone()
    };
    let text = format!(
        "{}{}\n{}\n",
        heading("d1", 1_798_000_000_000),
        played.line(),
        silent.line()
    );
    let table = parse(&text).unwrap();
    assert_eq!(
        (table.commands.as_str(), table.began_unix_ms),
        ("d1", 1_798_000_000_000)
    );
    assert_eq!(table.rows[0].recording, "set/task one");
    assert_eq!(table.rows[0].guest_us, Some(7_000));
    // A command that exits with a status is one that ran.
    assert!(!table.rows[0].failed);
    assert!(table.rows[1].failed);
    for bad in [
        "",
        "# commands=a\nother\tcolumns\n",
        &text.replace("9000", "x"),
    ] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn runs_without_a_call_in_common_and_of_other_commands_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, commands: &str, step: usize| {
        let played = Played {
            window: 1,
            place: 0,
            template: "17".to_owned(),
            recording: "a".to_owned(),
            step,
            kind: "look".to_owned(),
            at_secs: 1.0,
            took_us: 2,
            guest_us: Some(1),
            exit: Some(0),
            failure: None,
        };
        let path = dir.path().join(name);
        std::fs::write(
            &path,
            format!("{}{}\n", heading(commands, 0), played.line()),
        )
        .unwrap();
        path
    };
    let mut args = args();
    args.base = write("base", "d1", 0);
    args.full = vec![write("same", "d1", 0)];
    assert!(compare(&args).is_ok());
    for (name, commands, step) in [("apart", "d1", 1), ("other", "d2", 0)] {
        args.full = vec![write(name, commands, step)];
        assert!(compare(&args).is_err(), "{name}");
    }
}

#[test]
fn the_samples_are_read_from_a_report_and_from_the_log_of_a_run_that_left_none() {
    let sample = serde_json::json!({"at_secs": 5.0, "cpu": {"busy": 3.0}});
    let report = serde_json::json!({"bench": "density", "samples": [sample]});
    let from_report = samples(&format!("{report:#}")).unwrap();
    let event = serde_json::json!({"event": "sample", "sample": sample});
    let log = format!("{{\"event\":\"settings\"}}\n{event}\n{{\"event\":\"sam");
    let read = samples(&log).unwrap();
    assert_eq!(from_report, read);
    assert_eq!(busy_series(&read), [(5.0, 3.0)]);
    assert!(samples("{}").is_err());
}
