use agentrun_sdk::models::{CreateSource, RestoreFrom};
use clap::CommandFactory;
use clap::error::ErrorKind;

use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";

fn parse(args: &[&str]) -> Cli {
    let mut argv = vec!["agentrun"];
    argv.extend_from_slice(args);
    Cli::try_parse_from(argv).unwrap()
}

fn refuse(args: &[&str]) -> ErrorKind {
    let mut argv = vec!["agentrun"];
    argv.extend_from_slice(args);
    Cli::try_parse_from(argv).unwrap_err().kind()
}

fn sandbox_command(args: &[&str]) -> SandboxCommand {
    let mut argv = vec!["sandbox"];
    argv.extend_from_slice(args);
    match parse(&argv).command {
        Command::Sandbox(command) => command,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_command_line_is_consistent() {
    Cli::command().debug_assert();
}

#[test]
fn global_options_take_their_defaults_and_go_anywhere() {
    let cli = parse(&["sandbox", "get", SANDBOX]);
    assert_eq!(cli.global.output, Format::Text);
    assert_eq!(cli.global.attempts, 4);
    assert_eq!(cli.global.request_timeout_secs, 90);
    assert!(!cli.global.verbose);
    assert!(cli.global.idempotency_key.is_none());
    let cli = parse(&[
        "sandbox",
        "get",
        SANDBOX,
        "--endpoint",
        "http://127.0.0.1:9000",
        "-o",
        "json",
        "--attempts",
        "1",
        "--idempotency-key",
        "run-1",
        "-v",
    ]);
    assert_eq!(
        cli.global.endpoint.as_deref(),
        Some("http://127.0.0.1:9000")
    );
    assert_eq!(cli.global.output, Format::Json);
    assert_eq!(cli.global.attempts, 1);
    assert_eq!(cli.global.idempotency_key.unwrap().as_str(), "run-1");
    assert!(cli.global.verbose);
}

#[test]
fn global_options_are_bounded() {
    assert_eq!(
        refuse(&["--attempts", "0", "sandbox", "get", SANDBOX]),
        ErrorKind::ValueValidation
    );
    assert_eq!(
        refuse(&["--output", "yaml", "sandbox", "get", SANDBOX]),
        ErrorKind::InvalidValue
    );
    assert_eq!(
        refuse(&["--idempotency-key", "has space", "sandbox", "get", SANDBOX]),
        ErrorKind::ValueValidation
    );
}

#[test]
fn a_sandbox_id_is_checked_where_it_is_given() {
    assert_eq!(
        refuse(&["sandbox", "get", "not-an-id"]),
        ErrorKind::ValueValidation
    );
    assert_eq!(
        refuse(&["sandbox", "delete"]),
        ErrorKind::MissingRequiredArgument
    );
    let SandboxCommand::Delete { id } = sandbox_command(&["delete", SANDBOX]) else {
        panic!("delete");
    };
    assert_eq!(id.to_string(), SANDBOX);
}

#[test]
fn create_boots_a_template_with_every_option() {
    let SandboxCommand::Create(args) = sandbox_command(&[
        "create",
        "--template",
        "t0a1b2c3/base@2",
        "--vcpus",
        "2",
        "--mem-mib",
        "2048",
        "--warm",
        "never",
        "--label",
        "team=a",
        "--label",
        "tier=x=y",
        "--env",
        "A=1",
        "--ttl-secs",
        "600",
        "--on-expiry",
        "pause",
        "--class",
        "best-effort",
        "--ready-timeout-secs",
        "30",
    ]) else {
        panic!("create");
    };
    let request = args.request().unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        serde_json::json!({
            "source": {"kind": "boot", "template": "t0a1b2c3/base@2", "vcpus": 2, "mem_mib": 2048},
            "delivery": {"warm": "never"},
            "labels": {"team": "a", "tier": "x=y"},
            "env": {"A": "1"},
            "lifecycle": {"ttl_secs": 600, "on_expiry": "pause"},
            "class": "best_effort",
            "timeout_secs": 30
        })
    );
}

#[test]
fn create_restores_a_snapshot_or_a_startup_checkpoint() {
    let SandboxCommand::Create(args) = sandbox_command(&[
        "create",
        "--template",
        "t0a1b2c3/base",
        "--snapshot",
        "artifact-1",
    ]) else {
        panic!("create");
    };
    let request = args.request().unwrap().unwrap();
    let CreateSource::RestoreSource(source) = request.source else {
        panic!("a restore");
    };
    assert!(matches!(
        source.from,
        RestoreFrom::SnapshotRestore(ref from) if from.snapshot == "artifact-1"
    ));
    let SandboxCommand::Create(args) =
        sandbox_command(&["create", "--template", "t0a1b2c3/base", "--startup"])
    else {
        panic!("create");
    };
    let request = args.request().unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&request.source).unwrap(),
        serde_json::json!({"kind": "restore", "from": {"kind": "startup"},
            "template": "t0a1b2c3/base"})
    );
}

#[test]
fn create_refuses_options_that_do_not_go_together() {
    assert_eq!(
        refuse(&[
            "sandbox",
            "create",
            "--template",
            "t/b",
            "--snapshot",
            "a",
            "--startup"
        ]),
        ErrorKind::ArgumentConflict
    );
    assert_eq!(
        refuse(&[
            "sandbox",
            "create",
            "--request",
            "r.json",
            "--template",
            "t/b"
        ]),
        ErrorKind::ArgumentConflict
    );
    assert_eq!(
        refuse(&["sandbox", "create"]),
        ErrorKind::MissingRequiredArgument
    );
    assert_eq!(
        refuse(&[
            "sandbox",
            "create",
            "--template",
            "t/b",
            "--label",
            "novalue"
        ]),
        ErrorKind::ValueValidation
    );
    let SandboxCommand::Create(args) =
        sandbox_command(&["create", "--template", "t/b", "--startup", "--vcpus", "2"])
    else {
        panic!("create");
    };
    assert!(args.request().unwrap_err().contains("size a boot"));
    let SandboxCommand::Create(args) = sandbox_command(&["create", "--request", "r.json"]) else {
        panic!("create");
    };
    assert!(args.request().unwrap().is_none());
}

#[test]
fn list_filters_by_state_and_label() {
    let SandboxCommand::List(args) = sandbox_command(&[
        "list",
        "--state",
        "running",
        "--state",
        "rolling-back",
        "--label",
        "team=a",
        "--limit",
        "20",
        "--consistent",
    ]) else {
        panic!("list");
    };
    let query = args.query();
    assert_eq!(
        query.states,
        vec![
            models::SandboxState::Running,
            models::SandboxState::RollingBack
        ]
    );
    assert_eq!(query.labels, vec![("team".to_string(), "a".to_string())]);
    assert_eq!(query.page.limit, Some(20));
    assert!(query.consistent);
    assert!(!args.list.all);
    assert_eq!(
        refuse(&["sandbox", "list", "--limit", "1001"]),
        ErrorKind::ValueValidation
    );
    assert_eq!(
        refuse(&["sandbox", "list", "--all", "--cursor", "c"]),
        ErrorKind::ArgumentConflict
    );
    for state in State::value_variants() {
        let text = serde_json::to_value(state.model()).unwrap();
        let name = state
            .to_possible_value()
            .unwrap()
            .get_name()
            .replace('-', "_");
        assert_eq!(text, serde_json::Value::String(name));
    }
}

#[test]
fn exec_takes_its_command_after_a_double_dash() {
    let SandboxCommand::Exec(args) = sandbox_command(&[
        "exec", SANDBOX, "--cwd", "/work", "--env", "A=1", "--user", "app", "-i", "--", "ls", "-l",
        "--color",
    ]) else {
        panic!("exec");
    };
    assert!(args.interactive);
    let request = args.request();
    assert_eq!(request.argv, vec!["ls", "-l", "--color"]);
    assert_eq!(request.cwd.as_deref(), Some("/work"));
    assert_eq!(request.env["A"], "1");
    assert_eq!(
        request.run_as,
        Some(agentrun_sdk::data_plane::RunAs::User {
            name: "app".to_string()
        })
    );
    assert_eq!(
        refuse(&["sandbox", "exec", SANDBOX]),
        ErrorKind::MissingRequiredArgument
    );
}

#[test]
fn exec_and_pty_confine_their_command_as_asked() {
    use agentrun_sdk::data_plane::{Confinement, SandboxNetwork, SandboxOptions};
    use std::time::Duration;
    let exec = |options: &[&str]| {
        let line = [&["exec", SANDBOX][..], options, &["--", "make"]].concat();
        let SandboxCommand::Exec(args) = sandbox_command(&line) else {
            panic!("exec");
        };
        args.request().confinement
    };
    assert_eq!(exec(&[]), None);
    assert_eq!(exec(&["--hardened"]), Some(Confinement::Hardened));
    assert_eq!(
        exec(&["--user", "app", "--sandbox"]),
        Some(Confinement::Sandbox(SandboxOptions::new(
            Duration::from_secs(60)
        )))
    );
    let line = "--user app --sandbox --share-network --timeout-ms 1500 --workspace w1";
    let options: Vec<&str> = line.split(' ').collect();
    let all = Some(Confinement::Sandbox(SandboxOptions {
        network: SandboxNetwork::Shared,
        timeout: Duration::from_millis(1_500),
        workspace: Some("w1".to_string()),
    }));
    assert_eq!(exec(&options), all);
    let line = [&["pty", SANDBOX][..], &options].concat();
    let SandboxCommand::Pty(args) = sandbox_command(&line) else {
        panic!("pty");
    };
    assert_eq!(args.confine.confinement(), all);

    let refused = |options: &[&str]| {
        refuse(&[&["sandbox", "exec", SANDBOX][..], options, &["--", "make"]].concat())
    };
    let missing = ErrorKind::MissingRequiredArgument;
    // A sandboxed command runs as a user that the caller names.
    assert_eq!(refused(&["--sandbox"]), missing);
    assert_eq!(refused(&["--workspace", "w1"]), missing);
    assert_eq!(refused(&["--timeout-ms", "5"]), missing);
    let conflict = ErrorKind::ArgumentConflict;
    assert_eq!(
        refused(&["--user", "app", "--sandbox", "--hardened"]),
        conflict
    );
    assert_eq!(refused(&["--android", "--hardened"]), conflict);
    assert_eq!(
        refused(&["--user", "app", "--sandbox", "--timeout-ms", "3600001"]),
        ErrorKind::ValueValidation
    );
}

#[test]
fn a_workspace_is_made_over_a_directory_and_named_in_the_rest() {
    let cli = parse(&["workspace", "create", SANDBOX, "/srv", "--name", "w1"]);
    let Command::Workspace(WorkspaceCommand::Create { base, name, .. }) = cli.command else {
        panic!("create");
    };
    assert_eq!((base.as_str(), name.as_deref()), ("/srv", Some("w1")));
    let cli = parse(&["workspace", "diff", SANDBOX, "w1", "-"]);
    assert!(matches!(
        cli.command,
        Command::Workspace(WorkspaceCommand::Diff { workspace, .. }) if workspace == "w1"
    ));
    for verb in ["commit", "delete"] {
        let cli = parse(&["workspace", verb, SANDBOX, "w1"]);
        assert!(matches!(cli.command, Command::Workspace(_)), "{verb}");
    }
}

#[test]
fn exec_names_a_command_and_says_how_the_guest_looks_after_it() {
    use agentrun_sdk::data_plane::{LivenessProbe, RestartPolicy};
    let request = |options: &[&str]| {
        let line = [&["exec", SANDBOX][..], options, &["--", "serve"]].concat();
        let SandboxCommand::Exec(args) = sandbox_command(&line) else {
            panic!("exec");
        };
        args.request()
    };
    let plain = request(&[]);
    assert_eq!((plain.name, plain.supervision), (None, None));
    let named = request(&["--name", "web"]);
    assert_eq!(named.name.as_deref(), Some("web"));
    assert_eq!(named.supervision, None);

    let flaky = request(&["--name", "flaky", "--restart", "on-failure"]);
    let supervision = flaky.supervision.unwrap();
    assert_eq!(supervision.restart, Some(RestartPolicy::OnFailure));
    assert_eq!(supervision.liveness, None);

    let checked = request(&["--name", "web", "--liveness", "tcp:8099"]);
    let liveness = checked.supervision.unwrap().liveness.unwrap();
    assert!(matches!(&liveness.probe, LivenessProbe::Tcp(probe) if probe.port == 8_099));
    let times = (liveness.period_ms, liveness.timeout_ms);
    assert_eq!((times, liveness.failure_threshold), ((10_000, 1_000), 3));
    let checked = request(&[
        "--name",
        "web",
        "--restart",
        "always",
        "--liveness",
        "http:80/health?deep=1",
        "--liveness-period-ms",
        "500",
        "--liveness-timeout-ms",
        "200",
        "--liveness-failures",
        "2",
    ]);
    let supervision = checked.supervision.unwrap();
    assert_eq!(supervision.restart, Some(RestartPolicy::Always));
    let liveness = supervision.liveness.unwrap();
    let LivenessProbe::Http(probe) = &liveness.probe else {
        panic!("{liveness:?}");
    };
    assert_eq!((probe.port, probe.path.as_str()), (80, "/health?deep=1"));
    let times = (liveness.period_ms, liveness.timeout_ms);
    assert_eq!((times, liveness.failure_threshold), ((500, 200), 2));

    let refused = |options: &[&str]| {
        refuse(&[&["sandbox", "exec", SANDBOX][..], options, &["--", "serve"]].concat())
    };
    for probe in [
        "tcp:0",
        "tcp:65536",
        "tcp:",
        "http:/health",
        "udp:53",
        "8099",
    ] {
        let kind = refused(&["--name", "web", "--liveness", probe]);
        assert_eq!(kind, ErrorKind::ValueValidation, "{probe}");
    }
    for alone in [
        &["--restart", "always"][..],
        &["--liveness", "tcp:80"],
        &["--name", "web", "--liveness-failures", "2"],
    ] {
        let kind = refused(alone);
        assert_eq!(kind, ErrorKind::MissingRequiredArgument, "{alone:?}");
    }
}

#[test]
fn pty_defaults_its_program_and_size() {
    let SandboxCommand::Pty(args) = sandbox_command(&["pty", SANDBOX]) else {
        panic!("pty");
    };
    assert_eq!(args.program(), ["/bin/sh"]);
    assert!(args.rows.is_none() && args.cols.is_none());
    let SandboxCommand::Pty(args) = sandbox_command(&[
        "pty", SANDBOX, "--rows", "40", "--cols", "100", "--", "bash", "-l",
    ]) else {
        panic!("pty");
    };
    assert_eq!(args.argv, vec!["bash", "-l"]);
    assert_eq!((args.rows, args.cols), (Some(40), Some(100)));
}

#[test]
fn a_command_in_android_goes_through_the_agent_s_own_program() {
    const ENTER: [&str; 3] = [
        "/run/agentrun-tools/bin/agentrun-agent",
        "--android-exec",
        "--",
    ];
    let SandboxCommand::Exec(args) = sandbox_command(&[
        "exec",
        SANDBOX,
        "--android",
        "--",
        "getprop",
        "sys.boot_completed",
    ]) else {
        panic!("exec");
    };
    let request = args.request();
    assert_eq!(request.argv[..3], ENTER);
    assert_eq!(request.argv[3..], ["getprop", "sys.boot_completed"]);
    let SandboxCommand::Pty(args) = sandbox_command(&["pty", SANDBOX, "--android"]) else {
        panic!("pty");
    };
    assert_eq!(args.program()[..3], ENTER);
    assert_eq!(args.program()[3..], ["/system/bin/sh"]);
    // What does not reach a command in Android is refused, not dropped.
    for option in ["--user", "--cwd", "--env"] {
        assert_eq!(
            refuse(&[
                "sandbox",
                "exec",
                SANDBOX,
                "--android",
                option,
                "A=1",
                "--",
                "id"
            ]),
            ErrorKind::ArgumentConflict,
            "{option}"
        );
    }
}

#[test]
fn lifecycle_commands_make_their_requests() {
    let SandboxCommand::Pause(args) = sandbox_command(&[
        "pause",
        SANDBOX,
        "--kind",
        "filesystem-only",
        "--retention",
        "node-local",
    ]) else {
        panic!("pause");
    };
    assert_eq!(
        serde_json::to_value(args.request()).unwrap(),
        serde_json::json!({"kind": "filesystem_only", "retention": "node_local"})
    );
    let SandboxCommand::Snapshot(args) = sandbox_command(&["snapshot", SANDBOX, "--no-publish"])
    else {
        panic!("snapshot");
    };
    assert_eq!(args.request().publish, Some(false));
    let SandboxCommand::Snapshot(args) = sandbox_command(&["snapshot", SANDBOX]) else {
        panic!("snapshot");
    };
    assert_eq!(args.request().publish, None);
    assert_eq!(
        refuse(&["sandbox", "snapshot", SANDBOX, "--publish", "--no-publish"]),
        ErrorKind::ArgumentConflict
    );
    let SandboxCommand::Rollback { snapshot, .. } =
        sandbox_command(&["rollback", SANDBOX, "--snapshot", "artifact-9"])
    else {
        panic!("rollback");
    };
    assert_eq!(snapshot, "artifact-9");
    let SandboxCommand::Resume { vcpus, mem_mib, .. } =
        sandbox_command(&["resume", SANDBOX, "--vcpus", "4"])
    else {
        panic!("resume");
    };
    assert_eq!(
        serde_json::to_value(resume_request(vcpus, mem_mib)).unwrap(),
        serde_json::json!({"vcpus": 4})
    );
}

#[test]
fn a_live_policy_change_names_its_references() {
    let SandboxCommand::SetNetworkPolicy(args) = sandbox_command(&[
        "set-network-policy",
        SANDBOX,
        "--expected-revision",
        "3",
        "--restriction",
        "base@v1",
        "--grant",
        "web@v2",
    ]) else {
        panic!("set-network-policy");
    };
    assert_eq!(
        serde_json::to_value(args.request()).unwrap(),
        serde_json::json!({"expected_revision": 3, "policy": {
            "restrictions": [{"policy_id": "base", "version": "v1"}],
            "grants": [{"policy_id": "web", "version": "v2"}]}})
    );
    let SandboxCommand::SetNetworkPolicy(args) = sandbox_command(&[
        "set-network-policy",
        SANDBOX,
        "--expected-revision",
        "3",
        "--no-grants",
    ]) else {
        panic!("set-network-policy");
    };
    assert_eq!(
        serde_json::to_value(args.request()).unwrap()["policy"],
        serde_json::json!({"restrictions": [], "grants": []})
    );
    assert_eq!(
        refuse(&[
            "sandbox",
            "set-network-policy",
            SANDBOX,
            "--expected-revision",
            "1",
            "--grant",
            "nover"
        ]),
        ErrorKind::ValueValidation
    );
}

#[test]
fn template_commands() {
    let cli = parse(&[
        "template",
        "build",
        "t0a1b2c3/base",
        "--registration",
        "reg.json",
        "--startup",
        "--vcpus",
        "2",
        "--no-hydrate",
        "--wait",
    ]);
    let Command::Template(TemplateCommand::Build(args)) = cli.command else {
        panic!("build");
    };
    assert_eq!(args.name.to_string(), "t0a1b2c3/base");
    assert!(args.startup && args.shape.wait);
    assert_eq!(args.shape.wait_secs, 1800);
    assert_eq!(
        serde_json::to_value(args.shape.request(Some(3))).unwrap(),
        serde_json::json!({"version": 3, "vcpus": 2, "hydrate": false})
    );
    let cli = parse(&[
        "template",
        "register",
        "t0a1b2c3/base",
        "--registration",
        "r.json",
    ]);
    assert!(matches!(
        cli.command,
        Command::Template(TemplateCommand::Build(_))
    ));
    assert_eq!(
        refuse(&["template", "build", "no-owner", "--registration", "r.json"]),
        ErrorKind::ValueValidation
    );
    let cli = parse(&["template", "list", "--all", "--limit", "50"]);
    let Command::Template(TemplateCommand::List(list)) = cli.command else {
        panic!("list");
    };
    assert!(list.all);
    assert_eq!(list.page().limit, Some(50));
    let cli = parse(&["template", "delete", "t0a1b2c3/base", "--version", "2"]);
    assert!(matches!(
        cli.command,
        Command::Template(TemplateCommand::Delete { version: 2, .. })
    ));
}

#[test]
fn files_commands() {
    let cli = parse(&[
        "files",
        "upload",
        SANDBOX,
        "./a.txt",
        "/tmp/a.txt",
        "--mode",
        "0640",
        "--in-place",
    ]);
    let Command::Files(FilesCommand::Upload { mode, in_place, .. }) = cli.command else {
        panic!("upload");
    };
    assert_eq!(mode, Some(0o640));
    assert!(in_place);
    assert_eq!(
        refuse(&["files", "upload", SANDBOX, "a", "/b", "--mode", "999"]),
        ErrorKind::ValueValidation
    );
    let cli = parse(&["files", "download", SANDBOX, "/etc/hosts", "-"]);
    assert!(matches!(
        cli.command,
        Command::Files(FilesCommand::Download { .. })
    ));
    let cli = parse(&["files", "stat", SANDBOX, "/etc", "--no-follow"]);
    assert!(matches!(
        cli.command,
        Command::Files(FilesCommand::Stat {
            no_follow: true,
            ..
        })
    ));
}

#[test]
fn policy_snapshot_and_operation_commands() {
    let cli = parse(&["policy", "compile", "p.json"]);
    assert!(matches!(
        cli.command,
        Command::Policy(PolicyCommand::Compile { .. })
    ));
    let cli = parse(&["policy", "publish", "egress", "v1", "p.json"]);
    assert!(matches!(
        cli.command,
        Command::Policy(PolicyCommand::Publish { .. })
    ));
    let cli = parse(&["policy", "list", "--policy-id", "egress", "--all"]);
    assert!(matches!(
        cli.command,
        Command::Policy(PolicyCommand::List { ref policy_id, .. }) if policy_id.as_deref() == Some("egress")
    ));
    let cli = parse(&["toolkit", "create", "tools.json", "--wait"]);
    assert!(matches!(
        cli.command,
        Command::Toolkit(ToolkitCommand::Create {
            wait: true,
            wait_secs: 900,
            ..
        })
    ));
    let cli = parse(&["toolkit", "unpush", "ar1a-tools"]);
    assert!(matches!(
        cli.command,
        Command::Toolkit(ToolkitCommand::Unpush { .. })
    ));
    let cli = parse(&["snapshot", "delete", "artifact-1"]);
    assert!(matches!(
        cli.command,
        Command::Snapshot(SnapshotCommand::Delete { .. })
    ));
    let cli = parse(&[
        "operation",
        "wait",
        "0190a5b2c3d47e8f9a0b1c2d3e4f5a6b",
        "--wait-secs",
        "5",
    ]);
    assert!(matches!(
        cli.command,
        Command::Operation(OperationCommand::Wait { wait_secs: 5, .. })
    ));
    assert_eq!(
        refuse(&["operation", "get", "not-a-uuid"]),
        ErrorKind::ValueValidation
    );
    assert_eq!(
        refuse(&["operation", "get", "0190a5b2-c3d4-7e8f-9a0b-1c2d3e4f5a6b"]),
        ErrorKind::ValueValidation,
        "UUID text has one spelling"
    );
}

#[test]
fn value_parsers() {
    assert_eq!(
        parse_key_value("a=b=c").unwrap(),
        ("a".to_string(), "b=c".to_string())
    );
    assert_eq!(
        parse_key_value("a=").unwrap(),
        ("a".to_string(), String::new())
    );
    assert!(parse_key_value("=b").is_err());
    assert!(parse_key_value("ab").is_err());
    assert_eq!(parse_policy_ref("p@v.1").unwrap().version, "v.1");
    assert!(parse_policy_ref("@v").is_err());
    assert!(parse_policy_ref("p@").is_err());
    assert_eq!(parse_mode("644").unwrap(), 0o644);
    assert_eq!(parse_mode("0o755").unwrap(), 0o755);
    assert_eq!(parse_mode("04755").unwrap(), 0o4755);
    assert!(parse_mode("8").is_err());
    assert!(parse_mode("17777").is_err());
    assert!(parse_template("t0a1b2c3/base").is_ok());
    assert!(parse_template("T0A1B2C3/base").is_err());
    assert!(parse_key("").is_err());
}

#[test]
fn a_certificate_and_its_key_go_together() {
    let cli = parse(&["metrics", "--cert-file", "c.pem", "--key-file", "k.pem"]);
    let Command::Metrics(args) = cli.command else {
        panic!("metrics");
    };
    assert_eq!(args.path, "/internal/v1/metrics");
    assert!(args.cert_file.is_some() && args.key_file.is_some() && args.file.is_none());
    for alone in ["--cert-file", "--key-file"] {
        let refused = refuse(&["metrics", alone, "x.pem"]);
        assert_eq!(refused, ErrorKind::MissingRequiredArgument);
    }
}

fn create(args: &[&str]) -> Result<CreateArgs, clap::Error> {
    let mut all = vec!["agentrun", "sandbox", "create"];
    all.extend_from_slice(args);
    match Cli::try_parse_from(all)?.command {
        Command::Sandbox(SandboxCommand::Create(args)) => Ok(*args),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_create_names_when_its_guest_gives_its_caches_back() {
    let asked = |options: &[&str]| {
        let args = create(&[&["--template", "base"], options].concat())?;
        Ok::<_, clap::Error>(args.request().unwrap().unwrap().idle_reclaim)
    };
    assert_eq!(asked(&[]).unwrap(), None);
    let idle = asked(&["--idle-reclaim-after-secs", "60"])
        .unwrap()
        .unwrap();
    assert_eq!((idle.after_secs, idle.min_growth_mib), (60, None));
    let idle = asked(&[
        "--idle-reclaim-after-secs",
        "60",
        "--idle-reclaim-min-growth-mib",
        "8",
        "--idle-reclaim-max-cpu-millicores",
        "20",
    ])
    .unwrap()
    .unwrap();
    assert_eq!(idle.min_growth_mib, Some(8));
    assert_eq!(idle.max_cpu_millicores, Some(20));
    for refused in [
        &["--idle-reclaim-after-secs", "86401"][..],
        &["--idle-reclaim-min-growth-mib", "8"],
        &[
            "--idle-reclaim-after-secs",
            "60",
            "--idle-reclaim-min-growth-mib",
            "0",
        ],
    ] {
        assert!(asked(refused).is_err(), "{refused:?}");
    }
    let file = ["--request", "create.json"];
    assert!(create(&file).is_ok());
    for with in [
        &["--idle-reclaim-after-secs", "60"][..],
        &["--root-versions"],
        &["--root-from-version", "dv1-x"],
    ] {
        assert!(create(&[&file, with].concat()).is_err(), "{with:?}");
    }
}

#[test]
fn a_create_names_its_data_disk_its_version_and_its_rules() {
    let version = format!("dv1-{SANDBOX}-0123456789abcdef0123456789abcdef");
    let args = create(&[
        "--template",
        "base",
        "--data-disk",
        "/work",
        "--data-disk-gib",
        "4",
        "--from-version",
        &version,
        "--keep-last-count",
        "7",
        "--versions-max-bytes",
        "1048576",
    ])
    .unwrap();
    let request = args.request().unwrap().unwrap();
    let disk = request.data_disk.unwrap();
    assert_eq!((disk.path.as_str(), disk.size_gib), ("/work", 4));
    assert_eq!(disk.from_version.as_deref(), Some(version.as_str()));
    let rules = request.disk_versions.unwrap().rules.unwrap();
    assert_eq!(
        (rules.keep_last_count, rules.max_bytes),
        (Some(7), Some(1_048_576))
    );
    assert_eq!(rules.keep_last_secs, None);
    // No rule named: the server's are in force.
    let args = create(&[
        "--template",
        "base",
        "--data-disk",
        "/work",
        "--data-disk-gib",
        "1",
    ]);
    let request = args.unwrap().request().unwrap().unwrap();
    let versions = request.disk_versions.as_ref().unwrap();
    assert!(request.data_disk.is_some() && versions.rules.is_none() && versions.root.is_none());

    // Versions of the root alone: no data disk, and the root named in the versions.
    let args = create(&[
        "--template",
        "base",
        "--root-versions",
        "--keep-last-count",
        "3",
    ])
    .unwrap();
    let request = args.request().unwrap().unwrap();
    let versions = request.disk_versions.unwrap();
    assert!(request.data_disk.is_none() && versions.root == Some(true));
    assert_eq!(
        versions.rules.and_then(|rules| rules.keep_last_count),
        Some(3)
    );
    // A root that begins as a version keeps no versions of its own unless it says so.
    let args = create(&["--template", "base", "--root-from-version", &version]).unwrap();
    let request = args.request().unwrap().unwrap();
    let versions = request.disk_versions.unwrap();
    assert_eq!(
        (versions.root, versions.root_from_version),
        (None, Some(version.clone()))
    );

    // A disk needs its size, a size its disk, and a restore has the disks of its snapshot.
    for refused in [
        vec!["--template", "base", "--data-disk", "/work"],
        vec!["--template", "base", "--data-disk-gib", "1"],
        vec![
            "--template",
            "base",
            "--data-disk",
            "/work",
            "--data-disk-gib",
            "257",
        ],
        vec![
            "--template",
            "base",
            "--data-disk",
            "/work",
            "--data-disk-gib",
            "1",
            "--startup",
        ],
        vec!["--template", "base", "--from-version", "dv1-x"],
        vec![
            "--request",
            "create.json",
            "--data-disk",
            "/work",
            "--data-disk-gib",
            "1",
        ],
        vec!["--template", "base", "--keep-last-count", "0"],
    ] {
        assert!(create(&refused).is_err(), "{refused:?}");
    }
    let rules_alone = create(&["--template", "base", "--keep-last-secs", "60"]).unwrap();
    assert!(rules_alone.request().unwrap_err().contains("--data-disk"));
}

#[test]
fn the_commands_of_disk_versions_parse_and_a_take_needs_its_key() {
    let cli = parse(&[
        "disk-version",
        "take",
        SANDBOX,
        "--key",
        "take-1",
        "--label",
        "a=b",
        "--keep",
        "--root",
        "--expires-after-secs",
        "60",
    ]);
    let Command::DiskVersion(DiskVersionCommand::Take {
        key,
        labels,
        keep,
        durable,
        expires_after_secs,
        root,
        ..
    }) = cli.command
    else {
        panic!("not a take");
    };
    assert_eq!(key.as_str(), "take-1");
    assert_eq!(labels, [("a".to_string(), "b".to_string())]);
    assert_eq!((keep, durable, expires_after_secs), (true, false, Some(60)));
    assert!(root);
    let both = [
        "agentrun",
        "disk-version",
        "take",
        SANDBOX,
        "--key",
        "k",
        "--root",
        "--durable",
    ];
    let both = Cli::try_parse_from(both).unwrap_err();
    assert_eq!(both.kind(), ErrorKind::ArgumentConflict);
    let unkeyed = Cli::try_parse_from(["agentrun", "disk-version", "take", SANDBOX]).unwrap_err();
    assert_eq!(unkeyed.kind(), ErrorKind::MissingRequiredArgument);

    let cli = parse(&[
        "disk-version",
        "list",
        SANDBOX,
        "--limit",
        "5",
        "--cursor",
        "9",
    ]);
    assert!(matches!(
        cli.command,
        Command::DiskVersion(DiskVersionCommand::List { ref list, .. })
            if list.limit == Some(5) && list.cursor.as_deref() == Some("9")
    ));
    // The rules a command names are the whole set: none named is none in force.
    let cli = parse(&["disk-version", "rules", SANDBOX, "--keep-last-secs", "3600"]);
    let Command::DiskVersion(DiskVersionCommand::Rules { rules, .. }) = cli.command else {
        panic!("not rules");
    };
    assert_eq!(rules.rules().unwrap().keep_last_secs, Some(3_600));
    let cli = parse(&["disk-version", "rules", SANDBOX]);
    let Command::DiskVersion(DiskVersionCommand::Rules { rules, .. }) = cli.command else {
        panic!("not rules");
    };
    assert!(rules.rules().is_none());
    let help = Cli::command()
        .find_subcommand("disk-version")
        .and_then(|command| command.find_subcommand("rules"))
        .map(|command| command.get_about().unwrap().to_string())
        .unwrap();
    assert!(help.contains("whole set"), "{help}");

    let cli = parse(&[
        "disk-version",
        "amend",
        SANDBOX,
        "dv1-x",
        "--keep",
        "false",
        "--expires-after-secs",
        "0",
    ]);
    assert!(matches!(
        cli.command,
        Command::DiskVersion(DiskVersionCommand::Amend {
            keep: Some(false),
            expires_after_secs: Some(0),
            ..
        })
    ));
    let cli = parse(&["disk-version", "delete", SANDBOX, "dv1-x"]);
    assert!(matches!(
        cli.command,
        Command::DiskVersion(DiskVersionCommand::Delete { ref version_id, .. }) if version_id == "dv1-x"
    ));

    let search = [
        "disk-version",
        "search",
        "--sandbox",
        SANDBOX,
        "--label",
        "a=b",
        "--state",
        "lost",
        "--taken-from-ms",
        "5",
        "--taken-before-ms",
        "9",
        "--limit",
        "3",
    ];
    let Command::DiskVersion(DiskVersionCommand::Search {
        sandbox,
        labels,
        state,
        taken_from_ms,
        taken_before_ms,
        list,
    }) = parse(&search).command
    else {
        panic!("not a search");
    };
    assert_eq!(sandbox.unwrap().to_string(), SANDBOX);
    assert_eq!(labels, [("a".to_string(), "b".to_string())]);
    assert_eq!(state.unwrap().model(), models::DiskVersionState::Lost);
    assert_eq!(
        (taken_from_ms, taken_before_ms, list.limit),
        (Some(5), Some(9), Some(3))
    );
    let cli = parse(&["disk-version", "get", "dv1-x"]);
    assert!(matches!(
        cli.command,
        Command::DiskVersion(DiskVersionCommand::Get { ref version_id }) if version_id == "dv1-x"
    ));
    let cli = parse(&["disk-version", "usage", "--all"]);
    assert!(matches!(
        cli.command,
        Command::DiskVersion(DiskVersionCommand::Usage(ref list)) if list.all
    ));
}
