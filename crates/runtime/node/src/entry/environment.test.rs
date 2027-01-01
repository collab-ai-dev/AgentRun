#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_node_store::NodeState;

use super::{
    ApplicationRestartRequest, EnvironmentChange, EnvironmentUpdate, check_entries, environment_of,
};
use crate::subsystems::EnvironmentMode;
use crate::testing::{FakeNode, mutation, sandbox};
use crate::{EngineError, PauseRequest, StartOptions};

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn update(
    epoch: &str,
    revision: u64,
    change: EnvironmentChange,
    entries: &[(&str, &str)],
    remove: &[&str],
) -> EnvironmentUpdate {
    EnvironmentUpdate {
        mutation: mutation(),
        expected_epoch: epoch.to_owned(),
        expected_revision: revision,
        change,
        entries: map(entries),
        remove: remove.iter().map(|name| (*name).to_owned()).collect(),
        reader_gid: None,
    }
}

/// A sandbox created with `environment` and the memory guard's early kills off.
fn create_with(node: &FakeNode, environment: &[(&str, &str)]) -> agentrun_identity::SandboxId {
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            StartOptions {
                environment: map(environment),
                early_kill: Some(false),
                ..StartOptions::default()
            },
        )
        .unwrap();
    id
}

#[test]
fn a_create_delivers_its_environment_and_guard_and_the_row_keeps_names_not_values() {
    let node = FakeNode::new();
    let id = create_with(&node, &[("TOKEN", "secret"), ("MODE", "a")]);
    let row = node.engine().get(id).unwrap();
    let view = environment_of(row.entry()).unwrap().unwrap();
    assert_eq!(view.revision, 1);
    assert_eq!(view.names, vec!["MODE".to_owned(), "TOKEN".to_owned()]);
    assert!(view.agent_applied && view.file_applied);
    let section = serde_json::to_string(&row.entry().record.environment).unwrap();
    assert!(!section.contains("secret"), "no value is kept: {section}");
    let script = node.guest.script.lock();
    assert_eq!(script.guards, vec![(id, false)]);
    assert_eq!(
        script.environments[&id].2,
        map(&[("TOKEN", "secret"), ("MODE", "a")])
    );
    drop(script);
    // A create that names neither delivers nothing.
    let bare = node.create();
    assert!(
        environment_of(node.engine().get(bare).unwrap().entry())
            .unwrap()
            .is_none()
    );
    assert!(node.guest.script.lock().guards.len() == 1);
}

#[test]
fn an_update_names_the_version_it_read_and_delivers_the_next() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = create_with(&node, &[("A", "1"), ("B", "2")]);
    let read = engine.environment(id).unwrap();
    // A stale version is refused and changes nothing.
    assert!(matches!(
        engine.update_environment(
            id,
            update(
                &read.epoch,
                read.revision + 7,
                EnvironmentChange::Replace,
                &[],
                &[]
            )
        ),
        Err(EngineError::Conflict { .. })
    ));
    // A patch merges and removes.
    let patch = update(
        &read.epoch,
        read.revision,
        EnvironmentChange::Patch,
        &[("C", "3"), ("A", "")],
        &["B"],
    );
    let patched = engine.update_environment(id, patch.clone()).unwrap();
    assert_eq!(patched.revision, read.revision + 1);
    assert_eq!(patched.names, vec!["A".to_owned(), "C".to_owned()]);
    assert_eq!(
        node.guest.script.lock().environments[&id].2,
        map(&[("A", ""), ("C", "3")]),
        "an empty string is a value, not a removal"
    );
    // A replay answers the recorded version; another body under the key is a conflict.
    assert_eq!(
        engine.update_environment(id, patch.clone()).unwrap(),
        patched
    );
    let mut other = patch;
    other.mutation.digest = agentrun_identity::SemanticDigest::of_bytes(b"other");
    assert!(matches!(
        engine.update_environment(id, other),
        Err(EngineError::IdempotencyConflict { .. })
    ));
    // A merge with nothing removed is a merge.
    let merged = engine
        .update_environment(
            id,
            update(
                &patched.epoch,
                patched.revision,
                EnvironmentChange::Patch,
                &[("D", "4")],
                &[],
            ),
        )
        .unwrap();
    assert_eq!(merged.names.len(), 3);
    assert_eq!(
        node.guest.script.lock().deliveries.last().unwrap().2,
        EnvironmentMode::Merge
    );
    // A replace supplies the whole map.
    let replaced = engine
        .update_environment(
            id,
            update(
                &merged.epoch,
                merged.revision,
                EnvironmentChange::Replace,
                &[("ONLY", "x")],
                &[],
            ),
        )
        .unwrap();
    assert_eq!(replaced.names, vec!["ONLY".to_owned()]);
    assert_eq!(engine.environment(id).unwrap(), replaced);
}

#[test]
fn a_bad_map_or_a_paused_sandbox_is_refused_without_waking() {
    let node = FakeNode::new();
    let engine = node.engine();
    assert!(check_entries(&map(&[("1BAD", "x")])).is_err());
    assert!(check_entries(&map(&[("GOOD_1", "x")])).is_ok());
    assert!(check_entries(&map(&[("NUL", "a\0b")])).is_err());
    let many: BTreeMap<String, String> =
        (0..129).map(|i| (format!("N{i}"), String::new())).collect();
    assert!(check_entries(&many).is_err());
    let big = map(&[("BIG", &"x".repeat(40_000))]);
    assert!(check_entries(&big).is_err());
    let id = node.create();
    let read = engine.environment(id).unwrap();
    assert_eq!(
        read.revision, 0,
        "a guest no start delivered to holds revision 0"
    );
    engine
        .pause(
            id,
            PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    let refused = engine.update_environment(
        id,
        update(
            &read.epoch,
            read.revision,
            EnvironmentChange::Replace,
            &[],
            &[],
        ),
    );
    assert!(
        matches!(refused, Err(EngineError::Conflict { .. })),
        "{refused:?}"
    );
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
    assert!(engine.application(id).is_err());
}

#[test]
fn a_restart_answers_ready_or_failed_and_replays_its_outcome() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = create_with(&node, &[("A", "1")]);
    let environment = engine.environment(id).unwrap();
    let before = engine.application(id).unwrap();
    // The first launch the guest reports running passed the node's check: it reads ready.
    assert_eq!(before.phase, "ready");
    let restart = ApplicationRestartRequest {
        mutation: mutation(),
        expected_epoch: environment.epoch.clone(),
        expected_revision: environment.revision,
        expected_generation: before.generation,
        timeout: Some(Duration::from_secs(5)),
    };
    let ready = engine.restart_application(id, restart.clone()).unwrap();
    assert_eq!(ready.phase, "ready");
    assert_eq!(ready.generation, before.generation + 1);
    // The identical retry answers the recorded outcome and restarts nothing again.
    let restarts = node.guest.script.lock().restarts.len();
    assert_eq!(engine.restart_application(id, restart).unwrap(), ready);
    assert_eq!(node.guest.script.lock().restarts.len(), restarts);
    // A restart under an older environment version is refused.
    let stale = ApplicationRestartRequest {
        mutation: mutation(),
        expected_epoch: environment.epoch.clone(),
        expected_revision: environment.revision + 1,
        expected_generation: ready.generation,
        timeout: None,
    };
    assert!(matches!(
        engine.restart_application(id, stale),
        Err(EngineError::Conflict { .. })
    ));
    // A readiness check that fails answers `failed`.
    node.guest.script.lock().fail_readiness.push(id);
    let failed = engine
        .restart_application(
            id,
            ApplicationRestartRequest {
                mutation: mutation(),
                expected_epoch: environment.epoch,
                expected_revision: environment.revision,
                expected_generation: ready.generation,
                timeout: Some(Duration::from_millis(100)),
            },
        )
        .unwrap();
    assert_eq!(failed.phase, "failed");
    assert!(failed.failure.is_some());
    let row = engine.get(id).unwrap();
    assert!(row.entry().record.application.is_some());
}

#[test]
fn an_update_that_names_a_reader_group_delivers_it_and_the_row_keeps_it() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = create_with(&node, &[("A", "1")]);
    let read = engine.environment(id).unwrap();
    assert_eq!(read.reader_gid, None);
    let mut asked = update(
        &read.epoch,
        read.revision,
        EnvironmentChange::Replace,
        &[("A", "2")],
        &[],
    );
    asked.reader_gid = Some(1_001);
    let updated = engine.update_environment(id, asked).unwrap();
    assert_eq!(updated.reader_gid, Some(1_001));
    assert_eq!(engine.environment(id).unwrap().reader_gid, Some(1_001));
}

#[test]
fn the_longest_restart_is_what_the_guest_and_the_control_plane_may_ask() {
    let longest = u64::try_from(super::MAX_RESTART.as_millis()).unwrap();
    let id = "0190f1e2d3c47a5b8c6d00000001b13f";
    let taken = |ms: u64| {
        let mut body = serde_json::json!({
            "expected_epoch": id, "expected_revision": 1, "expected_generation": 1
        });
        let mut guest = body.clone();
        guest["wait_ms"] = ms.into();
        body["operation_id"] = id.into();
        body["timeout_ms"] = ms.into();
        let schema = "RestartApplicationRequest";
        let guest = agentrun_guest_wire::operations::validate::validate(schema, &guest);
        let control = agentrun_internal_api::validate::validate(schema, &body);
        [guest.unwrap().is_ok(), control.unwrap().is_ok()]
    };
    assert_eq!(taken(longest), [true, true]);
    assert_eq!(taken(longest + 1), [false, false]);
}

fn restart_of(node: &FakeNode, id: agentrun_identity::SandboxId) -> ApplicationRestartRequest {
    let environment = node.engine().environment(id).unwrap();
    ApplicationRestartRequest {
        mutation: mutation(),
        expected_epoch: environment.epoch,
        expected_revision: environment.revision,
        expected_generation: node.engine().application(id).unwrap().generation,
        timeout: Some(Duration::from_secs(5)),
    }
}

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// The guest may be between two applications: nothing captures it until the outcome is read, or
/// until the restart's own limit is over.
#[test]
fn nothing_captures_a_guest_whose_restart_lost_its_answer_until_its_outcome_is_known() {
    for retried in [true, false] {
        let node = FakeNode::new();
        let engine = node.engine();
        let id = create_with(&node, &[("A", "1")]);
        let restart = restart_of(&node, id);
        node.guest.script.lock().lose_replacements = 1;
        engine.restart_application(id, restart.clone()).unwrap_err();
        let conflicts = |result: Result<(), EngineError>| {
            let error = result.unwrap_err();
            assert!(matches!(error, EngineError::Conflict { .. }), "{error}");
        };
        conflicts(engine.pause(id, pause()).map(drop));
        conflicts(
            engine
                .restart_application(id, restart_of(&node, id))
                .map(drop),
        );
        // Another digest under its operation is no retry of it.
        let mut other = restart.clone();
        other.mutation.digest = mutation().digest;
        assert!(matches!(
            engine.restart_application(id, other),
            Err(EngineError::IdempotencyConflict { .. })
        ));
        if retried {
            let outcome = engine.restart_application(id, restart.clone()).unwrap();
            assert_eq!(outcome.phase, "ready");
            assert_eq!(engine.restart_application(id, restart).unwrap(), outcome);
        } else {
            node.clock.advance(14_000);
            conflicts(engine.pause(id, pause()).map(drop));
            node.clock.advance(1_001);
        }
        assert_eq!(node.guest.script.lock().restarts.len(), 1);
        let paused = engine.pause(id, pause()).unwrap();
        assert_eq!(paused.state(), NodeState::Paused);
    }
}

/// A restart that failed its check and one that the guest refused have an outcome; and a kill
/// waits for none.
#[test]
fn a_restart_that_failed_or_was_refused_holds_up_no_capture_and_one_without_outcome_no_kill() {
    let node = FakeNode::new();
    let engine = node.engine();
    let failed = create_with(&node, &[("A", "1")]);
    node.guest.script.lock().fail_readiness.push(failed);
    let restart = restart_of(&node, failed);
    let answer = engine.restart_application(failed, restart).unwrap();
    assert_eq!(answer.phase, "failed");
    engine.pause(failed, pause()).unwrap();

    let refused = create_with(&node, &[("A", "1")]);
    let mut stale = restart_of(&node, refused);
    stale.expected_generation += 1;
    engine.restart_application(refused, stale).unwrap_err();
    let row = engine.get(refused).unwrap();
    assert!(row.entry().record.application.is_none());
    engine.pause(refused, pause()).unwrap();

    let killed = create_with(&node, &[("A", "1")]);
    node.guest.script.lock().lose_replacements = 1;
    let restart = restart_of(&node, killed);
    engine.restart_application(killed, restart).unwrap_err();
    engine.kill(killed, mutation()).unwrap();
}
