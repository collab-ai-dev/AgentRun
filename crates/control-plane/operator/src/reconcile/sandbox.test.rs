use std::time::Duration;

use agentrun_api::models::{ErrorCode, SandboxState};
use serde_json::json;

use super::super::testkit::{World, record, refusal, rest, said};
use super::super::{GONE, STABLE};
use super::*;
use crate::api::ApiError;
use crate::crd::FINALIZER;

fn spec() -> SandboxSpec {
    SandboxSpec {
        template: "owner/tpl".to_owned(),
        vcpus: Some(2),
        labels: [("team".to_owned(), "a".to_owned())].into_iter().collect(),
        ..SandboxSpec::default()
    }
}

fn resource(spec: SandboxSpec) -> SandboxResource {
    let mut r = SandboxResource::new("s1", spec);
    r.metadata.namespace = Some("ns".to_owned());
    r.metadata.uid = Some("u1".to_owned());
    r.metadata.generation = Some(2);
    r
}

fn world(spec: SandboxSpec) -> World {
    World::of(&resource(spec))
}

impl World {
    async fn pass(&self) -> Outcome {
        self.try_pass().await.unwrap()
    }

    async fn try_pass(&self) -> Result<Outcome> {
        let resource: SandboxResource = self.kube.read();
        self.operator.sandbox(&resource).await
    }

    fn status(&self) -> crate::crd::SandboxStatus {
        self.kube
            .read::<SandboxResource>()
            .status
            .unwrap_or_default()
    }

    fn ask(&self, field: &str, value: serde_json::Value) {
        self.kube.edit(|r| {
            r["spec"][field] = value;
            let generation = r["metadata"]["generation"].as_i64().unwrap();
            r["metadata"]["generation"] = json!(generation + 1);
        });
    }
}

const MINE: [(&str, &str); 1] = [(OPERATOR_KEY_LABEL, "k8s:u1:1")];

#[tokio::test(start_paused = true)]
async fn a_new_resource_gets_its_finalizer_its_record_and_one_create_without_a_list() {
    let w = world(spec());
    // A dead node that nobody withdrew holds up no new resource.
    w.cell.0.lock().silent.insert(9);
    assert_eq!(w.pass().await, Outcome::Settled);
    assert_eq!(w.kube.0.lock().finalizers, vec![vec![FINALIZER.to_owned()]]);
    let s = w.cell.0.lock();
    assert_eq!((s.creates.len(), s.lists), (1, 0));
    let labels = s.creates[0].labels.clone().unwrap();
    assert_eq!(labels[OPERATOR_KEY_LABEL], "k8s:u1:1");
    assert_eq!(labels["team"], "a");
    drop(s);
    let status = w.status();
    assert_eq!(status.sandbox_id.as_deref(), Some("sbx-0001"));
    assert_eq!(status.create_started_at, None);
    assert_eq!(status.phase, "running");
    assert_eq!(status.endpoint.as_deref(), Some("https://sbx-0001.sbx"));
    assert_eq!(status.observed_generation, 2);
    assert_eq!(status.applied_spec, Some(AppliedSpec::of(&spec())));
    assert_eq!(w.ready(), said("True", "SandboxReady"));
}

#[tokio::test(start_paused = true)]
async fn a_resource_at_rest_costs_one_read_and_no_write() {
    let w = world(spec());
    w.pass().await;
    let writes = w.kube.0.lock().status_writes;
    for _ in 0..3 {
        assert_eq!(w.pass().await, Outcome::Settled);
        rest(Outcome::Settled).await;
    }
    assert_eq!(w.kube.0.lock().status_writes, writes);
    let s = w.cell.0.lock();
    assert_eq!((s.gets, s.lists, s.creates.len()), (3, 0, 1));
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_and_a_list_that_lags_leave_one_sandbox() {
    let w = world(spec());
    {
        let mut s = w.cell.0.lock();
        s.lost_answers = 1;
        s.create_takes = Duration::from_secs(5);
        s.list_lags = Duration::from_secs(25);
    }
    let mut outcome = w.pass().await;
    assert_eq!(w.ready(), said("Unknown", "ControlPlaneUnavailable"));
    let mut passes = 0;
    while outcome != Outcome::Settled {
        rest(outcome).await;
        outcome = w.pass().await;
        passes += 1;
        if outcome != Outcome::Settled {
            assert_eq!(w.ready(), said("Unknown", "CreateUnsettled"));
        }
    }
    assert_eq!(passes, 3, "two lists that lag, then the one that shows it");
    assert_eq!(w.cell.0.lock().creates.len(), 1);
    assert_eq!(w.status().sandbox_id.as_deref(), Some("sbx-0001"));
}

#[tokio::test(start_paused = true)]
async fn a_create_that_never_arrived_is_sent_again_once_no_sandbox_can_come_of_it() {
    let w = world(spec());
    let mut sent = resource(spec());
    sent.metadata.finalizers = Some(vec![FINALIZER.to_owned()]);
    // The operator died between its record and its call.
    w.kube.edit(|r| {
        r["metadata"]["finalizers"] = json!([FINALIZER]);
        r["status"] = json!({
            "createStartedAt": "2026-12-01T00:00:00Z",
            "appliedSpec": AppliedSpec::of(&spec()),
            "conditions": [],
        });
    });
    let started = tokio::time::Instant::now();
    loop {
        let outcome = w.pass().await;
        if outcome == Outcome::Settled {
            break;
        }
        assert!(w.cell.0.lock().creates.is_empty());
        rest(outcome).await;
    }
    assert_eq!(started.elapsed(), Duration::from_secs(150));
    assert_eq!(w.cell.0.lock().creates.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_silent_node_makes_a_create_in_doubt_wait_and_never_repeats_it() {
    let w = world(spec());
    w.cell.0.lock().lost_answers = 1;
    let outcome = w.pass().await;
    w.cell.0.lock().silent.insert(1);
    let mut outcome = outcome;
    for _ in 0..30 {
        rest(outcome).await;
        outcome = w.pass().await;
        assert_eq!(outcome, Outcome::Unknown(Duration::from_secs(10)));
        assert_eq!(w.ready(), said("Unknown", "ListIncomplete"));
    }
    w.cell.0.lock().silent.clear();
    assert_eq!(w.pass().await, Outcome::Settled);
    assert_eq!(w.cell.0.lock().creates.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_status_that_was_not_written_leads_back_to_the_sandbox() {
    let w = world(spec());
    let first: SandboxResource = w.kube.read();
    // The finalizer and the create's record are written, the sandbox's ID is not.
    let cell = w.cell.clone();
    let kube = w.kube.clone();
    cell.0.lock().create_takes = Duration::from_secs(1);
    let failing = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        kube.0.lock().failing_writes = 1;
    };
    let (made, ()) = tokio::join!(w.operator.sandbox(&first), failing);
    assert!(made.is_err());
    assert_eq!(w.status().sandbox_id, None);
    assert!(w.status().create_started_at.is_some());
    assert_eq!(w.pass().await, Outcome::Settled);
    assert_eq!(w.cell.0.lock().creates.len(), 1);
    assert_eq!(w.status().sandbox_id.as_deref(), Some("sbx-0001"));
}

#[tokio::test(start_paused = true)]
async fn an_old_copy_of_the_resource_creates_nothing() {
    let w = world(spec());
    let old: SandboxResource = w.kube.read();
    w.pass().await;
    assert!(w.operator.sandbox(&old).await.is_err(), "its finalizer");
    let mut old = old;
    old.metadata.finalizers = Some(vec![FINALIZER.to_owned()]);
    assert!(w.operator.sandbox(&old).await.is_err(), "its record");
    assert_eq!(w.cell.0.lock().creates.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_old_copy_of_the_resource_overwrites_no_record_and_a_new_spec_loses_none() {
    let w = world(spec());
    w.cell.0.lock().lost_answers = 1;
    w.pass().await;
    let mut old: SandboxResource = w.kube.read();
    w.pass().await;
    let known = w.status();
    assert!(known.sandbox_id.is_some());
    // It would say that nothing is known of the sandbox.
    w.cell.0.lock().silent.insert(9);
    old.metadata.generation = Some(1);
    assert!(w.operator.sandbox(&old).await.is_err());
    assert_eq!(w.status(), known);

    // Its owner changes the spec while the create runs, and the create stays on record.
    let w = world(spec());
    w.cell.0.lock().create_takes = Duration::from_secs(10);
    let edits = async {
        tokio::time::sleep(Duration::from_secs(5)).await;
        w.ask("pause", json!(true));
    };
    let (outcome, ()) = tokio::join!(w.pass(), edits);
    assert_eq!(outcome, Outcome::Settled);
    assert_eq!(w.status().sandbox_id.as_deref(), Some("sbx-0001"));
}

#[tokio::test(start_paused = true)]
async fn the_surplus_of_two_creates_is_ended_without_a_person() {
    let w = world(spec());
    w.cell.0.lock().lost_answers = 1;
    let outcome = w.pass().await;
    {
        let mut s = w.cell.0.lock();
        let mut younger = record("sbx-0002", SandboxState::Running, &MINE);
        younger.created_at_ms = 2;
        s.add(younger, 0);
        s.change_error = Some(refusal(503, ErrorCode::OwnerUnavailable, true));
    }
    rest(outcome).await;
    // A kill that fails is not forgotten, whichever sandbox is on record.
    assert_eq!(w.pass().await, Outcome::Refused(Duration::from_secs(10)));
    assert_eq!(w.status().sandbox_id.as_deref(), Some("sbx-0001"));
    w.cell.0.lock().change_error = None;
    assert_eq!(w.pass().await, Outcome::Changing(SOON));
    assert_eq!(w.ready(), said("False", "DuplicateRemoved"));
    assert_eq!(w.pass().await, Outcome::Settled);
    let s = w.cell.0.lock();
    assert_eq!(s.ids(), vec!["sbx-0001".to_owned()]);
    let kill = ("sbx-0002".to_owned(), "k8s:u1:kill:sbx-0002".to_owned());
    assert_eq!(s.kills.last(), Some(&kill));
    let events = w.kube.0.lock();
    let note = "kept sbx-0001, ended sbx-0002".to_owned();
    assert_eq!(events.events, vec![("DuplicateRemoved", note)]);
}

#[tokio::test(start_paused = true)]
async fn a_sandbox_that_is_not_the_resources_is_neither_taken_nor_ended() {
    let w = world(spec());
    w.cell.0.lock().lost_answers = 1;
    rest(w.pass().await).await;
    {
        let mut s = w.cell.0.lock();
        s.lives.clear();
        let mut other = record("other", SandboxState::Running, &MINE);
        other.template = "owner/another@1".to_owned();
        s.add(other, 0);
    }
    assert_eq!(w.pass().await, Outcome::Settled);
    assert_eq!(w.ready(), said("False", "ForeignSandbox"));
    assert_eq!(w.status().sandbox_id, None);
    w.delete();
    // The create is still in doubt; then the resource goes, and the other's sandbox stays.
    tokio::time::sleep(Duration::from_secs(150)).await;
    assert_eq!(w.pass().await, Outcome::Released);
    assert!(w.is_gone());
    assert_eq!(w.cell.0.lock().ids(), vec!["other".to_owned()]);
}

#[tokio::test(start_paused = true)]
async fn a_label_of_the_operator_is_refused_in_a_spec() {
    for label in [OPERATOR_KEY_LABEL, crate::crd::OPERATOR_BATCH_LABEL] {
        let mut taken = spec();
        taken.labels.insert(label.to_owned(), "x".to_owned());
        let w = world(taken);
        assert_eq!(w.pass().await, Outcome::Settled);
        assert_eq!(w.ready(), said("False", "ReservedLabel"));
        assert!(w.cell.0.lock().creates.is_empty());
        let message = w.status().conditions[0].message.clone();
        assert!(message.contains(label), "{message}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_changed_spec_after_the_create_is_refused() {
    let w = world(spec());
    w.pass().await;
    w.ask("template", json!("owner/other"));
    assert_eq!(w.pass().await, Outcome::Settled);
    assert_eq!(w.ready(), said("False", "ImmutableField"));
    assert_eq!(w.cell.0.lock().creates.len(), 1);
    w.ask("template", json!("owner/tpl"));
    assert_eq!(w.pass().await, Outcome::Settled);
    assert_eq!(w.ready(), said("True", "SandboxReady"));
}

#[tokio::test(start_paused = true)]
async fn a_spec_that_changes_while_its_create_is_in_doubt_still_finds_its_sandbox() {
    let w = world(spec());
    w.cell.0.lock().lost_answers = 1;
    rest(w.pass().await).await;
    w.ask("template", json!("owner/other"));
    assert_eq!(w.pass().await, Outcome::Settled);
    assert_eq!(w.status().sandbox_id.as_deref(), Some("sbx-0001"));
    assert_eq!(w.ready(), said("False", "ImmutableField"));
}

#[tokio::test(start_paused = true)]
async fn a_refused_create_says_so_and_is_sent_again_with_the_spec_of_then() {
    let w = world(spec());
    let after = |secs| Some(Duration::from_secs(secs));
    for (error, reason, outcome) in [
        (
            ApiError::Refused {
                status: 429,
                code: Some(ErrorCode::QuotaExceeded),
                message: "quota".to_owned(),
                retryable: true,
                retry_after: after(7),
            },
            "ControlPlaneRejected",
            Outcome::Refused(Duration::from_secs(7)),
        ),
        (
            refusal(400, ErrorCode::InvalidRequest, false),
            "ControlPlaneRejected",
            Outcome::Refused(STABLE),
        ),
        (
            refusal(401, ErrorCode::Unauthenticated, false),
            "Unauthorized",
            Outcome::Refused(Duration::from_secs(10)),
        ),
    ] {
        w.cell.0.lock().create_error = Some(error);
        assert_eq!(w.pass().await, outcome);
        assert_eq!(w.ready(), said("False", reason));
        let status = w.status();
        assert_eq!(status.create_started_at, None, "nothing is in doubt");
        assert_eq!(status.applied_spec, None);
    }
    w.cell.0.lock().create_error = None;
    w.ask("template", json!("owner/other"));
    assert_eq!(w.pass().await, Outcome::Settled);
    assert_eq!(w.cell.0.lock().lists, 0);
}

#[tokio::test(start_paused = true)]
async fn a_sandbox_that_ended_is_not_made_again() {
    let w = world(spec());
    w.pass().await;
    w.cell.0.lock().lives.clear();
    assert_eq!(w.pass().await, Outcome::Ended);
    assert_eq!(Outcome::Ended.wait(), Some(GONE));
    assert_eq!(w.ready(), said("False", "SandboxGone"));
    let status = w.status();
    assert_eq!((status.phase.as_str(), status.endpoint), ("gone", None));
    assert_eq!(w.cell.0.lock().creates.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_known_sandbox_needs_no_list_and_a_silent_node_only_its_own_resource() {
    let w = world(spec());
    w.pass().await;
    w.cell.0.lock().silent.insert(7);
    assert_eq!(w.pass().await, Outcome::Settled);
    w.cell.0.lock().silent.extend([0, 1]);
    let outcome = w.pass().await;
    assert!(matches!(outcome, Outcome::Refused(_)), "{outcome:?}");
    assert_eq!(w.status().sandbox_id.as_deref(), Some("sbx-0001"));
    assert_eq!(w.cell.0.lock().lists, 0);
}

fn paused(pause: Option<bool>) -> SandboxSpec {
    SandboxSpec { pause, ..spec() }
}

#[tokio::test(start_paused = true)]
async fn a_sandbox_that_pauses_twice_under_one_generation_is_resumed_twice() {
    let w = world(paused(Some(false)));
    w.pass().await;
    for _ in 0..2 {
        w.cell.0.lock().set("sbx-0001", SandboxState::Paused);
        assert_eq!(w.pass().await, Outcome::Settled);
        assert_eq!(w.ready(), said("True", "SandboxReady"));
        assert_eq!(w.status().phase, "running");
    }
    let resumes = w.cell.0.lock().resumes.clone();
    assert_eq!(resumes.len(), 2);
    assert_ne!(resumes[0], resumes[1]);
    assert!(resumes[0].starts_with("k8s:u1:2:resume:"), "{}", resumes[0]);
}

#[tokio::test(start_paused = true)]
async fn without_the_pause_field_a_paused_sandbox_is_as_asked() {
    let w = world(paused(None));
    w.pass().await;
    w.cell.0.lock().set("sbx-0001", SandboxState::Paused);
    assert_eq!(w.pass().await, Outcome::Settled);
    assert_eq!(w.ready(), said("True", "SandboxReady"));
    assert_eq!(w.status().phase, "paused");
    assert!(w.cell.0.lock().resumes.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_sandbox_is_kept_paused_whoever_resumes_it() {
    let w = world(paused(Some(true)));
    for _ in 0..2 {
        assert_eq!(w.pass().await, Outcome::Settled);
        assert_eq!(w.status().phase, "paused");
        assert_eq!(w.status().applied_pause, Some(true));
        w.cell.0.lock().set("sbx-0001", SandboxState::Running);
    }
    assert_eq!(w.cell.0.lock().pauses.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_change_on_its_way_is_not_asked_for_again() {
    let w = world(paused(Some(true)));
    w.cell.0.lock().change_error = Some(ApiError::Transport("reset".to_owned()));
    w.pass().await;
    // The call arrived all the same, and the sandbox is on its way.
    w.cell.0.lock().change_error = None;
    w.cell.0.lock().set("sbx-0001", SandboxState::Pausing);
    assert_eq!(w.pass().await, Outcome::Changing(CHANGING));
    assert_eq!(w.ready(), said("False", "SandboxProgressing"));
    assert_eq!(w.cell.0.lock().pauses.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_of_a_resume_is_one_resume_and_ready_is_what_a_read_says() {
    let w = world(paused(Some(false)));
    w.pass().await;
    w.cell.0.lock().set("sbx-0001", SandboxState::Paused);
    w.cell.0.lock().change_error = Some(ApiError::Transport("reset".to_owned()));
    w.pass().await;
    assert_eq!(w.ready(), said("Unknown", "ControlPlaneUnavailable"));
    assert_eq!(w.status().phase, "paused");
    w.pass().await;
    let resumes = w.cell.0.lock().resumes.clone();
    assert_eq!(resumes[0], resumes[1], "the same state, the same operation");
    w.cell.0.lock().change_error = None;
    assert_eq!(w.pass().await, Outcome::Settled);
    assert_eq!(w.status().phase, "running");
}

#[tokio::test(start_paused = true)]
async fn a_deletion_ends_every_sandbox_before_the_resource_goes() {
    let w = world(spec());
    w.pass().await;
    {
        let mut s = w.cell.0.lock();
        s.add(record("second", SandboxState::Running, &MINE), 0);
    }
    w.kube
        .edit(|r| r["metadata"]["finalizers"] = json!([FINALIZER, "other"]));
    w.delete();
    assert_eq!(w.pass().await, Outcome::Changing(SOON));
    assert_eq!(w.ready(), said("False", "Deleting"));
    assert!(w.cell.0.lock().lives.is_empty());
    assert_eq!(w.pass().await, Outcome::Released);
    let finalizers = w.kube.read::<SandboxResource>().metadata.finalizers;
    assert_eq!(finalizers, Some(vec!["other".to_owned()]));
    // Without our finalizer the rest is not ours.
    let kills = w.cell.0.lock().kills.len();
    assert_eq!(w.pass().await, Outcome::Released);
    assert_eq!(w.cell.0.lock().kills.len(), kills);
}

#[tokio::test(start_paused = true)]
async fn a_deletion_waits_for_a_whole_list_and_ends_the_known_sandbox_meanwhile() {
    let w = world(spec());
    w.pass().await;
    w.delete();
    w.cell.0.lock().silent.insert(9);
    assert_eq!(w.pass().await, Outcome::Unknown(Duration::from_secs(10)));
    assert!(w.cell.0.lock().lives.is_empty());
    assert!(!w.is_gone());
    w.cell.0.lock().silent.clear();
    assert_eq!(w.pass().await, Outcome::Released);
    assert!(w.is_gone());
}

#[tokio::test(start_paused = true)]
async fn a_deletion_ends_a_sandbox_whose_label_was_taken_away() {
    let w = world(spec());
    w.pass().await;
    w.cell.0.lock().lives[0].record.labels.clear();
    w.delete();
    assert_eq!(w.pass().await, Outcome::Released);
    assert!(w.cell.0.lock().lives.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_failed_kill_keeps_the_finalizer() {
    let w = world(spec());
    w.pass().await;
    w.delete();
    w.cell.0.lock().change_error = Some(ApiError::Transport("reset".to_owned()));
    assert_eq!(w.pass().await, Outcome::Unknown(Duration::from_secs(10)));
    assert!(!w.is_gone());
}

#[tokio::test(start_paused = true)]
async fn a_deletion_in_the_middle_of_a_create_leaves_no_sandbox() {
    let w = world(spec());
    {
        let mut s = w.cell.0.lock();
        s.create_takes = Duration::from_secs(90);
    }
    // The operator dies ten seconds into the create, and the resource is deleted.
    let first: SandboxResource = w.kube.read();
    let died = tokio::time::timeout(Duration::from_secs(10), w.operator.sandbox(&first)).await;
    assert!(died.is_err());
    w.delete();
    loop {
        let outcome = w.pass().await;
        if outcome == Outcome::Released {
            break;
        }
        rest(outcome).await;
    }
    assert!(w.is_gone());
    let s = w.cell.0.lock();
    assert!(s.lives.is_empty(), "{:?}", s.ids());
    assert_eq!(s.kills.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_create_waits_for_its_place_and_holds_no_pass() {
    let w = world(spec());
    let all = w.operator.creates.acquire_many(64).await.unwrap();
    assert_eq!(w.pass().await, Outcome::Changing(SOON));
    assert_eq!(w.status().create_started_at, None);
    drop(all);
    assert_eq!(w.pass().await, Outcome::Settled);
}
