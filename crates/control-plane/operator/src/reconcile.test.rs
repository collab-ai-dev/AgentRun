use std::sync::Arc;

use parking_lot::Mutex;

use agentrun_api::models::{DataPlane, SandboxList};

use crate::api::ApiResult;

use super::*;
use crate::crd::{SandboxBatchSpec, SandboxSpec};

#[derive(Default)]
struct ApiState {
    sandboxes: Vec<Sandbox>,
    creates: Vec<CreateSandboxRequest>,
    create_error: Option<ApiError>,
    pauses: Vec<(String, String)>,
    resumes: Vec<(String, String)>,
    kills: Vec<(String, String)>,
    kill_error: Option<ApiError>,
}

#[derive(Clone, Default)]
struct FakeApi(Arc<Mutex<ApiState>>);

fn record(id: &str, state: SandboxState, labels: &[(&str, &str)]) -> Sandbox {
    Sandbox {
        sandbox_id: id.to_owned(),
        state,
        labels: labels
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        data_plane: Some(DataPlane {
            endpoint: format!("https://{id}.sbx"),
            ..DataPlane::default()
        }),
        ..Sandbox::default()
    }
}

impl SandboxApi for FakeApi {
    async fn create(&self, request: &CreateSandboxRequest) -> ApiResult<Sandbox> {
        let mut s = self.0.lock();
        s.creates.push(request.clone());
        if let Some(e) = s.create_error.clone() {
            return Err(e);
        }
        let id = format!("sbx-{}", s.creates.len());
        let mut created = record(&id, SandboxState::Running, &[]);
        created.labels = request.labels.clone().unwrap_or_default();
        s.sandboxes.push(created.clone());
        Ok(created)
    }

    async fn list(&self, key: &str, value: &str, _cursor: Option<&str>) -> ApiResult<SandboxList> {
        let s = self.0.lock();
        Ok(SandboxList {
            sandboxes: s
                .sandboxes
                .iter()
                .filter(|x| x.labels.get(key).map(String::as_str) == Some(value))
                .cloned()
                .collect(),
            ..SandboxList::default()
        })
    }

    async fn get(&self, sandbox_id: &str) -> ApiResult<Sandbox> {
        let s = self.0.lock();
        s.sandboxes
            .iter()
            .find(|x| x.sandbox_id == sandbox_id)
            .cloned()
            .ok_or(ApiError::Refused {
                status: 404,
                code: None,
                message: "gone".to_owned(),
                retryable: false,
                retry_after: None,
            })
    }

    async fn pause(&self, sandbox_id: &str, key: &str) -> ApiResult<()> {
        self.0
            .lock()
            .pauses
            .push((sandbox_id.to_owned(), key.to_owned()));
        Ok(())
    }

    async fn resume(&self, sandbox_id: &str, key: &str) -> ApiResult<Sandbox> {
        self.0
            .lock()
            .resumes
            .push((sandbox_id.to_owned(), key.to_owned()));
        Ok(record(sandbox_id, SandboxState::Running, &[]))
    }

    async fn kill(&self, sandbox_id: &str, key: &str) -> ApiResult<()> {
        let mut s = self.0.lock();
        s.kills.push((sandbox_id.to_owned(), key.to_owned()));
        match s.kill_error.clone() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

#[derive(Default)]
struct Writes {
    statuses: Vec<SandboxStatus>,
    batch: Vec<SandboxBatchStatus>,
    finalizers: Vec<Vec<String>>,
}

#[derive(Clone, Default)]
struct FakeWriter(Arc<Mutex<Writes>>);

impl Writer for FakeWriter {
    async fn sandbox_status(&self, _ns: &str, _name: &str, status: &SandboxStatus) -> Result<()> {
        self.0.lock().statuses.push(status.clone());
        Ok(())
    }

    async fn batch_status(
        &self,
        _ns: &str,
        _name: &str,
        status: &SandboxBatchStatus,
    ) -> Result<()> {
        self.0.lock().batch.push(status.clone());
        Ok(())
    }

    async fn finalizers(
        &self,
        _ns: &str,
        _name: &str,
        finalizers: &[String],
        _rv: Option<&str>,
    ) -> Result<()> {
        self.0.lock().finalizers.push(finalizers.to_vec());
        Ok(())
    }
}

const NOW: &str = "2026-12-01T00:00:00Z";

fn resource(spec: SandboxSpec) -> SandboxResource {
    let mut r = SandboxResource::new("s1", spec);
    r.metadata.namespace = Some("ns".to_owned());
    r.metadata.uid = Some("uid-1".to_owned());
    r.metadata.generation = Some(2);
    r.metadata.finalizers = Some(vec![FINALIZER.to_owned()]);
    r
}

fn spec() -> SandboxSpec {
    SandboxSpec {
        template: "owner/tpl".to_owned(),
        vcpus: Some(2),
        labels: [("team".to_owned(), "a".to_owned())].into_iter().collect(),
        ..SandboxSpec::default()
    }
}

fn ready(status: &SandboxStatus) -> (&str, &str) {
    let c = status
        .conditions
        .iter()
        .find(|c| c.type_ == "Ready")
        .unwrap();
    (c.status.as_str(), c.reason.as_str())
}

#[tokio::test]
async fn a_new_resource_gets_its_finalizer_and_one_labelled_create() {
    let api = FakeApi::default();
    let writer = FakeWriter::default();
    let mut r = resource(spec());
    r.metadata.finalizers = None;
    let requeue = reconcile_sandbox(&api, &writer, &r, NOW).await.unwrap();
    assert_eq!(requeue, Some(REQUEUE));
    assert_eq!(writer.0.lock().finalizers, vec![vec![FINALIZER.to_owned()]]);
    let s = api.0.lock();
    assert_eq!(s.creates.len(), 1);
    let labels = s.creates[0].labels.clone().unwrap();
    assert_eq!(labels[OPERATOR_KEY_LABEL], "k8s:uid-1:1");
    assert_eq!(labels["team"], "a");
    let w = writer.0.lock();
    let status = w.statuses.last().unwrap();
    assert_eq!(status.sandbox_id.as_deref(), Some("sbx-1"));
    assert_eq!(status.phase, "running");
    assert_eq!(status.endpoint.as_deref(), Some("https://sbx-1.sbx"));
    assert_eq!(status.observed_generation, 2);
    assert_eq!(status.applied_spec, Some(AppliedSpec::of(&spec())));
    assert_eq!(ready(status), ("True", "SandboxReady"));
}

#[tokio::test]
async fn a_retried_reconcile_finds_its_sandbox_by_label() {
    let api = FakeApi::default();
    api.0.lock().sandboxes.push(record(
        "found",
        SandboxState::Running,
        &[(OPERATOR_KEY_LABEL, "k8s:uid-1:1")],
    ));
    let writer = FakeWriter::default();
    reconcile_sandbox(&api, &writer, &resource(spec()), NOW)
        .await
        .unwrap();
    assert!(api.0.lock().creates.is_empty());
    assert_eq!(
        writer.0.lock().statuses[0].sandbox_id.as_deref(),
        Some("found")
    );
}

#[tokio::test]
async fn a_second_match_stops_with_control_plane_rejected() {
    let api = FakeApi::default();
    for id in ["a", "b"] {
        api.0.lock().sandboxes.push(record(
            id,
            SandboxState::Running,
            &[(OPERATOR_KEY_LABEL, "k8s:uid-1:1")],
        ));
    }
    let writer = FakeWriter::default();
    reconcile_sandbox(&api, &writer, &resource(spec()), NOW)
        .await
        .unwrap();
    assert!(api.0.lock().creates.is_empty());
    let w = writer.0.lock();
    assert_eq!(ready(&w.statuses[0]), ("False", "ControlPlaneRejected"));
    assert_eq!(w.statuses[0].sandbox_id, None);
}

#[tokio::test]
async fn a_changed_spec_after_the_create_is_refused() {
    let api = FakeApi::default();
    let writer = FakeWriter::default();
    let mut r = resource(spec());
    r.status = Some(SandboxStatus {
        sandbox_id: Some("sbx-1".to_owned()),
        applied_spec: Some(AppliedSpec::of(&spec())),
        ..SandboxStatus::default()
    });
    r.spec.template = "owner/other".to_owned();
    reconcile_sandbox(&api, &writer, &r, NOW).await.unwrap();
    assert_eq!(
        ready(&writer.0.lock().statuses[0]),
        ("False", "ImmutableField")
    );
    assert!(api.0.lock().creates.is_empty());
}

#[tokio::test]
async fn pause_and_resume_carry_their_generation_s_keys() {
    let api = FakeApi::default();
    api.0
        .lock()
        .sandboxes
        .push(record("sbx-1", SandboxState::Running, &[]));
    let writer = FakeWriter::default();
    let mut r = resource(SandboxSpec {
        pause: Some(true),
        ..spec()
    });
    r.status = Some(SandboxStatus {
        sandbox_id: Some("sbx-1".to_owned()),
        applied_spec: Some(AppliedSpec::of(&spec())),
        ..SandboxStatus::default()
    });
    reconcile_sandbox(&api, &writer, &r, NOW).await.unwrap();
    assert_eq!(
        api.0.lock().pauses,
        vec![("sbx-1".to_owned(), "k8s:uid-1:2:pause".to_owned())]
    );
    let status = writer.0.lock().statuses[0].clone();
    assert_eq!(status.applied_pause, Some(true));
    assert_eq!(ready(&status), ("False", "SandboxProgressing"));

    api.0.lock().sandboxes[0].state = SandboxState::Paused;
    r.spec.pause = Some(false);
    r.metadata.generation = Some(3);
    reconcile_sandbox(&api, &writer, &r, NOW).await.unwrap();
    assert_eq!(
        api.0.lock().resumes,
        vec![("sbx-1".to_owned(), "k8s:uid-1:3:resume".to_owned())]
    );
    assert_eq!(
        ready(writer.0.lock().statuses.last().unwrap()),
        ("True", "SandboxReady")
    );
}

#[tokio::test]
async fn a_refused_create_sets_the_condition_first_and_waits_its_retry_after() {
    let api = FakeApi::default();
    api.0.lock().create_error = Some(ApiError::Refused {
        status: 429,
        code: None,
        message: "quota".to_owned(),
        retryable: true,
        retry_after: Some(Duration::from_secs(7)),
    });
    let writer = FakeWriter::default();
    let requeue = reconcile_sandbox(&api, &writer, &resource(spec()), NOW)
        .await
        .unwrap();
    assert_eq!(requeue, Some(Duration::from_secs(7)));
    assert_eq!(
        ready(&writer.0.lock().statuses[0]),
        ("False", "ControlPlaneRejected")
    );
    api.0.lock().create_error = Some(ApiError::Transport("reset".to_owned()));
    let requeue = reconcile_sandbox(&api, &writer, &resource(spec()), NOW)
        .await
        .unwrap();
    assert_eq!(requeue, Some(Duration::from_secs(10)));
}

#[tokio::test]
async fn deletion_kills_then_removes_the_finalizer() {
    let api = FakeApi::default();
    let writer = FakeWriter::default();
    let mut r = resource(spec());
    r.metadata.deletion_timestamp = Some(k8s_openapi::apimachinery::pkg::apis::meta::v1::Time(
        k8s_openapi::jiff::Timestamp::UNIX_EPOCH,
    ));
    r.metadata.finalizers = Some(vec![FINALIZER.to_owned(), "other".to_owned()]);
    r.status = Some(SandboxStatus {
        sandbox_id: Some("sbx-1".to_owned()),
        ..SandboxStatus::default()
    });
    assert_eq!(
        reconcile_sandbox(&api, &writer, &r, NOW).await.unwrap(),
        None
    );
    assert_eq!(
        api.0.lock().kills,
        vec![("sbx-1".to_owned(), "k8s:uid-1:2:kill".to_owned())]
    );
    assert_eq!(writer.0.lock().finalizers, vec![vec!["other".to_owned()]]);
}

#[tokio::test]
async fn a_sandbox_already_gone_still_releases_the_finalizer() {
    let api = FakeApi::default();
    api.0.lock().kill_error = Some(ApiError::Refused {
        status: 410,
        code: None,
        message: "gone".to_owned(),
        retryable: false,
        retry_after: None,
    });
    let writer = FakeWriter::default();
    let mut r = resource(spec());
    r.metadata.deletion_timestamp = Some(k8s_openapi::apimachinery::pkg::apis::meta::v1::Time(
        k8s_openapi::jiff::Timestamp::UNIX_EPOCH,
    ));
    r.status = Some(SandboxStatus {
        sandbox_id: Some("sbx-1".to_owned()),
        ..SandboxStatus::default()
    });
    reconcile_sandbox(&api, &writer, &r, NOW).await.unwrap();
    assert_eq!(writer.0.lock().finalizers, vec![Vec::<String>::new()]);
}

#[tokio::test]
async fn a_failed_kill_keeps_the_finalizer() {
    let api = FakeApi::default();
    api.0.lock().kill_error = Some(ApiError::Transport("reset".to_owned()));
    let writer = FakeWriter::default();
    let mut r = resource(spec());
    r.metadata.deletion_timestamp = Some(k8s_openapi::apimachinery::pkg::apis::meta::v1::Time(
        k8s_openapi::jiff::Timestamp::UNIX_EPOCH,
    ));
    r.status = Some(SandboxStatus {
        sandbox_id: Some("sbx-1".to_owned()),
        ..SandboxStatus::default()
    });
    assert_eq!(
        reconcile_sandbox(&api, &writer, &r, NOW).await.unwrap(),
        Some(Duration::from_secs(10))
    );
    assert!(writer.0.lock().finalizers.is_empty());
}

#[test]
fn a_shard_creates_the_lowest_missing_replicas() {
    let present: BTreeSet<u32> = [0, 1, 3].into_iter().collect();
    assert_eq!(next_shard(10, 4, &present), vec![2]);
    let present: BTreeSet<u32> = (0..4).collect();
    assert_eq!(next_shard(10, 4, &present), vec![4, 5, 6, 7]);
    assert_eq!(
        next_shard(300, 1000, &BTreeSet::new()).len(),
        128,
        "at most 128 a shard"
    );
    assert!(next_shard(4, 4, &(0..4).collect()).is_empty());
}

#[test]
fn a_set_condition_keeps_its_transition_time_while_its_status_holds() {
    let mut c = Vec::new();
    set_condition(&mut c, "Ready", false, "A", "m", 1, "t1");
    set_condition(&mut c, "Ready", false, "B", "m", 2, "t2");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].last_transition_time, "t1");
    assert_eq!(c[0].reason, "B");
    set_condition(&mut c, "Ready", true, "C", "m", 3, "t3");
    assert_eq!(c[0].last_transition_time, "t3");
}

fn batch(replicas: u32, shard: u32) -> SandboxBatch {
    let mut b = SandboxBatch::new(
        "b1",
        SandboxBatchSpec {
            template: "owner/tpl".to_owned(),
            replicas,
            shard_size: shard,
            ..SandboxBatchSpec::default()
        },
    );
    b.metadata.namespace = Some("ns".to_owned());
    b.metadata.uid = Some("uid-b".to_owned());
    b.metadata.generation = Some(1);
    b
}

#[tokio::test]
async fn a_batch_creates_one_shard_a_reconcile_and_counts_ready_replicas() {
    let api = FakeApi::default();
    let writer = FakeWriter::default();
    let b = batch(5, 2);
    reconcile_batch(&api, &writer, &b, NOW).await.unwrap();
    {
        let s = api.0.lock();
        assert_eq!(s.creates.len(), 2);
        let labels = s.creates[1].labels.clone().unwrap();
        assert_eq!(labels[OPERATOR_KEY_LABEL], "k8s:uid-b:1:1");
        assert_eq!(labels[OPERATOR_BATCH_LABEL], "k8s:uid-b:1");
    }
    reconcile_batch(&api, &writer, &b, NOW).await.unwrap();
    reconcile_batch(&api, &writer, &b, NOW).await.unwrap();
    assert_eq!(api.0.lock().creates.len(), 5);
    let w = writer.0.lock();
    let last = w.batch.last().unwrap();
    assert_eq!(last.ready, 5);
    assert_eq!(last.sandbox_ids.len(), 5);
    let c = last.conditions.iter().find(|c| c.type_ == "Ready").unwrap();
    assert_eq!(
        (c.status.as_str(), c.reason.as_str()),
        ("True", "BatchReady")
    );
}

#[tokio::test]
async fn a_batch_with_a_duplicate_or_extra_replica_is_rejected() {
    let api = FakeApi::default();
    for (id, key) in [("a", "k8s:uid-b:1:0"), ("b", "k8s:uid-b:1:0")] {
        api.0.lock().sandboxes.push(record(
            id,
            SandboxState::Running,
            &[
                (OPERATOR_KEY_LABEL, key),
                (OPERATOR_BATCH_LABEL, "k8s:uid-b:1"),
            ],
        ));
    }
    let writer = FakeWriter::default();
    reconcile_batch(&api, &writer, &batch(2, 2), NOW)
        .await
        .unwrap();
    assert!(api.0.lock().creates.is_empty());
    let w = writer.0.lock();
    let c = w.batch[0]
        .conditions
        .iter()
        .find(|c| c.type_ == "Ready")
        .unwrap();
    assert_eq!(c.reason, "ControlPlaneRejected");
}
