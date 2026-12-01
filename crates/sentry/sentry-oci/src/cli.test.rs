use super::*;

fn parse_words(line: &str) -> Result<Invocation, Error> {
    let args: Vec<OsString> = line.split_whitespace().map(OsString::from).collect();
    parse(&args)
}

fn run(line: &str) -> (Global, Command) {
    match parse_words(line).unwrap() {
        Invocation::Run(g, c) => (g, c),
        Invocation::Print(text) => panic!("printed {text}"),
    }
}

fn printed(line: &str) -> String {
    match parse_words(line).unwrap() {
        Invocation::Print(text) => text,
        Invocation::Run(..) => panic!("ran {line}"),
    }
}

fn error(line: &str) -> String {
    let err = parse_words(line).unwrap_err();
    assert!(!err.reaches_log(), "a usage error never reaches --log");
    err.to_string()
}

#[test]
fn containerds_create_line() {
    let (g, c) = run(
        "--root /run/containerd/runc/k8s.io --log /run/containerd/io.containerd.runtime.v2.task/k8s.io/c1/log.json \
         --log-format json --systemd-cgroup=false create --bundle /run/containerd/io.containerd.runtime.v2.task/k8s.io/c1 \
         --pid-file /run/c1/init.pid --console-socket /tmp/pty.sock --no-pivot --no-new-keyring c1",
    );
    assert_eq!(g.root, PathBuf::from("/run/containerd/runc/k8s.io"));
    assert_eq!(g.log_format, LogFormat::Json);
    assert!(!g.systemd_cgroup);
    assert!(g.log.is_some());
    assert_eq!(
        c,
        Command::Create(CreateArgs {
            id: "c1".to_owned(),
            bundle: PathBuf::from("/run/containerd/io.containerd.runtime.v2.task/k8s.io/c1"),
            pid_file: Some(PathBuf::from("/run/c1/init.pid")),
            console_socket: Some(PathBuf::from("/tmp/pty.sock")),
            preserve_fds: 0,
        })
    );
    let (_, c) = run("create -b=/b --preserve-fds=2 --detach=true c2");
    assert!(
        matches!(c, Command::Create(CreateArgs { preserve_fds: 2, ref bundle, .. }) if bundle == &PathBuf::from("/b"))
    );
    let (g, c) = run("-root=/r --systemd-cgroup create c3");
    assert!(g.systemd_cgroup);
    assert_eq!(g.root, PathBuf::from("/r"));
    assert!(
        matches!(c, Command::Create(CreateArgs { ref bundle, .. }) if bundle == &PathBuf::from("."))
    );
}

#[test]
fn exec_takes_its_process_and_no_command() {
    let (_, c) = run("exec --process /tmp/p.json --detach --pid-file /tmp/e.pid c1");
    assert_eq!(
        c,
        Command::Exec(ExecArgs {
            id: "c1".to_owned(),
            process: PathBuf::from("/tmp/p.json"),
            detach: true,
            pid_file: Some(PathBuf::from("/tmp/e.pid")),
            console_socket: None,
        })
    );
    let (_, c) = run("exec --process=/p.json -d=false c1");
    assert!(matches!(c, Command::Exec(ExecArgs { detach: false, .. })));
    let (_, c) = run("exec -p /p.json c1");
    assert!(matches!(c, Command::Exec(_)));
    assert!(error("exec c1 sh").contains("the runtime takes no command as operands"));
    assert!(error("exec --process /p c1 sh").contains("no command as operands"));
    assert!(error("exec c1").contains("--process"));
}

#[test]
fn the_shims_forms() {
    assert_eq!(
        run("kill --all c1 KILL").1,
        Command::Kill {
            id: "c1".to_owned(),
            signal: Some("KILL".to_owned()),
            all: true
        }
    );
    assert_eq!(
        run("kill c1").1,
        Command::Kill {
            id: "c1".to_owned(),
            signal: None,
            all: false
        }
    );
    assert_eq!(
        run("kill c1 9 -a").1,
        Command::Kill {
            id: "c1".to_owned(),
            signal: Some("9".to_owned()),
            all: true
        }
    );
    assert_eq!(
        run("delete --force c1").1,
        Command::Delete {
            id: "c1".to_owned(),
            force: true
        }
    );
    assert_eq!(
        run("ps --format json c1").1,
        Command::Ps {
            id: "c1".to_owned(),
            format: Format::Json
        }
    );
    assert_eq!(
        run("update --resources - c1").1,
        Command::Update {
            id: "c1".to_owned(),
            resources: "-".to_owned()
        }
    );
    assert_eq!(
        run("update -r /tmp/r.json -- c1").1,
        Command::Update {
            id: "c1".to_owned(),
            resources: "/tmp/r.json".to_owned()
        }
    );
    assert_eq!(
        run("list -f json -q").1,
        Command::List {
            format: Format::Json
        }
    );
    assert_eq!(
        run("list --format whatever").1,
        Command::List {
            format: Format::Table
        }
    );
    assert!(error("ps --format yaml c1").contains("table or json"));
    assert!(error("update c1").contains("--resources"));
    assert!(error("kill c1 KILL extra").contains("kill takes"));
    assert!(error("start").contains("start takes one container id"));
}

#[test]
fn unknown_flags_and_commands_are_refused() {
    assert_eq!(
        error("--criu /x create c1"),
        "flag provided but not defined: --criu"
    );
    assert_eq!(
        error("--rootless=true create c1"),
        "flag provided but not defined: --rootless"
    );
    assert_eq!(
        error("create --nope c1"),
        "flag provided but not defined: --nope"
    );
    assert_eq!(
        error("start --all c1"),
        "flag provided but not defined: --all"
    );
    for command in [
        "checkpoint",
        "features",
        "run",
        "spec",
        "events",
        "restore",
        "nope",
    ] {
        let text = error(&format!("{command} c1"));
        assert!(
            text.starts_with(&format!("unknown command \"{command}\"")),
            "{text}"
        );
        assert!(text.contains("create, start, state"), "{text}");
    }
    assert!(error("").starts_with("no command"));
    assert!(error("--root").contains("flag needs an argument: --root"));
    assert!(error("--log-format xml state c1").contains("--log-format"));
    assert!(error("--debug=maybe state c1").contains("invalid boolean"));
    assert!(error("create --preserve-fds x c1").contains("--preserve-fds"));
}

#[test]
fn help_before_and_after_a_command() {
    let general = printed("--help");
    assert!(general.contains("commands:"));
    assert!(!general.contains("__keeper"));
    assert_eq!(printed("-h create c1"), general);
    assert_eq!(printed("help"), general);
    let create = printed("create --help");
    assert!(create.contains("--bundle"));
    assert_eq!(printed("help create"), create);
    assert_eq!(printed("create c1 -h"), create);
    assert!(error("help __keeper").contains("unknown command"));
    let version = printed("--version");
    assert!(version.starts_with("agentrun-sentry-oci "));
    assert!(version.ends_with("spec: 1.2.0\n"));
    assert_eq!(printed("-v"), version);
    assert_eq!(printed("version"), version);
}

#[test]
fn a_lone_dash_is_an_operand() {
    assert_eq!(run("state -").1, Command::State { id: "-".to_owned() });
}

#[test]
fn debug_takes_exactly_one_mode() {
    assert_eq!(
        run("debug --threads c1").1,
        Command::Debug {
            id: "c1".to_owned(),
            mode: DebugMode::Threads
        }
    );
    assert_eq!(
        run("debug --log --lines 5 c1").1,
        Command::Debug {
            id: "c1".to_owned(),
            mode: DebugMode::Log { lines: 5 }
        }
    );
    assert_eq!(
        run("debug --log c1").1,
        Command::Debug {
            id: "c1".to_owned(),
            mode: DebugMode::Log { lines: 200 }
        }
    );
    assert_eq!(
        run("debug --stacks --symbols /s c1").1,
        Command::Debug {
            id: "c1".to_owned(),
            mode: DebugMode::Stacks {
                symbols: Some(PathBuf::from("/s"))
            }
        }
    );
    assert_eq!(
        run("debug --call-metrics latency c1").1,
        Command::Debug {
            id: "c1".to_owned(),
            mode: DebugMode::CallMetrics { switches: 2 }
        }
    );
    assert_eq!(
        run("debug --call-metrics=calls,latency c1").1,
        Command::Debug {
            id: "c1".to_owned(),
            mode: DebugMode::CallMetrics { switches: 3 }
        }
    );
    assert!(error("debug c1").contains("exactly one"));
    assert!(error("debug --threads --health c1").contains("exactly one"));
    assert!(error("debug --health --lines 3 c1").contains("--lines goes with --log"));
    assert!(error("debug --log --symbols x c1").contains("--symbols goes with --stacks"));
    assert!(error("debug --call-metrics nope c1").contains("--call-metrics"));
}

#[test]
fn the_internal_commands() {
    assert_eq!(
        run("--root /r __exec-proxy --process /p --ready-fd 5 --console-socket /s c1").1,
        Command::ExecProxy(ProxyArgs {
            id: "c1".to_owned(),
            process: PathBuf::from("/p"),
            console_socket: Some(PathBuf::from("/s")),
            ready_fd: Some(5),
        })
    );
    assert_eq!(
        run("__keeper --ready-fd 3").1,
        Command::Keeper { ready_fd: Some(3) }
    );
    assert!(error("__keeper --ready-fd -3").contains("--ready-fd"));
}
