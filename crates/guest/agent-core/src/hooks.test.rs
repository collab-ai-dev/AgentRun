use std::collections::BTreeMap;

use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::{ExecHookAction, ExpiryHookAbort, HttpHookAction};

use super::*;

fn hook(mode: HookMode, on_failure: HookFailure, timeout_ms: u32) -> Hook {
    Hook {
        action: HookAction::Exec(ExecHookAction {
            argv: vec!["true".to_string()],
        }),
        mode,
        on_failure,
        timeout_ms,
        on_expiry_abort: None,
    }
}

fn set(before: Option<Hook>, after: Option<Hook>) -> SetHooksRequest {
    SetHooksRequest {
        run_as: None,
        cwd: Some("/app".to_string()),
        env: BTreeMap::from([("A".to_string(), "1".to_string())]),
        before_checkpoint: before,
        after_restore: after,
    }
}

fn refused(request: &SetHooksRequest) -> String {
    let error = check_set(request).unwrap_err();
    assert_eq!(error.code, AgentErrorCode::InvalidRequest);
    error.message
}

#[test]
fn a_set_within_the_points_rules_is_taken() {
    let mut before = hook(HookMode::Sync, HookFailure::Abort, 600_000);
    before.on_expiry_abort = Some(ExpiryHookAbort::FilesystemOnly);
    let after = hook(HookMode::Async, HookFailure::Ignore, 60_000);
    check_set(&set(Some(before), Some(after))).unwrap();
    check_set(&set(None, None)).unwrap();
}

#[test]
fn a_set_that_breaks_the_points_rules_is_refused() {
    let async_abort = hook(HookMode::Async, HookFailure::Abort, 1000);
    assert!(refused(&set(None, Some(async_abort))).contains("async"));
    let async_before = hook(HookMode::Async, HookFailure::Ignore, 1000);
    assert!(refused(&set(Some(async_before), None)).contains("sync"));
    let long_after = hook(HookMode::Sync, HookFailure::Ignore, 60_001);
    assert!(refused(&set(None, Some(long_after))).contains("after_restore"));
    let mut expiry_ignore = hook(HookMode::Sync, HookFailure::Ignore, 1000);
    expiry_ignore.on_expiry_abort = Some(ExpiryHookAbort::Kill);
    assert!(refused(&set(Some(expiry_ignore), None)).contains("on_expiry_abort"));
    let mut expiry_after = hook(HookMode::Sync, HookFailure::Abort, 1000);
    expiry_after.on_expiry_abort = Some(ExpiryHookAbort::Kill);
    assert!(refused(&set(None, Some(expiry_after))).contains("on_expiry_abort"));
}

#[test]
fn a_set_with_a_nul_is_refused() {
    let mut nul = set(None, None);
    nul.cwd = Some("/a\0b".to_string());
    refused(&nul);
    let mut env = set(None, None);
    env.env.insert("A=B".to_string(), "x".to_string());
    refused(&env);
    let mut argv = hook(HookMode::Sync, HookFailure::Ignore, 1000);
    argv.action = HookAction::Exec(ExecHookAction {
        argv: vec!["a\0".to_string()],
    });
    refused(&set(Some(argv), None));
}

#[test]
fn the_points_follow_the_set() {
    let hooks = Hooks::default();
    assert_eq!(
        hooks.points(),
        HookPoints {
            before_checkpoint: Some(false),
            after_restore: Some(false),
        }
    );
    let http = Hook {
        action: HookAction::Http(HttpHookAction {
            port: 8080,
            path: "/hook".to_string(),
        }),
        ..hook(HookMode::Sync, HookFailure::Ignore, 1000)
    };
    hooks.set(set(Some(http), None));
    assert_eq!(
        hooks.points(),
        HookPoints {
            before_checkpoint: Some(true),
            after_restore: Some(false),
        }
    );
}

fn run(point: HookPoint, outcome: HookOutcome, at: u64) -> HookRun {
    HookRun {
        point,
        reason: HookReason::Checkpoint,
        outcome,
        at_unix_ms: at,
        duration_ms: 1,
    }
}

#[test]
fn the_last_eight_runs_of_each_point_are_kept() {
    let hooks = Hooks::default();
    assert_eq!(hooks.latest(), None);
    for at in 0..10 {
        hooks.record(run(HookPoint::BeforeCheckpoint, HookOutcome::Passed, at));
    }
    let seq = hooks.record(run(HookPoint::AfterRestore, HookOutcome::Started, 50));
    let kept = hooks.runs(HookPoint::BeforeCheckpoint);
    assert_eq!(kept.len(), KEPT_RUNS);
    assert_eq!(kept[0].at_unix_ms, 2);
    hooks.update(HookPoint::AfterRestore, seq, HookOutcome::Failed, 7);
    let latest = hooks.latest().unwrap();
    assert_eq!(latest.len(), 2);
    assert_eq!(latest[0].at_unix_ms, 9);
    assert_eq!(latest[1].outcome, HookOutcome::Failed);
    assert_eq!(latest[1].duration_ms, 7);
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

#[test]
fn a_restore_keeps_the_hold_for_the_counterpart_alone() {
    let hooks = Hooks::default();
    let after = hook(HookMode::Sync, HookFailure::Ignore, 1000);
    // Without a counterpart the restore ends the hold.
    hooks.hold(1, soon());
    assert!(hooks.check_holds().held);
    hooks.restored();
    assert!(!hooks.check_holds().held);
    // With one it stands until that ran, however long the guest waits for it.
    hooks.set(set(None, Some(after)));
    hooks.hold(2, soon());
    hooks.restored();
    assert!(hooks.hold.lock().unwrap().until.is_none());
    assert!(hooks.release(3) && !hooks.check_holds().held);
    // A hold that was over at the capture does not come back.
    hooks.hold(4, Instant::now());
    hooks.restored();
    assert!(!hooks.check_holds().held);
}

#[test]
fn an_older_counterpart_does_not_end_the_hold_of_a_newer_capture() {
    let hooks = Hooks::default();
    hooks.hold(1, soon());
    hooks.hold_on(2, Instant::now());
    assert!(hooks.check_holds().held, "it keeps what holds longer");
    hooks.hold(3, soon());
    assert!(!hooks.release(2));
    assert!(hooks.check_holds().held);
    assert!(hooks.release(4));
    assert!(!hooks.release(4), "nothing is left");
}

#[test]
fn a_key_stands_for_a_run_of_one_restore() {
    let hooks = Hooks::default();
    let key = IdempotencyKey::try_from("k".repeat(IdempotencyKey::MAX_BYTES)).unwrap();
    let first = hooks.key_of(&key).unwrap();
    assert_eq!(hooks.key_of(&key).unwrap(), first);
    hooks.restored();
    assert_ne!(hooks.key_of(&key).unwrap(), first);
}

#[test]
fn a_hold_past_its_bound_holds_nothing() {
    let hooks = Hooks::default();
    hooks.hold(1, Instant::now());
    assert!(!hooks.check_holds().held);
}

#[test]
fn the_stderr_tail_keeps_whole_characters_of_the_end() {
    assert_eq!(tail_text(b""), None);
    let long = "é".repeat(STDERR_TAIL);
    let tail = tail_text(long.as_bytes()).unwrap();
    assert!(tail.len() <= STDERR_TAIL);
    assert!(tail.chars().all(|c| c == 'é'));
}

#[tokio::test]
async fn a_status_line_reads_as_its_code() {
    let mut ok: &[u8] = b"HTTP/1.1 204 No Content\r\n";
    assert_eq!(status_of(&mut ok).await, Ok(204));
    let mut bad: &[u8] = b"SSH-2.0-x";
    assert!(status_of(&mut bad).await.unwrap_err().contains("no HTTP"));
    let mut short: &[u8] = b"HTTP/1.0 5";
    assert!(status_of(&mut short).await.is_err());
}
