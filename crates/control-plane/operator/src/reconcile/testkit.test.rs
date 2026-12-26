//! A cell and a Kubernetes API small enough to see through: the cell keeps sandboxes on nodes that
//! may fall silent and loses answers, Kubernetes keeps one resource with its versions. Time is
//! tokio's, which the tests pause.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models::{
    CreateSandboxRequest, CreateSource, DataPlane, ErrorCode, Sandbox, SandboxList, SandboxState,
};
use k8s_openapi::jiff::Timestamp;
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::pass::{Owned, Place, Reason, Writer};
use super::{Clock, Operator, Outcome};
use crate::api::{ApiError, ApiResult, SandboxApi};
use crate::error::{KubeSnafu, Result};
use crate::kubernetes::patch_of;

pub(crate) const CALL_TIMEOUT: Duration = Duration::from_secs(120);

pub(crate) fn refusal(status: u16, code: ErrorCode, retryable: bool) -> ApiError {
    ApiError::Refused {
        status,
        code: Some(code),
        message: "refused".to_owned(),
        retryable,
        retry_after: None,
    }
}

/// A sandbox of the cell and the node it is on.
pub(crate) struct Lives {
    pub record: Sandbox,
    pub node: u32,
    since: Instant,
}

#[derive(Default)]
pub(crate) struct CellState {
    pub lives: Vec<Lives>,
    /// The nodes that answer nothing.
    pub silent: BTreeSet<u32>,
    /// A node per create, round and round.
    pub nodes: u32,
    pub creates: Vec<CreateSandboxRequest>,
    /// How many of the next creates make a sandbox and lose the answer.
    pub lost_answers: u32,
    /// How long a create takes, and how long a list does not show what it made.
    pub create_takes: Duration,
    pub list_lags: Duration,
    /// The creates on their way, and the most there were.
    pub on_their_way: u32,
    pub most_on_their_way: u32,
    /// What every create, every other change and every read is refused with.
    pub create_error: Option<ApiError>,
    pub change_error: Option<ApiError>,
    pub read_error: Option<ApiError>,
    /// The entries of a page, and whether the server ignores that the list is to be whole.
    pub page: usize,
    pub is_lenient: bool,
    pub lists: u32,
    pub gets: u32,
    pub pauses: Vec<String>,
    pub resumes: Vec<String>,
    pub kills: Vec<(String, String)>,
    /// The keys whose operation is done: a repeat changes nothing.
    done: HashSet<String>,
}

/// The public API over a small cell.
#[derive(Clone, Default)]
pub(crate) struct Cell(pub Arc<Mutex<CellState>>);

pub(crate) fn record(id: &str, state: SandboxState, labels: &[(&str, &str)]) -> Sandbox {
    Sandbox {
        sandbox_id: id.to_owned(),
        template: "owner/tpl@3".to_owned(),
        vcpus: 2,
        mem_mib: 512,
        state,
        execution_id: Some(format!("{id}-run")),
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

impl CellState {
    pub fn add(&mut self, record: Sandbox, node: u32) {
        self.lives.push(Lives {
            record,
            node,
            since: Instant::now(),
        });
    }

    pub fn ids(&self) -> Vec<String> {
        let mut ids: Vec<_> = self
            .lives
            .iter()
            .map(|l| l.record.sandbox_id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// Sets the state of a sandbox, as a change of its owner's or the platform's does.
    pub fn set(&mut self, id: &str, state: SandboxState) {
        for lives in &mut self.lives {
            if lives.record.sandbox_id == id {
                lives.record.state = state;
                lives.record.updated_at_ms += 1;
            }
        }
    }

    fn answers(&self, id: &str) -> ApiResult<Sandbox> {
        match self.lives.iter().find(|l| l.record.sandbox_id == id) {
            None => Err(refusal(404, ErrorCode::NotFound, false)),
            Some(l) if self.silent.contains(&l.node) => {
                Err(refusal(503, ErrorCode::OwnerUnavailable, true))
            }
            Some(l) => Ok(l.record.clone()),
        }
    }

    fn change(&mut self, id: &str, key: &str, state: Option<SandboxState>) -> ApiResult<()> {
        if let Some(error) = self.change_error.clone() {
            return Err(error);
        }
        self.answers(id)?;
        if !self.done.insert(key.to_owned()) {
            return Ok(());
        }
        match state {
            Some(state) => self.set(id, state),
            None => self.lives.retain(|l| l.record.sandbox_id != id),
        }
        Ok(())
    }
}

impl SandboxApi for Cell {
    async fn create(&self, request: &CreateSandboxRequest) -> ApiResult<Sandbox> {
        /// Counts the create down also where the operator is cut off in it.
        struct Way(Cell);
        impl Drop for Way {
            fn drop(&mut self) {
                self.0.0.lock().on_their_way -= 1;
            }
        }
        let (takes, n) = {
            let mut s = self.0.lock();
            s.creates.push(request.clone());
            if let Some(error) = s.create_error.clone() {
                return Err(error);
            }
            s.on_their_way += 1;
            s.most_on_their_way = s.most_on_their_way.max(s.on_their_way);
            (s.create_takes, s.creates.len())
        };
        let _way = Way(self.clone());
        let mut made = record(&format!("sbx-{n:04}"), SandboxState::Running, &[]);
        made.labels = request.labels.clone().unwrap_or_default();
        made.created_at_ms = n as u64;
        if let CreateSource::BootSource(boot) = &request.source {
            made.template = format!("{}@3", boot.template);
        }
        let node = n as u32 % self.0.lock().nodes.max(1);
        // The cell goes on with a create whose caller is gone.
        let cell = self.clone();
        let done = tokio::spawn(async move {
            tokio::time::sleep(takes).await;
            cell.0.lock().add(made.clone(), node);
            made
        });
        let made = done.await.unwrap();
        let mut s = self.0.lock();
        if s.lost_answers > 0 {
            s.lost_answers -= 1;
            return Err(ApiError::Transport("reset".to_owned()));
        }
        Ok(made)
    }

    async fn list(&self, key: &str, value: &str, cursor: Option<&str>) -> ApiResult<SandboxList> {
        let mut s = self.0.lock();
        s.lists += 1;
        if let Some(error) = s.read_error.clone() {
            return Err(error);
        }
        if !s.silent.is_empty() && !s.is_lenient {
            return Err(refusal(503, ErrorCode::OwnerUnavailable, true));
        }
        let mut all: Vec<Sandbox> = s
            .lives
            .iter()
            .filter(|l| l.since.elapsed() >= s.list_lags && !s.silent.contains(&l.node))
            .map(|l| l.record.clone())
            .filter(|r| r.labels.get(key).map(String::as_str) == Some(value))
            .filter(|r| cursor.is_none_or(|c| r.sandbox_id.as_str() > c))
            .collect();
        all.sort_by(|a, b| a.sandbox_id.cmp(&b.sandbox_id));
        let page = if s.page == 0 { 1_000 } else { s.page };
        let has_more = all.len() > page;
        all.truncate(page);
        let last = all.last().map(|r| r.sandbox_id.clone());
        Ok(SandboxList {
            next_cursor: last.filter(|_| has_more),
            sandboxes: all,
            unreached_nodes: s.silent.len() as u32,
            anchors_unread: false,
        })
    }

    async fn get(&self, sandbox_id: &str) -> ApiResult<Sandbox> {
        let mut s = self.0.lock();
        s.gets += 1;
        match s.read_error.clone() {
            Some(error) => Err(error),
            None => s.answers(sandbox_id),
        }
    }

    async fn pause(&self, sandbox_id: &str, key: &str) -> ApiResult<()> {
        let mut s = self.0.lock();
        s.pauses.push(key.to_owned());
        s.change(sandbox_id, key, Some(SandboxState::Paused))
    }

    async fn resume(&self, sandbox_id: &str, key: &str) -> ApiResult<()> {
        let mut s = self.0.lock();
        s.resumes.push(key.to_owned());
        s.change(sandbox_id, key, Some(SandboxState::Running))
    }

    async fn kill(&self, sandbox_id: &str, key: &str) -> ApiResult<()> {
        let mut s = self.0.lock();
        s.kills.push((sandbox_id.to_owned(), key.to_owned()));
        s.change(sandbox_id, key, None)
    }
}

#[derive(Default)]
pub(crate) struct KubeState {
    /// The resource, and nothing once its last finalizer went after its deletion.
    pub resource: Option<Value>,
    version: u64,
    pub status_writes: u32,
    pub finalizers: Vec<Vec<String>>,
    pub events: Vec<(&'static str, String)>,
    /// How many of the next writes fail.
    pub failing_writes: u32,
}

/// The Kubernetes API with one resource.
#[derive(Clone, Default)]
pub(crate) struct Kube(pub Arc<Mutex<KubeState>>);

fn kube_error(code: u16, reason: &str) -> kube::Error {
    let status = kube::core::Status::failure("refused", reason).with_code(code);
    kube::Error::Api(Box::new(status))
}

/// A merge patch, as Kubernetes takes one.
fn merge(target: &mut Value, patch: &Value) {
    let Some(members) = patch.as_object() else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = json!({});
    }
    for (name, member) in members {
        if member.is_null() {
            target.as_object_mut().unwrap().remove(name);
        } else {
            merge(&mut target[name.as_str()], member);
        }
    }
}

impl Kube {
    pub fn with<K: Owned + serde::Serialize>(resource: &K) -> Self {
        let kube = Kube::default();
        let mut resource = serde_json::to_value(resource).unwrap();
        resource["metadata"]["resourceVersion"] = json!("0");
        kube.0.lock().resource = Some(resource);
        kube
    }

    /// The resource as it is now.
    pub fn read<K: Owned>(&self) -> K {
        let resource = self.0.lock().resource.clone();
        serde_json::from_value(resource.unwrap()).unwrap()
    }

    /// Changes the resource, as a user does.
    pub fn edit(&self, change: impl FnOnce(&mut Value)) {
        let mut s = self.0.lock();
        s.version += 1;
        let version = s.version.to_string();
        let resource = s.resource.as_mut().unwrap();
        change(resource);
        resource["metadata"]["resourceVersion"] = json!(version);
    }

    fn write(&self, version: Option<&str>, patch: &Value) -> Result<Option<String>> {
        use snafu::ResultExt;
        let what = "a write";
        let mut s = self.0.lock();
        if s.failing_writes > 0 {
            s.failing_writes -= 1;
            return Err(kube_error(500, "InternalError")).context(KubeSnafu { what });
        }
        let Some(resource) = s.resource.as_mut() else {
            return Err(kube_error(404, "NotFound")).context(KubeSnafu { what });
        };
        if version.is_some_and(|v| resource["metadata"]["resourceVersion"] != v) {
            return Err(kube_error(409, "Conflict")).context(KubeSnafu { what });
        }
        merge(resource, patch);
        let is_gone = !resource["metadata"]["deletionTimestamp"].is_null()
            && resource["metadata"]["finalizers"]
                .as_array()
                .is_none_or(Vec::is_empty);
        s.version += 1;
        let version = s.version.to_string();
        match is_gone {
            true => s.resource = None,
            false => {
                s.resource.as_mut().unwrap()["metadata"]["resourceVersion"] = json!(version);
            }
        }
        Ok(Some(version))
    }
}

impl Writer for Kube {
    async fn status<K: Owned>(
        &self,
        _: &Place,
        was: &K::Status,
        status: &K::Status,
        version: Option<&str>,
    ) -> Result<Option<String>> {
        self.0.lock().status_writes += 1;
        self.write(version, &json!({ "status": patch_of(was, status)? }))
    }

    async fn finalizers<K: Owned>(
        &self,
        _: &Place,
        finalizers: &[String],
        version: Option<&str>,
    ) -> Result<Option<String>> {
        self.0.lock().finalizers.push(finalizers.to_vec());
        let patch = json!({ "metadata": { "finalizers": finalizers } });
        self.write(version, &patch)
    }

    async fn tell<K: Owned>(&self, _: &Place, reason: Reason, note: String) {
        self.0.lock().events.push((reason.as_str(), note));
    }
}

/// The time of day in a test: a fixed day, moved by tokio's clock.
pub(crate) fn clock() -> Clock {
    let started = Instant::now();
    let day: Timestamp = "2026-12-01T00:00:00Z".parse().unwrap();
    Arc::new(move || day + started.elapsed())
}

/// The operator over a cell and a resource.
pub(crate) struct World {
    pub cell: Cell,
    pub kube: Kube,
    pub operator: Operator<Cell, Kube>,
}

impl World {
    pub fn of<K: Owned + serde::Serialize>(resource: &K) -> Self {
        let (cell, kube) = (Cell::default(), Kube::with(resource));
        let operator = Operator::new(cell.clone(), kube.clone(), CALL_TIMEOUT, clock());
        World {
            cell,
            kube,
            operator,
        }
    }

    /// The `Ready` condition: its status and its reason.
    pub fn ready(&self) -> (String, String) {
        let resource = self.kube.0.lock().resource.clone().unwrap();
        let conditions = resource["status"]["conditions"].as_array().unwrap().clone();
        let ready = conditions.iter().find(|c| c["type"] == "Ready").unwrap();
        let text = |name: &str| ready[name].as_str().unwrap().to_owned();
        (text("status"), text("reason"))
    }

    /// Asks for the resource's deletion.
    pub fn delete(&self) {
        self.kube
            .edit(|r| r["metadata"]["deletionTimestamp"] = json!("2026-12-01T00:00:00Z"));
    }

    pub fn is_gone(&self) -> bool {
        self.kube.0.lock().resource.is_none()
    }
}

/// `(status, reason)` as [`World::ready`] answers it.
pub(crate) fn said(status: &str, reason: &str) -> (String, String) {
    (status.to_owned(), reason.to_owned())
}

/// Waits as long as `outcome` asks for.
pub(crate) async fn rest(outcome: Outcome) {
    tokio::time::sleep(outcome.wait().unwrap_or_default()).await;
}
