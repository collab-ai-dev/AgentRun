use clap::Parser as _;

use super::*;

fn args(extra: &[&str]) -> LevelArgs {
    let mut argv = vec!["agentrun-bench", "--token", "t"];
    argv.extend_from_slice(extra);
    LevelArgs::try_parse_from(argv).unwrap()
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn a_create_another_way_served_fails_the_level() {
    assert_eq!(served_way("snapshot", "snapshot"), Ok(()));
    let refused = served_way("template", "snapshot").unwrap_err();
    assert!(refused.contains("served from `template`"), "{refused}");
    assert!(served_way("", "warm").is_err(), "an unnamed way is no way");
}

#[test]
fn a_burst_s_window_runs_from_its_first_completion_to_its_last() {
    let figures = burst_figures(5, 2, &[ms(30), ms(10), ms(50), ms(20), ms(40)]);
    assert_eq!(figures.samples, 5);
    assert_eq!(figures.concurrency, 2);
    assert!((figures.window_ms - 40.0).abs() < 1e-9);
    assert!((figures.wall_ms - 50.0).abs() < 1e-9);
    // Four completions after the first, over 40 ms.
    assert!((figures.rate_per_sec.unwrap() - 100.0).abs() < 1e-9);
}

#[test]
fn a_burst_of_one_completion_has_no_rate() {
    assert_eq!(burst_figures(1, 1, &[ms(5)]).rate_per_sec, None);
    assert_eq!(burst_figures(2, 2, &[ms(5), ms(5)]).rate_per_sec, None);
    let empty = burst_figures(0, 1, &[]);
    assert_eq!((empty.window_ms, empty.wall_ms), (0.0, 0.0));
}

#[test]
fn supply_is_the_sandboxes_over_the_batches_time() {
    assert_eq!(supply_rate(40, &[ms(500), ms(500)]), Some(40.0));
    assert_eq!(supply_rate(0, &[ms(500)]), None);
    assert_eq!(supply_rate(20, &[]), None);
}

#[test]
fn density_is_the_memory_each_sandbox_gave_up() {
    assert_eq!(per_sandbox_bytes(16 << 30, 12 << 30, 16), 256 << 20);
    assert_eq!(
        per_sandbox_bytes(1 << 30, 2 << 30, 16),
        -(64 << 20),
        "memory given back reads negative"
    );
    assert_eq!(
        per_sandbox_bytes(100, 0, 0),
        100,
        "no sandbox counts as one"
    );
}

#[test]
fn the_density_figure_is_the_p50_of_its_batches() {
    assert_eq!(p50(&[30, 10, 20]), 20);
    assert_eq!(p50(&[10, 20]), 10);
    assert_eq!(p50(&[7]), 7);
    assert_eq!(p50(&[]), 0);
}

#[test]
fn a_snapshot_is_restored_by_its_artifact_or_as_the_startup() {
    let artifact = restore_source("acceptance", "art1-x");
    assert_eq!(artifact["kind"], "restore");
    assert_eq!(artifact["from"]["kind"], "snapshot");
    assert_eq!(artifact["from"]["snapshot"], "art1-x");
    assert_eq!(artifact["template"], "acceptance");
    let startup = restore_source("acceptance", "startup");
    assert_eq!(startup["from"], json!({"kind": "startup"}));
}

#[test]
fn the_snapshot_level_restores_the_startup_and_fanout_a_checkpoint_it_takes() {
    assert_eq!(snapshot_choice(&args(&["--level", "snapshot"])), STARTUP);
    assert_eq!(snapshot_choice(&args(&["--level", "fanout"])), TAKE);
    assert_eq!(
        snapshot_choice(&args(&["--level", "snapshot", "--from-snapshot", "take"])),
        TAKE
    );
    assert_eq!(
        snapshot_choice(&args(&["--level", "fanout", "--from-snapshot", "art1-x"])),
        "art1-x"
    );
}

#[test]
fn a_take_names_the_warm_profile_s_own_source() {
    let boot = take_source(&args(&["--level", "warm"]));
    assert_eq!(boot["kind"], "boot");
    assert_eq!(boot["vcpus"], 2);
    assert_eq!(boot["mem_mib"], 2048);
    let startup = take_source(&args(&["--level", "warm", "--warm-source", "startup"]));
    assert_eq!(startup["from"]["kind"], "startup");
}

#[test]
fn a_startup_warm_profile_names_no_restore_point() {
    let profile = warm_profile(&args(&["--level", "warm", "--warm-source", "startup"])).unwrap();
    let json = serde_json::to_value(&profile).unwrap();
    assert_eq!(json["source"]["kind"], "restore");
    assert!(json["source"].get("from").is_none());
    assert_eq!(json["count"], 4);
    assert_eq!(json["network"]["egress_mode"], "native");
}

#[test]
fn only_the_snapshot_and_template_levels_name_phases() {
    assert_eq!(named_phases(Level::Snapshot).len(), 5);
    assert_eq!(named_phases(Level::Template).len(), 2);
    assert!(named_phases(Level::Warm).is_empty());
    assert!(named_phases(Level::Supply).is_empty());
}

#[test]
fn a_named_phase_read_in_fewer_creates_than_measured_is_noted() {
    let mut read = BTreeMap::new();
    read.insert("vm_start", vec![ms(10), ms(12)]);
    read.insert("agent_ready", vec![ms(3)]);
    let (populations, notes) = phase_populations(&metrics::TEMPLATE_PHASES, &read, 2);
    assert_eq!(populations["vm_start"].p50_us, 10_000);
    assert_eq!(populations["agent_ready"].count, 1);
    assert_eq!(
        notes,
        ["the named phase agent_ready was read in 1 of 2 measured creates"]
    );
    let (populations, notes) = phase_populations(&metrics::TEMPLATE_PHASES, &BTreeMap::new(), 3);
    assert!(populations.is_empty());
    assert_eq!(notes.len(), 2);
}

#[test]
fn only_a_level_that_stocks_runs_beside_its_own_profile() {
    assert_eq!(own_profile(&args(&["--level", "warm"])), Some("levels"));
    assert_eq!(
        own_profile(&args(&["--level", "arrival", "--warm-profile", "scan"])),
        Some("scan")
    );
    assert_eq!(own_profile(&args(&["--level", "template"])), None);
    assert_eq!(own_profile(&args(&["--level", "density"])), None);
}

#[test]
fn an_arrival_rate_is_named_as_offered() {
    assert_eq!(rate_name(25.0), "25");
    assert_eq!(rate_name(2.5), "2.5");
}

#[test]
fn the_pool_attributions_are_the_reference_s_five() {
    let names: Vec<&str> = POOL_SERVED.iter().map(|served| served.as_str()).collect();
    assert_eq!(names, ["hit", "miss", "mixed", "unattributed", "unread"]);
}

#[test]
fn a_level_not_yet_ported_never_runs() {
    let refused = run(&args(&["--level", "data-plane-exec-rtt"]), None).unwrap_err();
    assert_eq!(refused.exit_code(), crate::levels::error::EXIT_USAGE);
    assert!(
        refused
            .to_string()
            .starts_with("not yet ported: --level data-plane-exec-rtt")
    );
}

/// A node that answers every create as `create` says, by its number from 0, and holds no warm
/// stock. It answers `together` creates at once, when all of them came: a run sends no more
/// creates after the first that failed. It serves as long as the test runs.
fn node_answering(together: usize, create: fn(usize) -> (u16, String)) -> String {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut creates = 0;
        let mut held = Vec::new();
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.unwrap());
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim().to_ascii_lowercase();
                if let Some(value) = line.strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                if line.is_empty() {
                    break;
                }
            }
            reader.read_exact(&mut vec![0; length]).unwrap();
            let is_create = request.starts_with("POST /v1/sandboxes ");
            let (status, body) = if is_create {
                creates += 1;
                create(creates - 1)
            } else if request.starts_with("GET /v1/warm-profiles") {
                (
                    200,
                    json!({"profiles": [], "next_cursor": null}).to_string(),
                )
            } else {
                (204, String::new())
            };
            let head = format!(
                "HTTP/1.1 {status} Answer\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            held.push((reader.into_inner(), head + &body));
            if is_create && held.len() < together {
                continue;
            }
            for (mut stream, answer) in held.drain(..) {
                stream.write_all(answer.as_bytes()).unwrap();
            }
        }
    });
    endpoint
}

fn refusal(code: &str) -> String {
    json!({"code": code, "message": "no", "request_id": "r-1"}).to_string()
}

#[test]
fn a_run_that_creates_failed_says_how_many_were_refused_and_how_many_failed() {
    let endpoint = node_answering(3, |n| match n {
        0 => (429, refusal("rate_limited")),
        1 => (503, refusal("overloaded")),
        _ => (500, refusal("internal")),
    });
    let report = run(
        &args(&[
            "--endpoint",
            &endpoint,
            "--level",
            "template",
            "--concurrency",
            "3",
            "--samples",
            "3",
            "--warmup",
            "0",
        ]),
        None,
    )
    .unwrap();
    assert!(report.failure.is_some(), "a failed run says so");
    assert_eq!(
        report.creates,
        CreateCounts {
            answered: 0,
            refused: 2,
            failed: 1,
        }
    );
    assert_eq!(report.authority, "not_authoritative");
    assert_eq!(report.beside, None);
    let written = serde_json::to_value(&report).unwrap();
    assert_eq!(written["creates"]["refused"], 2);
    assert_eq!(written["creates"]["failed"], 1);
}
