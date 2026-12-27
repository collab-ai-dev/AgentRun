//! The E2B facade's backend: each facade call runs the native operation in process, with the
//! caller authorized by the replica's own tables and its rate checked by the replica's own
//! limiter. The facade holds no state, no limiter and no credential store of its own.

use std::collections::BTreeSet;
use std::sync::Arc;

use agentrun_api::models as public;
use agentrun_cp_e2b::{
    Caller, E2bKey, FacadeBackend, ImageDaemon, NativeError, NativeListQuery, PauseOutcome,
    RateDecision, RateGroup, ResolvedTemplate, Startup, create::restore,
};
use agentrun_domain::{IdempotencyKey, TemplatePin};
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{SandboxId, TemplateVersion};
use parking_lot::Mutex;

use crate::answer::same_shape;
use crate::auth::Auth;
use crate::catalog::Catalog;
use crate::clock::Clock;
use crate::error::{ApiError, native};
use crate::list::Gaps;
use crate::metrics::{ConnectWait, FacadeStart, REPLICA_METRICS};
use crate::policy::TenantCaller;
use crate::rate::InFlight;
use crate::service::{ApiService, ListQuery, Paused};
use crate::tools::ToolsCatalog;

/// The API server's side of the E2B facade.
#[derive(Debug)]
pub struct FacadeService {
    service: Arc<ApiService>,
    auth: Arc<Auth>,
    catalog: Arc<Catalog>,
    tools: Arc<ToolsCatalog>,
    clock: Arc<dyn Clock>,
    unknown_fields: Mutex<BTreeSet<String>>,
}

/// The fields no qualified SDK release sends whose names the replica keeps. A client names them, so past
/// this many it counts them and logs no more.
const UNKNOWN_FIELDS_KEPT: usize = 32;

const OTHER: OperationKind = OperationKind::Other;

impl FacadeService {
    /// The backend over the service layer.
    pub fn new(
        service: Arc<ApiService>,
        auth: Arc<Auth>,
        catalog: Arc<Catalog>,
        tools: Arc<ToolsCatalog>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        FacadeService {
            service,
            auth,
            catalog,
            tools,
            clock,
            unknown_fields: Mutex::default(),
        }
    }

    fn caller(&self, caller: &Caller) -> Result<TenantCaller, NativeError> {
        self.auth
            .tenant_of(caller.tenant, caller.credential_epoch)
            .map_err(|e| native(e, OTHER))
    }
}

fn other(error: ApiError) -> NativeError {
    native(error, OTHER)
}

impl FacadeBackend for FacadeService {
    type Place = InFlight;

    fn authorize(&self, key: &E2bKey) -> Result<Option<Caller>, NativeError> {
        let caller = self.auth.facade_tenant(key).map_err(other)?;
        Ok(caller.map(|caller| Caller {
            tenant: caller.tenant,
            credential_epoch: caller.epoch,
        }))
    }

    fn check_rate(&self, caller: &Caller, group: RateGroup) -> RateDecision {
        self.auth.check_rate(caller.tenant, group)
    }

    fn enter(&self, caller: &Caller, group: RateGroup) -> Result<InFlight, NativeError> {
        self.auth.enter(caller.tenant, group).map_err(other)
    }

    fn now_unix_ms(&self) -> u64 {
        self.clock.unix_ms()
    }

    fn image_daemon(&self, tools_image: &str) -> ImageDaemon {
        self.tools.daemon_of(tools_image)
    }

    async fn resolve_template(
        &self,
        caller: &Caller,
        template: &TemplatePin,
    ) -> Result<ResolvedTemplate, NativeError> {
        let pin = template.clone().registered().map_err(|_| {
            NativeError::code(PublicCode::NotFound, format!("no template {template}"))
        })?;
        let record = self
            .catalog
            .template(caller.tenant, &pin)
            .await
            .map_err(other)?;
        let version = u32::try_from(record.version)
            .ok()
            .and_then(|v| TemplateVersion::new(pin.name().clone(), v).ok())
            .ok_or_else(|| {
                NativeError::code(PublicCode::Internal, "a template version is out of range")
            })?;
        let image = record.tools.as_ref().map(|t| &t.image);
        let begin = self
            .service
            .creator()
            .startup_of(
                &self.caller(caller)?,
                &record,
                &restore(template.to_string()),
            )
            .map_err(other)?;
        Ok(ResolvedTemplate {
            version,
            artifact_id: record.artifact_id.clone(),
            envd: record.start.as_ref().and_then(|s| s.envd).unwrap_or(false),
            envd_version: image.and_then(|i| i.envd_version.clone()),
            startup: begin.startup,
            size: begin.size,
            boots: begin.boots,
            mount_slots: record
                .mount_slots
                .as_ref()
                .map(|slots| same_shape("mount slots", slots))
                .transpose()
                .map_err(other)?
                .unwrap_or_default(),
        })
    }

    fn refuses_field(&self, field: &str) {
        REPLICA_METRICS.e2b_unknown_fields_total.inc();
        let mut seen = self.unknown_fields.lock();
        if seen.len() < UNKNOWN_FIELDS_KEPT && seen.insert(field.to_owned()) {
            tracing::info!(
                field,
                qualified = agentrun_cp_e2b::QUALIFIED_SDK,
                "a request through the E2B facade has a field its qualified SDK release does not send"
            );
        }
    }

    fn starts_from(&self, startup: Startup) {
        let from = match startup {
            Startup::Restorable => FacadeStart::Startup,
            Startup::Unprepared => FacadeStart::Unprepared,
            Startup::OtherNetwork => FacadeStart::OtherNetwork,
            Startup::NoNode => FacadeStart::NoNode,
            Startup::OtherSize => FacadeStart::OtherSize,
        };
        REPLICA_METRICS.e2b_starts_total.with(from).inc();
    }

    fn waits_for(&self, state: public::SandboxState) {
        let wait = match state {
            public::SandboxState::Creating => ConnectWait::Creating,
            public::SandboxState::Archiving => ConnectWait::Archiving,
            _ => ConnectWait::Pausing,
        };
        REPLICA_METRICS.e2b_connect_waits_total.with(wait).inc();
    }

    fn ends_unanswered(&self) {
        REPLICA_METRICS.e2b_unanswered_total.inc();
    }

    fn default_network(
        &self,
        caller: &Caller,
        source: &public::CreateSource,
    ) -> Result<public::NetworkInput, NativeError> {
        self.service
            .creator()
            .network_of(caller.tenant, source)
            .map_err(other)
    }

    async fn create(
        &self,
        caller: &Caller,
        request: public::CreateSandboxRequest,
    ) -> Result<public::Sandbox, NativeError> {
        let caller = self.caller(caller)?;
        self.service
            .create(&caller, request)
            .await
            .map_err(|e| native(e, OperationKind::Create))
    }

    async fn get(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
    ) -> Result<public::Sandbox, NativeError> {
        let caller = self.caller(caller)?;
        self.service.get(&caller, sandbox).await.map_err(other)
    }

    async fn list(
        &self,
        caller: &Caller,
        query: NativeListQuery,
    ) -> Result<public::SandboxList, NativeError> {
        let caller = self.caller(caller)?;
        self.service
            .list(
                &caller,
                ListQuery {
                    limit: Some(query.limit.get()),
                    cursor: query.cursor,
                    states: query.states,
                    labels: query.labels,
                    gaps: Gaps::Lost,
                },
            )
            .await
            .map_err(other)
    }

    async fn kill(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        key: IdempotencyKey,
    ) -> Result<public::Sandbox, NativeError> {
        let caller = self.caller(caller)?;
        self.service
            .kill(&caller, sandbox, &key)
            .await
            .map(|r| r.body)
            .map_err(other)
    }

    async fn pause(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: public::PauseRequest,
        key: IdempotencyKey,
    ) -> Result<PauseOutcome, NativeError> {
        let caller = self.caller(caller)?;
        let reply = self
            .service
            .pause(&caller, sandbox, request, &key)
            .await
            .map_err(other)?;
        Ok(match reply.body {
            Paused::Record(record) => PauseOutcome::Paused(record),
            Paused::Operation(operation) => PauseOutcome::Accepted(operation),
        })
    }

    async fn operation(
        &self,
        caller: &Caller,
        operation: &public::Operation,
    ) -> Result<public::Operation, NativeError> {
        let caller = self.caller(caller)?;
        let id = agentrun_identity::Uuid::parse(&operation.operation_id)
            .map_err(|_| other(ApiError::refused(PublicCode::NotFound, "no such operation")))?;
        self.service
            .operation(caller.tenant, id)
            .await
            .map_err(other)
    }

    async fn resume(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: public::ResumeRequest,
        key: IdempotencyKey,
    ) -> Result<public::Sandbox, NativeError> {
        let caller = self.caller(caller)?;
        self.service
            .resume(&caller, sandbox, request, &key)
            .await
            .map(|r| r.body)
            .map_err(other)
    }

    async fn patch(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: public::PatchSandboxRequest,
        key: IdempotencyKey,
    ) -> Result<public::Sandbox, NativeError> {
        let caller = self.caller(caller)?;
        self.service
            .patch(&caller, sandbox, request, &key)
            .await
            .map(|r| r.body)
            .map_err(other)
    }

    async fn touch(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        key: IdempotencyKey,
    ) -> Result<public::Sandbox, NativeError> {
        let caller = self.caller(caller)?;
        self.service
            .touch(&caller, sandbox, &key)
            .await
            .map(|r| r.body)
            .map_err(other)
    }

    async fn usage(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
    ) -> Result<public::SandboxUsage, NativeError> {
        let caller = self.caller(caller)?;
        self.service
            .read_document::<agentrun_internal_api::models::SandboxUsage, _>(
                &caller,
                sandbox,
                "usage",
                &[],
            )
            .await
            .map_err(other)
    }

    async fn issue_ticket(
        &self,
        caller: &Caller,
        sandbox: SandboxId,
        request: public::IngressTicketRequest,
    ) -> Result<public::IngressTicket, NativeError> {
        let caller = self.caller(caller)?;
        self.service
            .ingress(&caller, sandbox, &request)
            .map_err(other)
    }
}
