use std::time::Duration;

use agentrun_internal_api::models as internal;
use serde_json::json;

use super::{Waited, allowance, build_calls, build_time, take_wait};

const MINUTE: Duration = Duration::from_secs(60);

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// An application ready within `ready` seconds, with what `more` adds to its declaration.
fn application(ready: u32, more: &serde_json::Value) -> internal::TemplateStart {
    let mut start = json!({
        "argv": ["/bin/app"],
        "env": {},
        "readiness": {"probe": {"kind": "exec", "argv": ["/bin/ready"]}, "period_ms": 1_000,
            "timeout_secs": ready},
    });
    for (name, value) in more.as_object().unwrap() {
        start[name] = value.clone();
    }
    serde_json::from_value(start).unwrap()
}

fn hook(mode: &str, timeout_ms: u32) -> serde_json::Value {
    json!({"after_restore": {"action": {"kind": "exec", "argv": ["/bin/hook"]}, "mode": mode,
        "on_failure": "abort", "timeout_ms": timeout_ms}})
}

#[test]
fn a_boot_adds_the_readiness_of_its_application() {
    let none = json!({});
    for (application, restart, more) in [
        (None, false, 0),
        (Some(application(120, &none)), false, 120),
        // A boot starts the application once, whatever the caller asks of it.
        (Some(application(120, &none)), true, 120),
        // No hook runs after a boot.
        (
            Some(application(30, &json!({"hooks": hook("sync", 5_000)}))),
            false,
            30,
        ),
        (Some(application(1_800, &none)), false, 1_800),
    ] {
        let allowed = allowance(application.as_ref(), true, restart);
        assert_eq!(allowed, secs(more), "{application:?}");
    }
}

#[test]
fn a_builds_lifetime_has_its_first_calls_twice() {
    assert_eq!(build_calls(None), Duration::ZERO);
    let ready = application(30, &json!({}));
    assert_eq!(build_calls(Some(&ready)), secs(60));
    let prime = json!({"prime": [
        {"argv": ["/bin/a"], "timeout_ms": 20_000},
        {"argv": ["/bin/b"], "timeout_ms": 5_000},
    ]});
    assert_eq!(build_calls(Some(&application(30, &prime))), secs(110));
    // Its hook before the capture runs in the build's guest alone.
    let hooked = json!({"hooks": {"before_checkpoint": {
        "action": {"kind": "exec", "argv": ["/bin/flush"]},
        "mode": "sync", "on_failure": "abort", "timeout_ms": 40_000,
    }}});
    assert_eq!(build_calls(Some(&application(30, &hooked))), secs(100));
}

#[test]
fn a_builds_budget_has_the_readiness_time() {
    let slow = application(300, &json!({}));
    assert_eq!(build_time(MINUTE, Some(&slow)), secs(360));
    assert_eq!(build_time(MINUTE, None), MINUTE);
    // The longest a cell and a template may ask for together is within what a node takes.
    let longest = application(1_800, &json!({}));
    assert_eq!(build_time(secs(1_800), Some(&longest)), secs(3_600));
}

#[test]
fn a_restore_adds_its_hook_and_a_restart() {
    let stop = json!({"argv": ["/bin/stop"], "timeout_ms": 10_000});
    for (application, restart, more) in [
        (None, false, 0),
        (Some(application(120, &json!({}))), false, 0),
        (
            Some(application(30, &json!({"hooks": hook("sync", 30_000)}))),
            false,
            40,
        ),
        (
            Some(application(30, &json!({"hooks": hook("async", 30_000)}))),
            false,
            0,
        ),
        // The stop, the readiness and the grace of what is killed.
        (
            Some(application(30, &json!({"stop": stop.clone()}))),
            true,
            60,
        ),
        (
            Some(application(
                30,
                &json!({"stop": stop, "hooks": hook("sync", 5_000)}),
            )),
            true,
            75,
        ),
        // Never more than the longest restart a node runs.
        (
            Some(application(
                1_800,
                &json!({"stop": {"argv": ["/bin/stop"], "timeout_ms": 600_000}}),
            )),
            true,
            1_860,
        ),
    ] {
        let allowed = allowance(application.as_ref(), false, restart);
        assert_eq!(allowed, secs(more), "{application:?}");
    }
}

#[test]
fn a_plain_take_has_a_quarter_and_a_restart_all() {
    let none = Duration::ZERO;
    assert_eq!(take_wait(secs(4), none, false), secs(1));
    assert_eq!(take_wait(MINUTE, none, false), secs(3));
    assert_eq!(take_wait(MINUTE, secs(15), false), secs(18));
    assert_eq!(take_wait(secs(10), secs(15), false), secs(10));
    assert_eq!(take_wait(MINUTE, none, true), MINUTE);
}

#[tokio::test(start_paused = true)]
async fn a_wait_counts_from_its_beginning_whatever_it_becomes() {
    let waited = Waited::begin(MINUTE);
    tokio::time::advance(secs(10)).await;
    assert_eq!(waited.left(), secs(50));
    assert_eq!(waited.share(), secs(25));
    let longer = waited.of(secs(180));
    assert_eq!((longer.spent(), longer.left()), (secs(10), secs(170)));
    tokio::time::advance(secs(200)).await;
    assert_eq!(longer.left(), Duration::ZERO);
    assert_eq!(longer.share(), Duration::ZERO);
}
