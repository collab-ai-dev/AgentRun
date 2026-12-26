//! One pass over one resource: what it read, what it wrote, and what it says of it.

use std::fmt::Debug;
use std::future::Future;

use k8s_openapi::NamespaceResourceScope;
use kube::ResourceExt;
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{CHANGING, Operator, Outcome, STABLE};
use crate::api::{ApiError, SandboxApi};
use crate::crd::{
    BATCH_FINALIZER, Condition, FINALIZER, Sandbox, SandboxBatch, SandboxBatchStatus, SandboxStatus,
};
use crate::error::{MissingSnafu, Result};
use crate::metrics::Kind;

/// Whether a condition holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Truth {
    True,
    False,
    Unknown,
}

impl Truth {
    /// The word Kubernetes has for it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Truth::True => "True",
            Truth::False => "False",
            Truth::Unknown => "Unknown",
        }
    }
}

/// Why the `Ready` condition is what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    SandboxReady,
    SandboxProgressing,
    /// The sandbox ended; the operator never makes another for the same `Sandbox`.
    SandboxGone,
    BatchReady,
    BatchProgressing,
    /// The resource is being deleted, and its sandboxes ended.
    Deleting,
    /// A field that may not change after the first create did.
    ImmutableField,
    /// The spec sets a label by which the operator finds its sandboxes.
    ReservedLabel,
    /// A sandbox that this resource did not make carries its label.
    ForeignSandbox,
    /// More sandboxes than asked for were there, and the surplus was ended.
    DuplicateRemoved,
    /// Fewer replicas are asked for than were there, and the surplus was ended.
    ScaledDown,
    /// A create's answer was lost, and no list can show yet whether it made a sandbox.
    CreateUnsettled,
    /// Not every node answered, so what the resource has is not known.
    ListIncomplete,
    /// The public API does not answer.
    ControlPlaneUnavailable,
    /// The public API refused a call.
    ControlPlaneRejected,
    /// The public API refuses the operator's token.
    Unauthorized,
}

impl Reason {
    /// The reason in the CamelCase of a condition.
    pub const fn as_str(self) -> &'static str {
        match self {
            Reason::SandboxReady => "SandboxReady",
            Reason::SandboxProgressing => "SandboxProgressing",
            Reason::SandboxGone => "SandboxGone",
            Reason::BatchReady => "BatchReady",
            Reason::BatchProgressing => "BatchProgressing",
            Reason::Deleting => "Deleting",
            Reason::ImmutableField => "ImmutableField",
            Reason::ReservedLabel => "ReservedLabel",
            Reason::ForeignSandbox => "ForeignSandbox",
            Reason::DuplicateRemoved => "DuplicateRemoved",
            Reason::ScaledDown => "ScaledDown",
            Reason::CreateUnsettled => "CreateUnsettled",
            Reason::ListIncomplete => "ListIncomplete",
            Reason::ControlPlaneUnavailable => "ControlPlaneUnavailable",
            Reason::ControlPlaneRejected => "ControlPlaneRejected",
            Reason::Unauthorized => "Unauthorized",
        }
    }
}

/// Where a resource is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub namespace: String,
    pub name: String,
    pub uid: String,
}

/// A resource with a status and a finalizer that are the operator's to write.
pub trait Owned:
    kube::Resource<DynamicType = (), Scope = NamespaceResourceScope>
    + Clone
    + Debug
    + DeserializeOwned
    + Send
    + Sync
    + 'static
{
    /// Its status.
    type Status: Clone + Debug + Default + PartialEq + Serialize + Send + Sync;

    /// Its name in the metrics.
    const KIND: Kind;

    /// Its finalizer.
    const FINALIZER: &'static str;

    /// The status it was read with.
    fn status(&self) -> Option<&Self::Status>;

    /// The status's generation and conditions.
    fn heard(status: &mut Self::Status) -> (&mut i64, &mut Vec<Condition>);
}

impl Owned for Sandbox {
    type Status = SandboxStatus;
    const KIND: Kind = Kind::Sandbox;
    const FINALIZER: &'static str = FINALIZER;

    fn status(&self) -> Option<&SandboxStatus> {
        self.status.as_ref()
    }

    fn heard(status: &mut SandboxStatus) -> (&mut i64, &mut Vec<Condition>) {
        (&mut status.observed_generation, &mut status.conditions)
    }
}

impl Owned for SandboxBatch {
    type Status = SandboxBatchStatus;
    const KIND: Kind = Kind::Batch;
    const FINALIZER: &'static str = BATCH_FINALIZER;

    fn status(&self) -> Option<&SandboxBatchStatus> {
        self.status.as_ref()
    }

    fn heard(status: &mut SandboxBatchStatus) -> (&mut i64, &mut Vec<Condition>) {
        (&mut status.observed_generation, &mut status.conditions)
    }
}

/// The Kubernetes writes a pass makes.
pub trait Writer: Send + Sync + 'static {
    /// Writes a resource's status in place of `was`. With a resource `version` the write fails
    /// where the resource changed since. Answers the version it made.
    fn status<K: Owned>(
        &self,
        place: &Place,
        was: &K::Status,
        status: &K::Status,
        version: Option<&str>,
    ) -> impl Future<Output = Result<Option<String>>> + Send;

    /// Sets a resource's finalizers, at the resource version read.
    fn finalizers<K: Owned>(
        &self,
        place: &Place,
        finalizers: &[String],
        version: Option<&str>,
    ) -> impl Future<Output = Result<Option<String>>> + Send;

    /// Tells whoever looks at the resource what the operator did for it. A failure is logged.
    fn tell<K: Owned>(
        &self,
        place: &Place,
        reason: Reason,
        note: String,
    ) -> impl Future<Output = ()> + Send;
}

/// Sets the condition `type_`, keeping its transition time while its status holds.
pub fn set_condition(
    conditions: &mut Vec<Condition>,
    type_: &str,
    status: Truth,
    reason: Reason,
    message: &str,
    generation: i64,
    now: &str,
) {
    let status = status.as_str();
    let since = conditions
        .iter()
        .find(|c| c.type_ == type_ && c.status == status)
        .map_or_else(|| now.to_owned(), |c| c.last_transition_time.clone());
    conditions.retain(|c| c.type_ != type_);
    conditions.push(Condition {
        type_: type_.to_owned(),
        status: status.to_owned(),
        reason: reason.as_str().to_owned(),
        message: message.to_owned(),
        observed_generation: generation,
        last_transition_time: since,
    });
}

/// One pass over one resource.
pub(super) struct Pass<'a, K: Owned, A, W> {
    pub(super) operator: &'a Operator<A, W>,
    pub(super) place: Place,
    pub(super) generation: i64,
    /// The status as this pass leaves it.
    pub(super) status: K::Status,
    /// The status as Kubernetes has it.
    written: K::Status,
    version: Option<String>,
    /// Whether the copy this pass read was the newest: a write that names its version landed. From
    /// then on the status is this pass's alone, whatever its owner changes in the spec meanwhile.
    is_current: bool,
    finalizers: Vec<String>,
}

impl<'a, K: Owned, A: SandboxApi, W: Writer> Pass<'a, K, A, W> {
    pub(super) fn of(operator: &'a Operator<A, W>, obj: &K) -> Result<Self> {
        let meta = obj.meta();
        let (Some(namespace), Some(name), Some(uid)) =
            (meta.namespace.clone(), meta.name.clone(), meta.uid.clone())
        else {
            let what = "a namespace, a name or a UID";
            return MissingSnafu { what }.fail();
        };
        let written = obj.status().cloned().unwrap_or_default();
        Ok(Pass {
            operator,
            place: Place {
                namespace,
                name,
                uid,
            },
            generation: meta.generation.unwrap_or(0),
            status: written.clone(),
            written,
            version: meta.resource_version.clone(),
            is_current: false,
            finalizers: obj.finalizers().to_vec(),
        })
    }

    /// Whether the resource carries the operator's finalizer.
    pub(super) fn is_held(&self) -> bool {
        self.finalizers.iter().any(|f| f == K::FINALIZER)
    }

    async fn set_finalizers(&mut self, finalizers: Vec<String>) -> Result<()> {
        let version = self.version.as_deref();
        let writer = &self.operator.writer;
        self.version = writer
            .finalizers::<K>(&self.place, &finalizers, version)
            .await?;
        self.is_current = true;
        self.finalizers = finalizers;
        Ok(())
    }

    /// Adds the finalizer where it is missing, so that no sandbox exists for a resource whose
    /// deletion the operator would not hear of.
    pub(super) async fn hold(&mut self) -> Result<()> {
        if self.is_held() {
            return Ok(());
        }
        let mut all = self.finalizers.clone();
        all.push(K::FINALIZER.to_owned());
        self.set_finalizers(all).await
    }

    /// Takes the finalizer away: the resource goes.
    pub(super) async fn release(mut self) -> Result<Outcome> {
        let mut rest = self.finalizers.clone();
        rest.retain(|f| f != K::FINALIZER);
        self.set_finalizers(rest).await?;
        Ok(Outcome::Released)
    }

    /// Sets the `Ready` condition.
    pub(super) fn say(&mut self, truth: Truth, reason: Reason, message: &str) {
        let now = self.operator.now().to_string();
        let (observed, conditions) = K::heard(&mut self.status);
        *observed = self.generation;
        let generation = self.generation;
        set_condition(
            conditions, "Ready", truth, reason, message, generation, &now,
        );
    }

    async fn write_at(&mut self, version: Option<String>) -> Result<()> {
        if self.status == self.written {
            return Ok(());
        }
        let writer = &self.operator.writer;
        self.version = writer
            .status::<K>(&self.place, &self.written, &self.status, version.as_deref())
            .await?;
        self.is_current = true;
        self.written = self.status.clone();
        Ok(())
    }

    /// Writes the status, where it differs from what Kubernetes has. A pass over an old copy fails
    /// here: what it says would take the place of what a newer one put on record.
    pub(super) async fn write(&mut self) -> Result<()> {
        let version = self.version.clone().filter(|_| !self.is_current);
        self.write_at(version).await
    }

    /// Writes what a create needs to be on record first. It fails where anything of the resource
    /// changed since this pass read or wrote it.
    pub(super) async fn write_first(&mut self) -> Result<()> {
        let version = self.version.clone();
        self.write_at(version).await
    }

    /// Writes the status and ends the pass.
    pub(super) async fn end(mut self, outcome: Outcome) -> Result<Outcome> {
        self.write().await?;
        Ok(outcome)
    }

    /// Says what a failed call means for the resource.
    pub(super) fn judged(&mut self, error: &ApiError) -> Outcome {
        let (truth, reason, outcome) = judge(error);
        self.say(truth, reason, &error.to_string());
        outcome
    }

    /// Says what a failed call means for the resource, and ends the pass.
    pub(super) async fn refused(mut self, error: &ApiError) -> Result<Outcome> {
        let outcome = self.judged(error);
        self.end(outcome).await
    }

    /// Tells whoever looks at the resource what the operator did for it.
    pub(super) async fn tell(&self, reason: Reason, note: String) {
        let writer = &self.operator.writer;
        writer.tell::<K>(&self.place, reason, note).await;
    }
}

/// What a failed call means: the condition, and when to try again.
fn judge(error: &ApiError) -> (Truth, Reason, Outcome) {
    let wait = error.requeue();
    match error {
        ApiError::Transport(_) => (
            Truth::Unknown,
            Reason::ControlPlaneUnavailable,
            Outcome::Unknown(wait),
        ),
        ApiError::Incomplete { .. } => (
            Truth::Unknown,
            Reason::ListIncomplete,
            Outcome::Unknown(wait),
        ),
        _ if error.unauthorized() => (Truth::False, Reason::Unauthorized, Outcome::Refused(wait)),
        // Not the API's own answer: something in front of it speaks.
        ApiError::Refused {
            code: None,
            status: 500..,
            ..
        } => (
            Truth::Unknown,
            Reason::ControlPlaneUnavailable,
            Outcome::Unknown(wait),
        ),
        // The same request is refused again until someone changes something.
        _ if error.is_final() => (
            Truth::False,
            Reason::ControlPlaneRejected,
            Outcome::Refused(wait.max(STABLE)),
        ),
        ApiError::Refused { .. } => (
            Truth::False,
            Reason::ControlPlaneRejected,
            Outcome::Refused(wait.max(CHANGING)),
        ),
    }
}
