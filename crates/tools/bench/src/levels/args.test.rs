use clap::{CommandFactory as _, Parser as _};

use super::*;

fn parse(extra: &[&str]) -> LevelArgs {
    let mut argv = vec!["agentrun-bench", "--token", "t"];
    argv.extend_from_slice(extra);
    LevelArgs::try_parse_from(argv).unwrap()
}

fn refusal(extra: &[&str]) -> String {
    parse(extra).check().unwrap_err()
}

#[test]
fn the_defaults_are_the_reference_s() {
    let args = parse(&["--level", "template"]);
    assert_eq!(args.samples(), 30);
    assert_eq!(args.warmup, 3);
    assert_eq!(args.vcpus, 2);
    assert_eq!(args.mem_mib, 2048);
    assert_eq!(args.create_timeout_secs, 60);
    assert!(args.paired_network, "the native network on every create");
    assert_eq!(args.pool_size, 4);
    assert_eq!(args.pool_wait_secs, 30);
    assert_eq!(args.density_settle_secs, 20);
    assert_eq!(args.concurrency, 1);
    assert_eq!(args.exec_argv, ["true"]);
    assert_eq!(args.nic_probe_budget_secs, 90);
    assert_eq!(args.fs_busy_hold_secs, 60);
    assert_eq!(args.check(), Ok(()));
}

#[test]
fn density_measures_three_batches_of_sixteen_by_default() {
    let args = parse(&["--level", "density"]);
    assert_eq!(args.samples(), 3);
    assert_eq!(args.batch(), 16);
    assert_eq!(args.warmup, 3);
    assert!(args.density_counts());
    assert_eq!(args.check(), Ok(()));
    assert!(!parse(&["--level", "density", "--mem-mib", "4096"]).density_counts());
}

#[test]
fn supply_sends_batches_of_twenty_with_no_target() {
    let args = parse(&["--level", "supply"]);
    assert_eq!(args.batch(), 20);
    assert_eq!(args.samples(), 30);
    assert_eq!(args.target(), None);
    assert_eq!(args.check(), Ok(()));
}

#[test]
fn arrival_scans_the_reference_s_rates_and_needs_the_control_bearer() {
    let args = parse(&["--level", "arrival", "--control-token", "c"]);
    assert_eq!(args.rates().unwrap(), [25.0, 50.0, 100.0, 200.0, 400.0]);
    assert_eq!(args.pool_size, 4);
    assert_eq!(args.pool_wait_secs, 30);
    assert_eq!(args.check(), Ok(()));
    assert!(refusal(&["--level", "arrival"]).contains("--control-token"));
}

#[test]
fn the_reference_s_long_level_names_are_accepted() {
    for (long, level) in [
        ("template-batch-supply-rate", Level::Supply),
        ("host-resident-density", Level::Density),
        ("warm-fixed-arrival-rate-scan", Level::Arrival),
        ("snapshot-fanout", Level::Fanout),
    ] {
        assert_eq!(parse(&["--level", long]).level, level, "{long}");
    }
}

#[test]
fn a_level_not_yet_ported_is_refused_with_its_cause() {
    for level in [
        "data-plane-exec-rtt",
        "managed-cell-warm",
        "managed-cell-snapshot",
        "managed-cell-template",
        "virtio-fs-lifecycle",
        "resume-local-memory",
        "resume-paged-memory",
        "snapshot-restore-first-outbound-packet",
    ] {
        let message = refusal(&["--level", level]);
        assert!(
            message.starts_with(&format!("not yet ported: --level {level}: ")),
            "{message}"
        );
    }
}

#[test]
fn every_level_name_reads_back() {
    for level in Level::value_variants() {
        let name = level.to_possible_value().unwrap().get_name().to_owned();
        assert_eq!(name, level.as_str());
    }
}

#[test]
fn each_level_s_target_is_its_design_goal() {
    assert_eq!(Level::Warm.target_ms(), Some(1.0));
    assert_eq!(Level::Snapshot.target_ms(), Some(50.0));
    assert_eq!(Level::Fanout.target_ms(), Some(50.0));
    assert_eq!(Level::Template.target_ms(), Some(500.0));
    assert_eq!(Level::Exec.target_ms(), Some(1.5));
    assert_eq!(Level::Supply.target_ms(), None);
    // Each guest's system has a goal of its own, which the caller names.
    assert_eq!(Level::Pause.target_ms(), None);
    let args = parse(&["--level", "template", "--target-ms", "250"]);
    assert_eq!(args.target(), Some(250.0));
}

#[test]
fn a_target_is_required_only_where_there_is_one() {
    assert_eq!(
        parse(&["--level", "warm", "--require-target"]).check(),
        Ok(())
    );
    assert!(refusal(&["--level", "supply", "--require-target"]).contains("has no target"));
    assert_eq!(
        parse(&["--level", "supply", "--require-target", "--target-ms", "40"]).check(),
        Ok(())
    );
    assert!(refusal(&["--level", "warm", "--target-ms", "0"]).contains("--target-ms"));
}

#[test]
fn a_guest_that_runs_is_named_to_the_levels_of_one_guest() {
    let sandbox = "s";
    for level in ["exec", "sandboxed-exec", "pause"] {
        assert_eq!(
            parse(&["--level", level, "--sandbox", sandbox]).check(),
            Ok(())
        );
    }
    let refused = refusal(&["--level", "warm", "--sandbox", sandbox]);
    assert!(refused.contains("sandboxed-exec or pause"), "{refused}");
}

#[test]
fn the_burst_shape_parses() {
    let args = parse(&[
        "--level",
        "snapshot",
        "--samples",
        "256",
        "--concurrency",
        "32",
        "--pool-size",
        "4",
    ]);
    assert_eq!(
        (args.samples(), args.concurrency, args.pool_size),
        (256, 32, 4)
    );
    assert_eq!(args.check(), Ok(()));
}

#[test]
fn a_burst_belongs_to_the_restore_and_boot_levels_and_sends_its_depth_at_least() {
    assert!(refusal(&["--level", "warm", "--concurrency", "4"]).contains("burst"));
    assert!(refusal(&["--level", "exec", "--concurrency", "4"]).contains("burst"));
    assert_eq!(
        parse(&[
            "--level",
            "template",
            "--concurrency",
            "16",
            "--samples",
            "64"
        ])
        .check(),
        Ok(())
    );
    assert!(
        refusal(&[
            "--level",
            "snapshot",
            "--concurrency",
            "64",
            "--samples",
            "32"
        ])
        .contains("--samples")
    );
}

#[test]
fn every_flag_of_the_surface_is_named() {
    let names: Vec<String> = LevelArgs::command()
        .get_arguments()
        .map(|arg| arg.get_id().as_str().to_owned())
        .filter(|id| id != "help")
        .collect();
    let surface = [
        "level",
        "endpoint",
        "token",
        "token_file",
        "create_timeout_secs",
        "admin_token",
        "admin_token_file",
        "control_token",
        "control_token_file",
        "remote_metrics",
        "template",
        "warmup",
        "samples",
        "vcpus",
        "mem_mib",
        "pool_size",
        "warm_source",
        "warm_profile",
        "paired_network",
        "inline_policy",
        "toolkit_mounts",
        "export_path",
        "mounts",
        "live_fs_capture",
        "batch_size",
        "sandbox",
        "from_snapshot",
        "concurrency",
        "origin_template",
        "origin_concurrency",
        "density_settle_secs",
        "density_start",
        "cgroup",
        "arrival_rates",
        "pool_wait_secs",
        "output",
        "require_authoritative",
        "report_only",
        "baselines",
        "exclusive_host",
        "commit",
        "exec_argv",
        "sandbox_user",
        "nic_probe_budget_secs",
        "fs_tag",
        "fs_busy_hold_secs",
        "population",
        "dwell_ms",
        "dwell_spread_ms",
        "duration_secs",
        "warmup_secs",
        "ramp_secs",
        "paused_secs",
        "target_ms",
        "require_target",
    ];
    assert_eq!(names, surface);
}

#[test]
fn zero_samples_are_refused() {
    assert_eq!(
        refusal(&["--level", "warm", "--samples", "0"]),
        "--samples must be greater than zero"
    );
    assert_eq!(
        refusal(&["--level", "warm", "--pool-size", "0"]),
        "--pool-size must be greater than zero"
    );
    assert_eq!(
        refusal(&["--level", "warm", "--create-timeout-secs", "0"]),
        "--create-timeout-secs must be greater than zero"
    );
}

#[test]
fn a_restored_density_names_the_admin_s_bearer() {
    let restored = ["--level", "density", "--density-start", "restore"];
    assert!(refusal(&restored).contains("--admin-token-file"));
    let args = parse(&[&restored[..], &["--admin-token-file", "/admin"]].concat());
    assert_eq!(args.density_start, DensityStart::Restore);
    assert!(refusal(&["--level", "warm", "--cgroup", "/sys/fs/cgroup/n"]).contains("density"));
}

#[test]
fn a_batch_belongs_to_supply_and_density() {
    assert!(refusal(&["--level", "template", "--batch-size", "4"]).contains("--batch-size"));
    assert_eq!(
        refusal(&["--level", "supply", "--batch-size", "0"]),
        "--batch-size must be greater than zero"
    );
    assert_eq!(
        parse(&["--level", "density", "--batch-size", "8"]).batch(),
        8
    );
}

#[test]
fn the_arrival_rates_are_checked() {
    assert_eq!(parse_rates("1,2,4").unwrap(), [1.0, 2.0, 4.0]);
    assert_eq!(
        parse_rates("").unwrap_err(),
        "--arrival-rates must not be empty"
    );
    assert_eq!(
        parse_rates("2,2").unwrap_err(),
        "--arrival-rates must be a non-empty, strictly increasing list"
    );
    assert_eq!(
        parse_rates("4,1").unwrap_err(),
        "--arrival-rates must be a non-empty, strictly increasing list"
    );
    assert_eq!(
        parse_rates("1,x").unwrap_err(),
        "invalid --arrival-rates entry x"
    );
    assert_eq!(
        parse_rates("0").unwrap_err(),
        "invalid --arrival-rates entry 0"
    );
    assert!(
        refusal(&[
            "--level",
            "arrival",
            "--control-token",
            "c",
            "--arrival-rates",
            "4,2"
        ])
        .contains("strictly increasing")
    );
    assert!(refusal(&["--level", "warm", "--arrival-rates", "1"]).contains("--level arrival"));
}

#[test]
fn a_bearer_is_named_once() {
    let args = LevelArgs::try_parse_from(["agentrun-bench", "--level", "exec"]).unwrap();
    assert!(args.check().is_err());
    assert!(refusal(&["--level", "exec", "--token-file", "/t"]).contains("exactly one"));
    assert!(
        refusal(&[
            "--level",
            "exec",
            "--control-token",
            "c",
            "--control-token-file",
            "/c"
        ])
        .contains("one bearer")
    );
    assert!(
        refusal(&[
            "--level",
            "exec",
            "--admin-token",
            "a",
            "--admin-token-file",
            "/a"
        ])
        .contains("one bearer")
    );
}

#[test]
fn sandbox_user_names_a_user_and_creates_nothing() {
    let args = parse(&["--level", "exec", "--sandbox-user", "nobody"]);
    assert_eq!(args.sandbox_user.as_deref(), Some("nobody"));
    assert_eq!(args.check(), Ok(()));
}

#[test]
fn a_flag_of_another_level_is_refused() {
    assert!(
        parse(&["--level", "warm", "--sandbox", "s"])
            .check()
            .is_err()
    );
    assert!(
        parse(&["--level", "exec", "--from-snapshot", "s"])
            .check()
            .is_err()
    );
    assert!(
        parse(&["--level", "warm", "--origin-concurrency", "2"])
            .check()
            .is_err()
    );
    assert!(
        parse(&["--level", "warm", "--warm-source", "fork"])
            .check()
            .is_err()
    );
}

#[test]
fn fanout_and_snapshot_take_a_named_snapshot() {
    for level in ["snapshot", "fanout"] {
        assert_eq!(
            parse(&["--level", level, "--from-snapshot", "startup"]).check(),
            Ok(())
        );
    }
}

#[test]
fn the_network_may_be_turned_off_as_the_cell_drills_do() {
    let args = parse(&["--level", "template", "--paired-network", "false"]);
    assert!(!args.paired_network);
    assert_eq!(args.check(), Ok(()));
}

#[test]
fn a_report_only_run_checks_nothing_else() {
    let args = parse(&["--level", "data-plane-exec-rtt", "--report-only", "/r.json"]);
    assert_eq!(args.check(), Ok(()));
}

#[test]
fn the_bearers_stay_out_of_the_recorded_arguments() {
    let args = parse(&["--level", "warm", "--control-token", "secret-c"]);
    let recorded = serde_json::to_value(&args).unwrap();
    assert!(recorded.get("token").is_none());
    assert!(recorded.get("control_token").is_none());
    assert!(!recorded.to_string().contains("secret-c"));
    assert_eq!(recorded["level"], "warm");
}

#[test]
fn a_churn_reads_the_node_s_metrics_and_outlasts_its_warm_up() {
    let churn = |more: &[&str]| {
        let base = ["agentrun-bench", "--level", "churn", "--token", "t"];
        LevelArgs::parse_from([&base[..], more].concat()).check()
    };
    assert_eq!(churn(&["--control-token", "c"]), Ok(()));
    assert!(churn(&[]).unwrap_err().contains("--control-token"));
    for wrong in ["--population=0", "--warmup-secs=600"] {
        let refused = churn(&["--control-token", "c", wrong]).unwrap_err();
        assert!(refused.contains("--population above zero"), "{refused}");
    }
}

/// What the run names beside its source is a request the public API takes.
#[test]
fn a_run_s_mounts_toolkits_and_policy_are_the_api_s_members() {
    let parse = |more: &[&str]| {
        let base = ["agentrun-bench", "--level", "template", "--token", "t"];
        LevelArgs::try_parse_from(base.iter().chain(more)).unwrap()
    };
    let args = parse(&[
        "--toolkit-mounts",
        "art1-a:/opt/a:rw,art1-b:/opt/b",
        "--export-path",
        "/mnt/exports",
        "--inline-policy",
        r#"{"allow":{"mode":"none"},"deny":[]}"#,
        "--live-fs-capture",
        "detach_on_pause",
        "--mounts",
        r#"[{"name":"w","guest_path":"/w","source":{"kind":"provider","provider":"s3","volume":"v","access":"read_only"},"snapshot_policy":"excluded"}]"#,
    ]);
    args.check().unwrap();
    let source = json!({"kind": "boot", "template": "acceptance"});
    let members = args.members().unwrap();
    let request = crate::levels::node::create_request(source, "never", true, members).unwrap();
    let request = crate::levels::node::request_json(&request);
    assert_eq!(
        request["toolkits"],
        json!([
            {"toolkit": "art1-a", "path": "/opt/a", "mode": "rw"},
            {"toolkit": "art1-b", "path": "/opt/b"}
        ])
    );
    assert_eq!(request["exports"], "/mnt/exports");
    assert_eq!(request["live_fs"]["capture"], "detach_on_pause");
    assert_eq!(
        request["network"]["policy"]["inline"]["allow"]["mode"],
        "none"
    );
    for wrong in [
        ["--toolkit-mounts", "art1-a"],
        ["--mounts", "{}"],
        ["--inline-policy", "deny"],
    ] {
        assert!(parse(&wrong).check().is_err(), "{wrong:?}");
    }
}
