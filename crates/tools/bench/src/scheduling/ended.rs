//! A round that admits one create, where the engine remembers nothing and where it remembers
//! many operations that ended: what is over must cost a round nothing.

use std::hint::black_box;
use std::time::Instant;

use agentrun_cp_placement::board::FaultBoard;
use agentrun_cp_placement::claims::InFlightClaims;
use agentrun_cp_placement::engine::{Context, CreateKind, PlaceRequest, PlacementEngine};
use agentrun_cp_placement::takes::TakeBoard;
use agentrun_cp_placement::view::NodeView;
use agentrun_identity::{OperationId, SchedulerInstanceId, TenantId};
use agentrun_scheduling::{DomainId, PlacementSettings, TenantTerms, UnixMs};
use serde::Serialize;

use crate::cli::PartsArgs;
use crate::draw::uuid;
use crate::error::{Result, refuse};
use crate::parts::{Creates, NOW, cell, failed, operation};
use crate::report::Quantiles;

/// The rounds of the two engines, taken in turns.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Remembered {
    pub(crate) nodes: usize,
    pub(crate) ended: usize,
    pub(crate) fresh_us: Quantiles,
    pub(crate) remembering_us: Quantiles,
}

/// An engine and what it reads, driven on this thread.
struct Driven {
    engine: PlacementEngine,
    view: NodeView,
    board: FaultBoard,
    claims: InFlightClaims,
    takes: TakeBoard,
    tenant: TenantId,
    entered: usize,
}

impl Driven {
    fn new(nodes: usize) -> Result<Self> {
        let domain = DomainId::default_domain();
        let scheduler = SchedulerInstanceId::from_uuid(uuid(9, 0));
        let mut engine = PlacementEngine::new(PlacementSettings::default(), scheduler, domain)
            .map_err(failed("starting an engine"))?;
        let Some(tenant) = TenantId::from_value(1) else {
            return refuse("a tenant", "one is no value of a tenant");
        };
        let terms = TenantTerms {
            max_queued_operations: u32::MAX,
            max_admitted_operations: u32::MAX,
            max_running_sandboxes: u32::MAX,
            ..TenantTerms::default()
        };
        engine
            .set_terms(tenant, terms)
            .map_err(failed("setting a tenant's terms"))?;
        Ok(Driven {
            engine,
            view: cell(nodes, 1, false)?.0,
            board: FaultBoard::new(),
            claims: InFlightClaims::new(),
            takes: TakeBoard::new(),
            tenant,
            entered: 0,
        })
    }

    fn enter(&mut self, creates: &Creates) -> Result<OperationId> {
        let operation = operation(self.entered);
        self.entered += 1;
        let request = PlaceRequest {
            operation,
            tenant: self.tenant,
            arrival: NOW,
            not_after: NOW.plus(60_000),
            queue_until: UnixMs(u64::MAX),
            request: creates.request.clone(),
            meanings: creates.meanings.clone(),
            constraints: creates.constraints.clone(),
            workload: b"{}".to_vec(),
            kind: CreateKind::Create { stock: None },
        };
        match self.engine.submit(request, NOW) {
            Ok(()) => Ok(operation),
            Err(refused) => refuse("a create", format!("{refused:?}")),
        }
    }

    /// Admits one create and has it choose its node; answers what the round took.
    fn round(&mut self, creates: &Creates) -> Result<u64> {
        self.enter(creates)?;
        let mut context = Context {
            view: &mut self.view,
            board: &self.board,
            claims: &self.claims,
            takes: &self.takes,
        };
        let began = Instant::now();
        let round = self.engine.round(&mut context, NOW);
        let took = u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX);
        round.map_err(failed("a round"))?;
        black_box(self.engine.take_chosen(&mut context, NOW));
        Ok(took)
    }
}

pub(crate) fn rounds(nodes: usize, args: &PartsArgs) -> Result<Remembered> {
    let creates = Creates::new()?;
    let (mut fresh, mut remembering) = (Driven::new(nodes)?, Driven::new(nodes)?);
    for _ in 0..args.ended {
        let operation = remembering.enter(&creates)?;
        remembering.engine.cancel(operation, NOW);
    }
    remembering.engine.take_effects();
    let kept = remembering.engine.operations();
    if kept < args.ended {
        return refuse("an engine", format!("it remembers {kept} operations"));
    }
    // One round of each in turns, after a tenth more to warm up.
    let warm = args.rounds.div_ceil(10);
    let (mut without, mut with) = (Vec::new(), Vec::new());
    for round in 0..warm + args.rounds {
        let took = [fresh.round(&creates)?, remembering.round(&creates)?];
        if round >= warm {
            without.push(took[0]);
            with.push(took[1]);
        }
    }
    Ok(Remembered {
        nodes,
        ended: args.ended,
        fresh_us: Quantiles::of(without, 1e3).unwrap_or_default(),
        remembering_us: Quantiles::of(with, 1e3).unwrap_or_default(),
    })
}
