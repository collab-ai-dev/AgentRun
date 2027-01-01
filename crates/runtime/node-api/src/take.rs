//! A take of warm stock as it travels, read once for both ways it arrives: the control route a
//! create asks first, and the placement channel, whose take redeems an offer of idle stock.

use std::time::Duration;

use agentrun_identity::{InstanceId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_node::{CreateOutcome, EngineError, LaneKind, StartOptions, TakeRequest};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::error::{IdentitySnafu, NodeApiError, Result};
use crate::record::{beside, created_record};
use crate::server::Shared;

/// How a take ended that no fault ended.
#[derive(Debug)]
pub(crate) enum Took {
    /// It took a sandbox.
    Sandbox {
        /// The sandbox.
        sandbox: SandboxId,
        /// Its record.
        record: Box<internal::NodeSandboxRecord>,
        /// The node's capacity revision as the take ended.
        capacity_revision: u64,
    },
    /// No idle stock of the key served it.
    NoWarm {
        /// A probe holds all of the key's idle stock: asked again at once, the node may serve it.
        stock_held: bool,
    },
    /// It picked stock and failed, and that stock is gone with it.
    Lost {
        /// The stock.
        sandbox: SandboxId,
        /// Whether it ended for certain.
        ended: bool,
        /// Why the take failed.
        error: Box<NodeApiError>,
    },
}

/// Whether the node reaches now all that a network `needs` of it. The cell chose the node by what
/// it stated last. A node that looks at nothing states nothing, and is not held to it.
fn reaches<D: Driver + 'static>(
    shared: &Shared<D>,
    needs: &[internal::NodeNetworkRequirement],
) -> bool {
    if needs.is_empty() {
        return true;
    }
    shared.settings.network_reach.as_ref().is_none_or(|reach| {
        let reached = reach.reached();
        needs.iter().all(|need| reached.contains(need))
    })
}

/// Takes idle stock as `take` asks: the `offered` sandbox alone where one is named, and within
/// `left` of its caller where that is known.
pub(crate) async fn run<D: Driver + 'static>(
    shared: &Shared<D>,
    take: &internal::NodeTakeRequest,
    offered: Option<SandboxId>,
    left: Option<Duration>,
) -> Result<Took> {
    let diagnostics = crate::start::diagnostics_of(take.diagnostics.as_ref())?;
    if take
        .replica_period_secs
        .is_some_and(|period| period < crate::mobility::MIN_REPLICA_PERIOD_SECS)
    {
        return Err(NodeApiError::invalid(
            "a replica period is at least 30 seconds",
        ));
    }
    let tenant = TenantId::parse(&take.tenant_id).context(IdentitySnafu { what: "tenant" })?;
    let budget = [take.budget_ms.map(Duration::from_millis), left]
        .into_iter()
        .flatten()
        .fold(
            shared.engine.settings().max_create_budget,
            |least, bound| least.min(bound.max(Duration::from_millis(1))),
        );
    let read = tokio::time::Instant::now();
    crate::start::ensure_policies(
        &shared.settings.native(),
        shared.settings.policy_sync.as_ref(),
        &tenant,
        &take.network,
        budget,
    )
    .await?;
    let restarted = take.restart_application.unwrap_or(false);
    let request = TakeRequest {
        operation_id: OperationId::from_uuid(take.operation_id),
        target_instance: Some(shared.engine.identity().instance()),
        tenant,
        key: take.key.clone(),
        offered,
        budget: budget
            .saturating_sub(read.elapsed())
            .max(Duration::from_millis(1)),
        lifecycle: crate::start::lifecycle_policy(&take.effective_lifecycle),
        labels: take.labels.clone().into_iter().collect(),
        metadata: std::collections::BTreeMap::new(),
        restart_application: restarted,
    };
    let mut options = StartOptions {
        mounts: crate::start::live_mounts(take.mounts.as_ref(), take.live_fs.as_ref())?,
        network: crate::start::network_binding(&take.network, &tenant, &shared.settings.native())?,
        network_unreached: !reaches(shared, &take.network.required_capabilities),
        environment: take.env.clone().unwrap_or_default().into_iter().collect(),
        toolkits: crate::start::toolkit_start(
            take.toolkit_mounts.as_ref(),
            take.export_path.as_ref(),
        ),
        early_kill: take.memory_guard.as_ref().map(|guard| guard.early_kill),
        idle_reclaim: crate::start::idle_reclaim_of(take.idle_reclaim.as_ref())?,
        diagnostics,
        replica_period_secs: take.replica_period_secs,
        ..StartOptions::default()
    };
    let owner = shared.owner.clone();
    // Stock that runs is handed over in milliseconds, also while every place of the starts is
    // taken by guests that boot.
    let (lane, place) = if shared.engine.take_starts_a_guest(&request) {
        // Before it waits for the lane: past the gate's bound another node may take it.
        (LaneKind::Starts, Some(shared.engine.hold_take()?))
    } else {
        (LaneKind::Mutations, None)
    };
    options.place_held = place.is_some();
    shared
        .run(lane, move |engine| {
            let _place = place;
            match engine.take_with(request, options) {
                Ok(CreateOutcome { sandbox, .. }) => Ok(Took::Sandbox {
                    sandbox: sandbox.sandbox_id(),
                    record: Box::new(created_record(
                        &sandbox,
                        &owner,
                        beside(engine, &sandbox),
                        restarted,
                    )?),
                    capacity_revision: engine.capacity_revision(),
                }),
                Err(EngineError::NoWarm { stock_held, .. }) => Ok(Took::NoWarm { stock_held }),
                Err(error @ EngineError::TakeFailed { sandbox, ended, .. }) => Ok(Took::Lost {
                    sandbox,
                    ended,
                    error: Box::new(error.into()),
                }),
                Err(error) => Err(error.into()),
            }
        })
        .await
}

/// Whether `named` is this node and this incarnation of it.
pub(crate) fn names_this_node<D: Driver + 'static>(
    shared: &Shared<D>,
    named: &internal::NodeInstanceKey,
) -> bool {
    let identity = shared.engine.identity();
    named.node_id == identity.node_id().as_str()
        && InstanceId::from_uuid(named.instance_uid) == identity.instance()
}
