//! The sandbox routes.

use agentrun_api::models::{
    ApplicationStatus, ConnectTicket, CreateSandboxRequest, EnvironmentStatus, ExportRequest,
    ForkRequest, ForkResult, IngressTicket, IngressTicketRequest, NetworkBindingStatus, Operation,
    PatchSandboxRequest, PauseRequest, PortTicket, PortTicketRequest, PublishTemplateRequest,
    ResizeRequest, RestartApplicationRequest, ResumeRequest, RollbackRequest, Sandbox,
    SandboxDiagnostics, SandboxExports, SandboxList, SandboxSentryDumps, SandboxSentryDumpsRequest,
    SandboxState, SandboxUsage, Snapshot, SnapshotRequest, UpdateEnvironmentRequest,
    UpdateNetworkPolicyRequest,
};
use agentrun_domain::check_label_filters;
use agentrun_error::PublicCode;
use agentrun_identity::SandboxId;
use http::Method;

use crate::client::{AmbiguousCreate, Client};
use crate::endpoint::Query;
use crate::error::{CreateAmbiguousSnafu, Error, InvalidArgumentSnafu, Result};
use crate::page::{Page, PageQuery, Pager};
use crate::retry::Replay;

/// The filters of a sandbox list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SandboxQuery {
    pub page: PageQuery,
    /// Only sandboxes in one of these states; empty for every state.
    pub states: Vec<SandboxState>,
    /// Only sandboxes carrying every one of these labels: at most 16.
    pub labels: Vec<(String, String)>,
    /// Fail, retryable, instead of answering a partial page.
    pub consistent: bool,
}

/// The label filters of a list.
pub(crate) fn push_labels(query: &mut Query, labels: &[(String, String)]) -> Result<()> {
    check_label_filters(labels.len()).map_err(|error| {
        InvalidArgumentSnafu {
            what: "label filters",
            reason: error.to_string(),
        }
        .build()
    })?;
    for (key, value) in labels {
        if key.is_empty() || key.contains('=') {
            return InvalidArgumentSnafu {
                what: "label filter",
                reason: format!("a label key is nonempty and holds no '=': {key:?}"),
            }
            .fail();
        }
        query.push("label", format!("{key}={value}"));
    }
    Ok(())
}

impl SandboxQuery {
    fn query(&self) -> Result<Query> {
        self.page.check()?;
        let mut query = Query::default();
        query.push_opt("cursor", self.page.cursor.as_deref());
        query.push_opt("limit", self.page.limit);
        for state in &self.states {
            query.push("state", state);
        }
        push_labels(&mut query, &self.labels)?;
        if self.consistent {
            query.push("consistent", true);
        }
        Ok(query)
    }
}

/// The window of a diagnostics read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticsQuery {
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    /// 1 to 2,000 samples.
    pub limit: Option<u32>,
}

/// How a pause answered.
#[derive(Clone, Debug, PartialEq)]
pub enum PauseOutcome {
    /// A local pause: the paused record.
    Paused(Box<Sandbox>),
    /// An archived pause: the operation that commits the archive.
    Archiving(Box<Operation>),
}

/// How a snapshot answered.
#[derive(Clone, Debug, PartialEq)]
pub enum SnapshotOutcome {
    /// A standalone node: the sealed snapshot.
    Sealed(Box<Snapshot>),
    /// A cell: the fork operation, with no children, whose result names the artifact.
    Accepted(Box<Operation>),
}

/// How a fork answered.
#[derive(Clone, Debug, PartialEq)]
pub enum ForkOutcome {
    /// A standalone node: every child, once each settled.
    Forked(Box<ForkResult>),
    /// A cell: the fork operation.
    Accepted(Box<Operation>),
}

fn path(id: &SandboxId) -> String {
    format!("/v1/sandboxes/{id}")
}

fn action(id: &SandboxId, name: &str) -> String {
    format!("/v1/sandboxes/{id}:{name}")
}

fn sub(id: &SandboxId, name: &str) -> String {
    format!("/v1/sandboxes/{id}/{name}")
}

impl Client {
    /// `POST /v1/sandboxes`: creates a sandbox and answers once its guest is ready.
    ///
    /// A create carries no idempotency key: it is retried only where it surely did not reach the
    /// server or the server answered that it may be. An ambiguous outcome deletes the attempts
    /// it lists, as the client's [`AmbiguousCreate`] says, and answers
    /// [`Error::CreateAmbiguous`].
    pub async fn create_sandbox(&self, request: &CreateSandboxRequest) -> Result<Sandbox> {
        let mut call = Client::json_body(
            self.call(Method::POST, "/v1/sandboxes".to_string(), &[201]),
            request,
        )?;
        call.replay = Replay::Unsent;
        match self.send(call).await {
            Ok(answer) => answer.json("Sandbox"),
            Err(error) if error.public_code() == Some(PublicCode::CreateOutcomeAmbiguous) => {
                Err(self.settle_ambiguous_create(error).await)
            }
            Err(error) => Err(error),
        }
    }

    async fn settle_ambiguous_create(&self, error: Error) -> Error {
        let Error::Api { body, .. } = error else {
            return error;
        };
        let attempts = body.sandbox_ids.clone().unwrap_or_default();
        let mut deleted = Vec::new();
        let mut remaining = Vec::new();
        if self.inner.ambiguous_create == AmbiguousCreate::Keep {
            remaining = attempts;
        } else {
            // Each delete takes a fresh key of its own, whatever key this client was given.
            let cleaner = Client {
                key: None,
                ..self.clone()
            };
            for attempt in attempts {
                let Ok(id) = SandboxId::parse(&attempt) else {
                    remaining.push(attempt);
                    continue;
                };
                match cleaner.delete_sandbox(&id).await {
                    Ok(_) => deleted.push(attempt),
                    Err(error)
                        if matches!(
                            error.public_code(),
                            Some(PublicCode::NotFound | PublicCode::Gone)
                        ) =>
                    {
                        deleted.push(attempt);
                    }
                    Err(_) => remaining.push(attempt),
                }
            }
        }
        CreateAmbiguousSnafu {
            body,
            deleted,
            remaining,
        }
        .build()
    }

    /// `GET /v1/sandboxes`: one page of sandboxes.
    pub async fn list_sandboxes(&self, query: &SandboxQuery) -> Result<SandboxList> {
        let mut call = self.call(Method::GET, "/v1/sandboxes".to_string(), &[200]);
        call.query = query.query()?.as_str().to_string();
        self.send(call).await?.json("SandboxList")
    }

    /// Every sandbox the query matches, page by page.
    pub fn iter_sandboxes(&self, query: SandboxQuery) -> Pager<Sandbox> {
        let client = self.clone();
        let cursor = query.page.cursor.clone();
        Pager::new(cursor, move |cursor| {
            let client = client.clone();
            let mut query = query.clone();
            query.page.cursor = cursor;
            async move {
                let list = client.list_sandboxes(&query).await?;
                Ok(Page {
                    items: list.sandboxes,
                    next_cursor: list.next_cursor,
                    unreached_nodes: list.unreached_nodes,
                    anchors_unread: list.anchors_unread,
                })
            }
        })
    }

    /// `GET /v1/sandboxes/{id}`: the record, with the owner's data-plane address.
    pub async fn get_sandbox(&self, id: &SandboxId) -> Result<Sandbox> {
        self.send(self.call(Method::GET, path(id), &[200]))
            .await?
            .json("Sandbox")
    }

    /// `PATCH /v1/sandboxes/{id}`: changes labels or the lifecycle.
    pub async fn patch_sandbox(
        &self,
        id: &SandboxId,
        request: &PatchSandboxRequest,
    ) -> Result<Sandbox> {
        let call = Client::json_body(self.keyed(Method::PATCH, path(id), &[200])?, request)?;
        self.send(call).await?.json("Sandbox")
    }

    /// `DELETE /v1/sandboxes/{id}`: kills or deletes the sandbox; answers the final record.
    pub async fn delete_sandbox(&self, id: &SandboxId) -> Result<Sandbox> {
        self.send(self.keyed(Method::DELETE, path(id), &[200])?)
            .await?
            .json("Sandbox")
    }

    /// `POST /v1/sandboxes/{id}:pause`.
    pub async fn pause_sandbox(
        &self,
        id: &SandboxId,
        request: &PauseRequest,
    ) -> Result<PauseOutcome> {
        let call = Client::json_body(
            self.keyed(Method::POST, action(id, "pause"), &[200, 202])?,
            request,
        )?;
        let answer = self.send(call).await?;
        if answer.status == 202 {
            Ok(PauseOutcome::Archiving(Box::new(answer.json("Operation")?)))
        } else {
            Ok(PauseOutcome::Paused(Box::new(answer.json("Sandbox")?)))
        }
    }

    /// `POST /v1/sandboxes/{id}:resume`.
    pub async fn resume_sandbox(&self, id: &SandboxId, request: &ResumeRequest) -> Result<Sandbox> {
        let call = Client::json_body(
            self.keyed(Method::POST, action(id, "resume"), &[200])?,
            request,
        )?;
        self.send(call).await?.json("Sandbox")
    }

    /// `POST /v1/sandboxes/{id}:snapshot`.
    pub async fn snapshot_sandbox(
        &self,
        id: &SandboxId,
        request: &SnapshotRequest,
    ) -> Result<SnapshotOutcome> {
        let call = Client::json_body(
            self.keyed(Method::POST, action(id, "snapshot"), &[200, 202])?,
            request,
        )?;
        let answer = self.send(call).await?;
        if answer.status == 202 {
            Ok(SnapshotOutcome::Accepted(Box::new(
                answer.json("Operation")?,
            )))
        } else {
            Ok(SnapshotOutcome::Sealed(Box::new(answer.json("Snapshot")?)))
        }
    }

    /// `POST /v1/sandboxes/{id}:fork`.
    pub async fn fork_sandbox(&self, id: &SandboxId, request: &ForkRequest) -> Result<ForkOutcome> {
        let call = Client::json_body(
            self.keyed(Method::POST, action(id, "fork"), &[201, 202])?,
            request,
        )?;
        let answer = self.send(call).await?;
        if answer.status == 202 {
            Ok(ForkOutcome::Accepted(Box::new(answer.json("Operation")?)))
        } else {
            Ok(ForkOutcome::Forked(Box::new(answer.json("ForkResult")?)))
        }
    }

    /// `POST /v1/sandboxes/{id}:rollback`: replaces the VM by a restore of one of its own
    /// checkpoints.
    pub async fn rollback_sandbox(
        &self,
        id: &SandboxId,
        request: &RollbackRequest,
    ) -> Result<Sandbox> {
        let call = Client::json_body(
            self.keyed(Method::POST, action(id, "rollback"), &[200])?,
            request,
        )?;
        self.send(call).await?.json("Sandbox")
    }

    /// `POST /v1/sandboxes/{id}:resize`.
    pub async fn resize_sandbox(&self, id: &SandboxId, request: &ResizeRequest) -> Result<Sandbox> {
        let call = Client::json_body(
            self.keyed(Method::POST, action(id, "resize"), &[200])?,
            request,
        )?;
        self.send(call).await?.json("Sandbox")
    }

    /// `POST /v1/sandboxes/{id}:touch`: the deadline becomes now plus the TTL.
    pub async fn touch_sandbox(&self, id: &SandboxId) -> Result<Sandbox> {
        self.send(self.keyed(Method::POST, action(id, "touch"), &[200])?)
            .await?
            .json("Sandbox")
    }

    /// `POST /v1/sandboxes/{id}:template`: registers the next version of a template from the
    /// sandbox.
    pub async fn publish_sandbox_template(
        &self,
        id: &SandboxId,
        request: &PublishTemplateRequest,
    ) -> Result<Operation> {
        let call = Client::json_body(
            self.keyed(Method::POST, action(id, "template"), &[202])?,
            request,
        )?;
        self.send(call).await?.json("Operation")
    }

    /// `GET /v1/sandboxes/{id}/environment`: names, epoch, revision; no values.
    pub async fn get_environment(&self, id: &SandboxId) -> Result<EnvironmentStatus> {
        self.send(self.call(Method::GET, sub(id, "environment"), &[200]))
            .await?
            .json("EnvironmentStatus")
    }

    /// `PUT /v1/sandboxes/{id}/environment`: a live environment update.
    pub async fn update_environment(
        &self,
        id: &SandboxId,
        request: &UpdateEnvironmentRequest,
    ) -> Result<EnvironmentStatus> {
        let call = Client::json_body(
            self.keyed(Method::PUT, sub(id, "environment"), &[200])?,
            request,
        )?;
        self.send(call).await?.json("EnvironmentStatus")
    }

    /// `GET /v1/sandboxes/{id}/application`.
    pub async fn get_application(&self, id: &SandboxId) -> Result<ApplicationStatus> {
        self.send(self.call(Method::GET, sub(id, "application"), &[200]))
            .await?
            .json("ApplicationStatus")
    }

    /// `POST /v1/sandboxes/{id}/application/restart`.
    pub async fn restart_application(
        &self,
        id: &SandboxId,
        request: &RestartApplicationRequest,
    ) -> Result<ApplicationStatus> {
        let call = Client::json_body(
            self.keyed(Method::POST, sub(id, "application/restart"), &[200])?,
            request,
        )?;
        self.send(call).await?.json("ApplicationStatus")
    }

    /// `GET /v1/sandboxes/{id}/network-policy`: the policy binding's revisions.
    pub async fn get_network_binding(&self, id: &SandboxId) -> Result<NetworkBindingStatus> {
        self.send(self.call(Method::GET, sub(id, "network-policy"), &[200]))
            .await?
            .json("NetworkBindingStatus")
    }

    /// `PUT /v1/sandboxes/{id}/network-policy`: changes the policy selection live.
    pub async fn update_network_binding(
        &self,
        id: &SandboxId,
        request: &UpdateNetworkPolicyRequest,
    ) -> Result<NetworkBindingStatus> {
        let call = Client::json_body(
            self.keyed(Method::PUT, sub(id, "network-policy"), &[200])?,
            request,
        )?;
        self.send(call).await?.json("NetworkBindingStatus")
    }

    /// `GET /v1/sandboxes/{id}/usage`.
    pub async fn get_usage(&self, id: &SandboxId) -> Result<SandboxUsage> {
        self.send(self.call(Method::GET, sub(id, "usage"), &[200]))
            .await?
            .json("SandboxUsage")
    }

    /// `GET /v1/sandboxes/{id}/diagnostics`.
    pub async fn get_diagnostics(
        &self,
        id: &SandboxId,
        query: &DiagnosticsQuery,
    ) -> Result<SandboxDiagnostics> {
        if let Some(limit) = query.limit
            && !(1..=2000).contains(&limit)
        {
            return InvalidArgumentSnafu {
                what: "limit",
                reason: format!("a diagnostics limit is 1 to 2,000, not {limit}"),
            }
            .fail();
        }
        let mut text = Query::default();
        text.push_opt("from_ms", query.from_ms);
        text.push_opt("to_ms", query.to_ms);
        text.push_opt("limit", query.limit);
        let mut call = self.call(Method::GET, sub(id, "diagnostics"), &[200]);
        call.query = text.as_str().to_string();
        self.send(call).await?.json("SandboxDiagnostics")
    }

    /// `POST /v1/sandboxes/{id}/diagnostics/sentry-dumps`: a read of each sentry's dump.
    pub async fn dump_sentries(
        &self,
        id: &SandboxId,
        request: &SandboxSentryDumpsRequest,
    ) -> Result<SandboxSentryDumps> {
        let call = Client::json_body(
            self.call(Method::POST, sub(id, "diagnostics/sentry-dumps"), &[200]),
            request,
        )?;
        self.send(call).await?.json("SandboxSentryDumps")
    }

    /// `POST /v1/sandboxes/{id}/exports`.
    pub async fn create_export(
        &self,
        id: &SandboxId,
        request: &ExportRequest,
    ) -> Result<SandboxExports> {
        let call = Client::json_body(
            self.keyed(Method::POST, sub(id, "exports"), &[200])?,
            request,
        )?;
        self.send(call).await?.json("SandboxExports")
    }

    /// `GET /v1/sandboxes/{id}/exports`.
    pub async fn list_exports(&self, id: &SandboxId) -> Result<SandboxExports> {
        self.send(self.call(Method::GET, sub(id, "exports"), &[200]))
            .await?
            .json("SandboxExports")
    }

    /// `POST /v1/sandboxes/{id}/connect`: a renewed connect ticket. Issuing has no effect to
    /// repeat, so it carries no key.
    pub async fn issue_connect_ticket(&self, id: &SandboxId) -> Result<ConnectTicket> {
        self.send(self.call(Method::POST, sub(id, "connect"), &[200]))
            .await?
            .json("ConnectTicket")
    }

    /// `POST /v1/sandboxes/{id}/ingress`: an ingress ticket for one port and its URL.
    pub async fn issue_ingress_ticket(
        &self,
        id: &SandboxId,
        request: &IngressTicketRequest,
    ) -> Result<IngressTicket> {
        let call = Client::json_body(self.call(Method::POST, sub(id, "ingress"), &[200]), request)?;
        self.send(call).await?.json("IngressTicket")
    }

    /// `POST /v1/sandboxes/{id}/ports/{port}/ticket`: a ticket for a raw stream to one port. It is
    /// what may leave the caller's hands, where a connect ticket would open the agent too.
    pub async fn issue_port_ticket(
        &self,
        id: &SandboxId,
        port: u16,
        request: &PortTicketRequest,
    ) -> Result<PortTicket> {
        let path = sub(id, &format!("ports/{port}/ticket"));
        let call = Client::json_body(self.call(Method::POST, path, &[200]), request)?;
        self.send(call).await?.json("PortTicket")
    }
}
