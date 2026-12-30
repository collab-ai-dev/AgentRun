use serde_json::{Value, json};

use super::*;

/// A start that declares everything, each number at its last good value.
fn full() -> Value {
    json!({
        "argv": ["/usr/bin/server", "--port", "8080"],
        "env": {"MODE": "prod"},
        "environment_reader_gid": 4_294_967_294u64,
        "cwd": "/srv", "user": "app",
        "stop": {"argv": ["/usr/bin/stop"], "timeout_ms": 60_000},
        "dev_shm_mib": 1_048_576,
        "readiness": {
            "probe": {"kind": "http", "port": 65_535, "path": "/ready"},
            "period_ms": 60_000, "timeout_secs": 1_800,
        },
        "restart": "always",
        "liveness": {
            "probe": {"kind": "tcp", "port": 1},
            "period_ms": 600_000, "timeout_ms": 60_000, "failure_threshold": 100,
            "initial_delay_ms": 3_600_000,
        },
        "hooks": {
            "before_checkpoint": {
                "action": {"kind": "exec", "argv": ["/usr/bin/flush"]},
                "mode": "sync", "on_failure": "abort", "timeout_ms": 600_000,
                "on_expiry_abort": "kill",
            },
            "after_restore": {
                "action": {"kind": "http", "port": 80, "path": "/warm"},
                "mode": "async", "on_failure": "ignore", "timeout_ms": 60_000,
            },
        },
        "prime": [
            {"argv": ["/usr/bin/warm"], "timeout_ms": 599_900},
            {"argv": ["/usr/bin/warm", "more"], "timeout_ms": 100},
        ],
        "sentry": true,
        "sentry_options": {"cpu_mitigations": true, "indirect_branch_barrier": true},
    })
}

fn check(start: &Value) -> Result<()> {
    check_template_start(&serde_json::from_value(start.clone()).unwrap())
}

/// `full` with the value at `pointer`, a JSON pointer, set to `value`; `null` leaves it out.
fn with(pointer: &str, value: Value) -> Value {
    let mut start = full();
    let (parent, name) = pointer.rsplit_once('/').unwrap();
    let parent = start.pointer_mut(parent).unwrap().as_object_mut().unwrap();
    match value {
        Value::Null => parent.remove(name),
        value => parent.insert(name.to_owned(), value),
    };
    start
}

#[test]
fn each_rule_of_a_start_has_its_last_good_and_its_first_bad_value() {
    check(&full()).unwrap();
    let long = "x".repeat(4_096);
    let good = [
        ("/argv", json!(vec!["a"; 256])),
        ("/argv", json!([long])),
        ("/environment_reader_gid", json!(0)),
        ("/stop/timeout_ms", json!(100)),
        ("/dev_shm_mib", json!(1)),
        ("/readiness/period_ms", json!(100)),
        ("/readiness/timeout_secs", json!(1)),
        (
            "/readiness/probe",
            json!({"kind": "exec", "argv": ["true"]}),
        ),
        ("/readiness/probe", json!({"kind": "tcp", "port": 65_535})),
        ("/restart", json!("on_failure")),
        ("/liveness/period_ms", json!(60_000)),
        ("/liveness/timeout_ms", json!(100)),
        ("/liveness/failure_threshold", json!(1)),
        ("/liveness", Value::Null),
        ("/hooks/before_checkpoint/timeout_ms", json!(100)),
        ("/hooks/after_restore/timeout_ms", json!(100)),
        ("/hooks/after_restore/mode", json!("sync")),
        ("/hooks", Value::Null),
        ("/prime", Value::Null),
        ("/prime", json!([{"argv": ["a"], "timeout_ms": 600_000}])),
        (
            "/prime",
            json!(vec![json!({"argv": ["a"], "timeout_ms": 18_750}); 32]),
        ),
        ("/sentry_options", json!({})),
    ];
    for (pointer, value) in good {
        check(&with(pointer, value.clone())).unwrap_or_else(|e| panic!("{pointer} {value}: {e}"));
    }
    let bad = [
        ("/argv", json!([]), "start.argv"),
        ("/argv", json!(["a", ""]), "start.argv"),
        ("/argv", json!(["a\0"]), "start.argv"),
        ("/argv", json!([format!("{long}x")]), "start.argv"),
        ("/argv", json!(vec!["a"; 257]), "start.argv"),
        ("/env", json!({"1A": "x"}), "1A"),
        (
            "/env",
            json!({"AGENTRUN_INTERNAL_A": "x"}),
            "AGENTRUN_INTERNAL_A",
        ),
        ("/env", json!({"A": "x\0"}), "\"A\""),
        (
            "/environment_reader_gid",
            json!(4_294_967_295u64),
            "environment_reader_gid",
        ),
        ("/cwd", json!("/a\0"), "start.cwd"),
        ("/user", json!("a\0"), "start.user"),
        ("/stop/argv", json!([]), "start.stop.argv"),
        ("/prime", json!([]), "start.prime"),
        (
            "/prime",
            json!(vec![json!({"argv": ["a"], "timeout_ms": 100}); 33]),
            "start.prime",
        ),
        (
            "/prime",
            json!([{"argv": [], "timeout_ms": 100}]),
            "start.prime.argv",
        ),
        (
            "/prime",
            json!([{"argv": ["a"], "timeout_ms": 99}]),
            "start.prime.timeout_ms",
        ),
        (
            "/prime",
            json!([{"argv": ["a"], "timeout_ms": 600_001}]),
            "start.prime.timeout_ms",
        ),
        (
            "/prime",
            json!(vec![json!({"argv": ["a"], "timeout_ms": 300_001}); 2]),
            "commands together",
        ),
        ("/stop/timeout_ms", json!(99), "start.stop.timeout_ms"),
        ("/stop/timeout_ms", json!(60_001), "start.stop.timeout_ms"),
        ("/dev_shm_mib", json!(0), "start.dev_shm_mib"),
        ("/dev_shm_mib", json!(1_048_577), "start.dev_shm_mib"),
        (
            "/readiness/period_ms",
            json!(99),
            "start.readiness.period_ms",
        ),
        (
            "/readiness/period_ms",
            json!(60_001),
            "start.readiness.period_ms",
        ),
        (
            "/readiness/timeout_secs",
            json!(0),
            "start.readiness.timeout_secs",
        ),
        (
            "/readiness/timeout_secs",
            json!(1_801),
            "start.readiness.timeout_secs",
        ),
        (
            "/readiness/probe",
            json!({"kind": "exec", "argv": []}),
            "start.readiness.probe.argv",
        ),
        (
            "/readiness/probe",
            json!({"kind": "tcp", "port": 0}),
            "start.readiness.probe.port",
        ),
        (
            "/readiness/probe/port",
            json!(65_536),
            "start.readiness.probe.port",
        ),
        (
            "/readiness/probe/path",
            json!("ready"),
            "start.readiness.probe.path",
        ),
        (
            "/readiness/probe/path",
            json!("/a b"),
            "start.readiness.probe.path",
        ),
        (
            "/readiness/probe/path",
            json!("/\u{e9}"),
            "start.readiness.probe.path",
        ),
        ("/restart", json!("never"), "start.liveness"),
        ("/restart", Value::Null, "start.liveness"),
        (
            "/liveness/period_ms",
            json!(999),
            "start.liveness.period_ms",
        ),
        (
            "/liveness/period_ms",
            json!(600_001),
            "start.liveness.period_ms",
        ),
        // Longer than its period.
        (
            "/liveness/period_ms",
            json!(59_999),
            "start.liveness.timeout_ms",
        ),
        (
            "/liveness/timeout_ms",
            json!(99),
            "start.liveness.timeout_ms",
        ),
        (
            "/liveness/timeout_ms",
            json!(60_001),
            "start.liveness.timeout_ms",
        ),
        (
            "/liveness/failure_threshold",
            json!(0),
            "start.liveness.failure_threshold",
        ),
        (
            "/liveness/failure_threshold",
            json!(101),
            "start.liveness.failure_threshold",
        ),
        (
            "/liveness/initial_delay_ms",
            json!(3_600_001),
            "start.liveness.initial_delay_ms",
        ),
        (
            "/hooks/before_checkpoint/mode",
            json!("async"),
            "start.hooks.before_checkpoint.mode",
        ),
        (
            "/hooks/before_checkpoint/timeout_ms",
            json!(600_001),
            "start.hooks.before_checkpoint.timeout_ms",
        ),
        // It aborts an expiry though its failure is ignored.
        (
            "/hooks/before_checkpoint/on_failure",
            json!("ignore"),
            "start.hooks.before_checkpoint.on_expiry_abort",
        ),
        (
            "/hooks/before_checkpoint/action",
            json!({"kind": "exec", "argv": [""]}),
            "start.hooks.before_checkpoint.action.argv",
        ),
        (
            "/hooks/after_restore/timeout_ms",
            json!(60_001),
            "start.hooks.after_restore.timeout_ms",
        ),
        (
            "/hooks/after_restore/on_failure",
            json!("abort"),
            "start.hooks.after_restore.mode",
        ),
        (
            "/hooks/after_restore/on_expiry_abort",
            json!("kill"),
            "start.hooks.after_restore.on_expiry_abort",
        ),
        (
            "/hooks/after_restore/action/path",
            json!("warm"),
            "start.hooks.after_restore.action.path",
        ),
        ("/sentry", json!(false), "start.sentry_options"),
        (
            "/sentry_options",
            json!({"indirect_branch_barrier": true}),
            "start.sentry_options.indirect_branch_barrier",
        ),
    ];
    for (pointer, value, named) in bad {
        let refused = check(&with(pointer, value.clone()))
            .expect_err(pointer)
            .to_string();
        assert!(refused.contains(named), "{pointer} {value}: {refused}");
    }
}

#[test]
fn a_start_is_at_most_what_every_create_of_its_version_can_carry() {
    let of = |bytes: usize| {
        let mut start = full();
        for (i, part) in [bytes / 3, bytes / 3, bytes - 2 * (bytes / 3)]
            .iter()
            .enumerate()
        {
            start["env"][format!("V{i}")] = json!("x".repeat(*part));
        }
        start
    };
    let size = |start: &Value| agentrun_identity::canon(start).unwrap().len();
    let room = TEMPLATE_START_BYTES_MAX - size(&of(0));
    assert_eq!(size(&of(room)), TEMPLATE_START_BYTES_MAX);
    check(&of(room)).unwrap();
    let refused = check(&of(room + 1)).unwrap_err().to_string();
    assert!(refused.contains("65,536"), "{refused}");
}
