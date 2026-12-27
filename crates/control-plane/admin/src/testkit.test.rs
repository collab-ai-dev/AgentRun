//! The store that the jobs' tests run on, against the store's own logic: the same calls in the
//! same order get the same answers from both. Where the stand-in is kinder, a job passes its tests
//! and fails in a cell.

use agentrun_cp_store::backend::sqlite::SqliteDatabase;
use agentrun_cp_store::backend::{Access, Clock as StoreClock, Database, Tx};
use agentrun_cp_store::logic::{Limits, operations, tenures};
use agentrun_cp_store::{CallBounds, Store};
use agentrun_identity::{ArtifactId, ArtifactPurpose};
use proptest::prelude::*;

use super::*;

/// How many operations a sequence works on; the next one is never created.
const OPERATIONS: u128 = 3;
const HOLDERS: [&str; 2] = ["pass-a", "pass-b"];

impl StoreClock for ManualClock {
    fn now_ms(&self) -> i64 {
        Clock::now_ms(self)
    }
}

#[derive(Clone, Debug)]
enum Step {
    Claim {
        holder: usize,
        ttl_secs: u64,
    },
    Lease {
        operation: u128,
        holder: usize,
        ttl_secs: u64,
    },
    Update {
        operation: u128,
        holder: usize,
        /// How far behind the fence and the revision are that the caller knows.
        fence_behind: u64,
        revision_behind: u64,
        status: OperationStatus,
        phase: OperationPhase,
        progress: Option<ArtifactProgressState>,
        says_why: bool,
    },
    Fail {
        operation: u128,
    },
    Pending {
        limit: u32,
    },
    Expired {
        limit: u32,
    },
    Wait {
        ms: i64,
    },
}

fn step() -> impl Strategy<Value = Step> {
    let operation = || 1..=OPERATIONS + 1;
    let behind = || prop_oneof![4 => Just(0_u64), 1 => Just(1_u64)];
    let status = prop_oneof![
        1 => Just(OperationStatus::Accepted),
        6 => Just(OperationStatus::Running),
        1 => Just(OperationStatus::Failed),
        1 => Just(OperationStatus::Completed),
    ];
    let phase = prop_oneof![
        Just(OperationPhase::Validating),
        Just(OperationPhase::Checkpointing),
        Just(OperationPhase::Finalizing),
    ];
    let progress = prop::option::of(prop_oneof![
        Just(ArtifactProgressState::Publishing),
        Just(ArtifactProgressState::Ready),
        Just(ArtifactProgressState::PublicationFailed),
    ]);
    let ends = (status, phase, progress, any::<bool>());
    prop_oneof![
        1 => (0..2_usize, 5..20_u64)
            .prop_map(|(holder, ttl_secs)| Step::Claim { holder, ttl_secs }),
        3 => (operation(), 0..2_usize, 5..20_u64).prop_map(|(operation, holder, ttl_secs)| {
            Step::Lease { operation, holder, ttl_secs }
        }),
        6 => (operation(), 0..2_usize, behind(), behind(), ends).prop_map(
            |(operation, holder, fence_behind, revision_behind, ends)| {
                let (status, phase, progress, says_why) = ends;
                Step::Update {
                    operation,
                    holder,
                    fence_behind,
                    revision_behind,
                    status,
                    phase,
                    progress,
                    says_why,
                }
            }
        ),
        1 => operation().prop_map(|operation| Step::Fail { operation }),
        1 => (1..4_u32).prop_map(|limit| Step::Pending { limit }),
        1 => (1..4_u32).prop_map(|limit| Step::Expired { limit }),
        2 => (1..12_000_i64).prop_map(|ms| Step::Wait { ms }),
    ]
}

/// An answer, or the status and the code of the refusal.
type Answer = Result<String, (Option<u16>, Option<InternalErrorCode>)>;

struct Pair {
    clock: Arc<ManualClock>,
    fake: FakeStore,
    real: Store,
}

fn id(operation: u128) -> agentrun_identity::Uuid {
    agentrun_identity::Uuid::from_bytes(operation.to_be_bytes())
}

fn why() -> InternalError {
    InternalError {
        code: InternalErrorCode::Internal,
        message: "it did not work".to_owned(),
        ..InternalError::default()
    }
}

/// A pause, which only the commit of its archive ends; a snapshot; and a fork whose one child is
/// settled and whose checkpoint is to be published.
fn asked(operation: u128) -> OperationCreateRequest {
    let tenant = "tenant01".to_owned();
    let request = OperationCreateRequest {
        operation_id: id(operation),
        tenant_id: tenant.clone(),
        idempotency_key: format!("key-{operation}"),
        request_digest: format!("sha256:{operation:064x}"),
        sandbox_id: Some(sid(&tenant, operation)),
        kind: OperationKind::Pause,
        requested_completion: RequestedCompletion::ArchiveCommitted,
        deadline: T0 + 20_000 * operation as i64,
        ..OperationCreateRequest::default()
    };
    if operation == 1 {
        return request;
    }
    let artifact_id = ArtifactId::of_operation(
        false,
        TenantId::parse(&tenant).unwrap(),
        OperationId::from_uuid(id(operation)),
        ArtifactPurpose::ForkSource,
    )
    .to_string();
    let mut source = NodeForkSourceRequest {
        artifact_id: artifact_id.clone(),
        ..NodeForkSourceRequest::default()
    };
    source.mutation.operation_id = id(operation);
    source.mutation.tenant_id = tenant.clone();
    let child = InternalOperationChild {
        state: OperationChildState::Rejected,
        ..InternalOperationChild::default()
    };
    OperationCreateRequest {
        kind: OperationKind::Fork,
        requested_completion: RequestedCompletion::ChildrenTerminalAndArtifactReady,
        coordinator_plan: Some(CoordinatorPlan {
            source_node: Some(NodeInstanceKey::default()),
            fork_source_request: Some(source),
            ..CoordinatorPlan::default()
        }),
        artifact_stage: Some(ArtifactStageRequest {
            artifact_id,
            tenant_id: tenant.clone(),
            created_by: tenant,
            operation_id: id(operation),
            ..ArtifactStageRequest::default()
        }),
        children: (operation == 3).then_some(child).into_iter().collect(),
        ..request
    }
}

impl Pair {
    fn new() -> Self {
        let clock = ManualClock::new();
        let database = SqliteDatabase::open_in_memory(clock.clone()).unwrap();
        let pair = Pair {
            fake: FakeStore::new(clock.clone()),
            real: Store::new(Database::Sqlite(database), CallBounds::default()),
            clock,
        };
        for operation in 1..=OPERATIONS {
            let request = asked(operation);
            let created = pair
                .real
                .call_blocking(Access::Write, &|tx| {
                    operations::create(tx, &request, &Limits::default())
                })
                .unwrap();
            pair.fake.add_operation(created.view);
        }
        pair
    }

    fn real<T: std::fmt::Debug>(
        &self,
        call: &dyn Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<T>,
    ) -> Answer {
        match self.real.call_blocking(Access::Write, call) {
            Ok(answer) => Ok(format!("{answer:?}")),
            Err(error) => Err((Some(error.http_status()), Some(error.wire_code()))),
        }
    }

    /// What the two answered to one step.
    async fn both(&self, step: &Step) -> (Answer, Answer) {
        match step {
            Step::Claim { holder, ttl_secs } => {
                let claim = ReapLeaseClaim {
                    holder: HOLDERS[*holder].to_owned(),
                    lease_ttl_secs: *ttl_secs,
                    release: None,
                };
                (
                    told(self.fake.claim_tenure("default", &claim).await),
                    self.real(&|tx| tenures::claim(tx, "default", &claim)),
                )
            }
            Step::Lease {
                operation,
                holder,
                ttl_secs,
            } => {
                let (id, request) = (
                    id(*operation),
                    OperationLeaseRequest {
                        holder: HOLDERS[*holder].to_owned(),
                        ttl_secs: *ttl_secs,
                    },
                );
                (
                    told(self.fake.lease_operation(id, &request).await),
                    self.real(&|tx| operations::lease(tx, &id, &request)),
                )
            }
            Step::Update {
                operation,
                holder,
                fence_behind,
                revision_behind,
                status,
                phase,
                progress,
                says_why,
            } => {
                let id = id(*operation);
                let (fence, revision, children) = {
                    let state = self.fake.state.lock();
                    (
                        state.leases.get(&id).map_or(1, |(_, fence, _)| *fence),
                        state.operations.get(&id).map_or(1, |view| view.revision),
                        (state.operations.get(&id))
                            .map_or_else(Vec::new, |view| view.children.clone()),
                    )
                };
                let update = OperationUpdateRequest {
                    expected_revision: revision.saturating_sub(*revision_behind),
                    holder: HOLDERS[*holder].to_owned(),
                    lease_fence: fence.saturating_sub(*fence_behind),
                    status: *status,
                    phase: *phase,
                    children,
                    artifact_progress: progress.map(|state| ArtifactProgress {
                        state,
                        ..ArtifactProgress::default()
                    }),
                    error: says_why.then(why),
                    ..OperationUpdateRequest::default()
                };
                (
                    told(self.fake.update_operation(id, &update).await),
                    self.real(&|tx| operations::update(tx, &id, &update)),
                )
            }
            Step::Fail { operation } => {
                let id = id(*operation);
                let failure = OperationFailureRequest {
                    error: why(),
                    caller: None,
                };
                (
                    told(self.fake.fail_operation(id, &failure).await),
                    self.real(&|tx| operations::fail(tx, &id, &failure)),
                )
            }
            // A stamp and a cursor are each store's own: the pages have to be the same.
            Step::Pending { limit } => (
                self.fake_pending(*limit).await,
                self.real(&|tx| {
                    let (mut pages, mut after) = (Vec::new(), 0);
                    loop {
                        let page = operations::pending(tx, &[], after, i64::from(*limit))?;
                        pages.push(page.events.into_iter().map(|e| e.operation).collect());
                        let Some(next) = page.next else {
                            return Ok::<Vec<Vec<_>>, _>(pages);
                        };
                        after = next;
                    }
                }),
            ),
            Step::Expired { limit } => {
                let now = Clock::now_ms(&*self.clock);
                (
                    self.fake_expired(now, *limit).await,
                    self.real(&|tx| {
                        let (mut pages, mut after) = (Vec::new(), None);
                        loop {
                            let limit = i64::from(*limit);
                            let page = operations::expired(tx, &[], now, after.as_ref(), limit)?;
                            pages.push(page.operations);
                            let Some(next) = page.next else {
                                return Ok(pages);
                            };
                            after = Some(operations::ExpiredAfter::parse(&next)?);
                        }
                    }),
                )
            }
            Step::Wait { ms } => {
                self.clock.advance(*ms);
                (Ok(String::new()), Ok(String::new()))
            }
        }
    }

    async fn fake_pending(&self, limit: u32) -> Answer {
        let (mut pages, mut after) = (Vec::new(), 0);
        loop {
            let page = match self.fake.pending_operations(&[], after, limit).await {
                Ok(page) => page,
                Err(error) => return told::<()>(Err(error)),
            };
            pages.push(page.events.into_iter().map(|e| e.operation).collect());
            let Some(next) = page.next else {
                return told::<Vec<Vec<_>>>(Ok(pages));
            };
            after = next;
        }
    }

    async fn fake_expired(&self, now: i64, limit: u32) -> Answer {
        let (mut pages, mut after) = (Vec::new(), None::<String>);
        loop {
            let page = self.fake.expired_operations(now, after.as_deref(), limit);
            let page = match page.await {
                Ok(page) => page,
                Err(error) => return told::<()>(Err(error)),
            };
            pages.push(page.operations);
            if page.next.is_none() {
                return told(Ok(pages));
            }
            after = page.next;
        }
    }
}

fn told<T: std::fmt::Debug>(answer: CallResult<T>) -> Answer {
    match answer {
        Ok(answer) => Ok(format!("{answer:?}")),
        Err(error) => Err((error.status(), error.code())),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    #[test]
    fn the_stand_in_answers_as_the_store(steps in prop::collection::vec(step(), 1..60)) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let pair = Pair::new();
        for (nth, step) in steps.iter().enumerate() {
            let (fake, real) = runtime.block_on(pair.both(step));
            prop_assert_eq!(fake, real, "step {}: {:?}", nth, step);
        }
    }
}
