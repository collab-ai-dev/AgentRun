//! The agent: the state every connection shares, and the start of each connection.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_agent_state::{
    AgentBounds, ByteBudget, IdempotencyLimits, IdempotencyTable, ProcessRef, ProcessTable,
    Resolution, RingLimits, SeedLedger, UploadLedger,
};
use agentrun_guest_wire::operations::{AgentResponse, TransferResult};
use parking_lot::Mutex;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};

use crate::hooks::Hooks;
use crate::platform::GuestPlatform;
use crate::process::{Budgets, Process};
use crate::rest::Rest;
use crate::supervise::{SupervisionTimings, Supervisor};
use crate::transfer::{Upload, UploadEnd};

/// The silence after which a connection sends a keepalive.
pub const KEEPALIVE_AFTER: Duration = Duration::from_secs(15);

/// A remembered or awaited outcome: an answer, or a refusal.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Reply {
    Answer(AgentResponse),
    Refused(agentrun_guest_wire::AgentError),
}

pub(crate) type Waiter = oneshot::Sender<Resolution<Reply>>;

/// Unreaped leaders by PID.
pub(crate) type PidMap = std::collections::HashMap<u32, Arc<Process>>;

/// The job semaphores of each request class and the connection slots.
#[derive(Debug)]
pub(crate) struct Admission {
    pub(crate) jobs: Arc<Semaphore>,
    pub(crate) control: Arc<Semaphore>,
    pub(crate) lifecycle: Arc<Semaphore>,
    pub(crate) recovery: Arc<Semaphore>,
    pub(crate) write_back: Arc<Semaphore>,
    connections: Arc<Semaphore>,
    recovery_connections: Arc<Semaphore>,
}

/// A connection's admission: an ordinary slot, or one of the slots that take only lifecycle,
/// control and recovery work.
#[derive(Debug)]
pub struct ConnectionSlot {
    _permit: OwnedSemaphorePermit,
    pub(crate) recovery_only: bool,
}

impl ConnectionSlot {
    /// Whether the connection takes only lifecycle, control and recovery work.
    pub fn recovery_only(&self) -> bool {
        self.recovery_only
    }
}

/// The state every connection shares.
pub(crate) struct Shared<P> {
    pub(crate) platform: Arc<P>,
    pub(crate) bounds: AgentBounds,
    pub(crate) keepalive_after_ms: AtomicU64,
    pub(crate) admission: Admission,
    pub(crate) processes: Mutex<ProcessTable<Process>>,
    pub(crate) leaders: Mutex<PidMap>,
    pub(crate) budgets: Arc<Budgets>,
    pub(crate) idempotency: Mutex<IdempotencyTable<Reply, Waiter>>,
    pub(crate) uploads: Mutex<UploadLedger<Arc<Upload>, TransferResult>>,
    pub(crate) upload_budget: Arc<ByteBudget>,
    pub(crate) starved_uploads: Mutex<Vec<std::sync::Weak<Upload>>>,
    pub(crate) open_transfers: AtomicUsize,
    pub(crate) next_transfer: AtomicU64,
    pub(crate) next_connection: AtomicU64,
    pub(crate) seeds: Mutex<SeedLedger>,
    pub(crate) hooks: Arc<Hooks>,
    pub(crate) supervisor: Supervisor,
    pub(crate) rest: Arc<Rest>,
    /// Moves at each new run that a binding on another port gave the guest.
    pub(crate) runs: tokio::sync::watch::Sender<u64>,
}

/// The agent core over one platform. Clones share the agent.
pub struct Agent<P> {
    pub(crate) shared: Arc<Shared<P>>,
}

impl<P> Clone for Agent<P> {
    fn clone(&self) -> Self {
        Agent {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<P> std::fmt::Debug for Agent<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Agent")
            .field("bounds", &self.shared.bounds)
            .finish()
    }
}

impl<P: GuestPlatform> Agent<P> {
    /// An agent over `platform`, held to `bounds`.
    pub fn new(platform: Arc<P>, bounds: AgentBounds) -> Agent<P> {
        let budgets = Budgets {
            rings: RingLimits {
                floor: bounds.ring_floor,
                max: bounds.ring_max,
            },
            output: ByteBudget::new(bounds.output_past_floor),
            input: ByteBudget::new(bounds.all_input_bytes),
            process_input: bounds.process_input_bytes,
        };
        let rest = Arc::new(Rest::new(platform.daemon_group()));
        Agent {
            shared: Arc::new(Shared {
                rest,
                platform,
                bounds,
                keepalive_after_ms: AtomicU64::new(KEEPALIVE_AFTER.as_millis() as u64),
                admission: Admission {
                    jobs: Arc::new(Semaphore::new(bounds.jobs)),
                    control: Arc::new(Semaphore::new(bounds.control_jobs)),
                    lifecycle: Arc::new(Semaphore::new(bounds.lifecycle_jobs)),
                    recovery: Arc::new(Semaphore::new(bounds.recovery_jobs)),
                    write_back: Arc::new(Semaphore::new(bounds.write_back_jobs)),
                    connections: Arc::new(Semaphore::new(bounds.connections)),
                    recovery_connections: Arc::new(Semaphore::new(bounds.recovery_connections)),
                },
                processes: Mutex::new(ProcessTable::new(&bounds)),
                leaders: Mutex::new(PidMap::new()),
                budgets: Arc::new(budgets),
                idempotency: Mutex::new(IdempotencyTable::new(IdempotencyLimits::of(&bounds))),
                uploads: Mutex::new(UploadLedger::new(bounds.completed_uploads)),
                upload_budget: Arc::new(ByteBudget::new(bounds.upload_unwritten_bytes)),
                starved_uploads: Mutex::new(Vec::new()),
                open_transfers: AtomicUsize::new(0),
                next_transfer: AtomicU64::new(1),
                next_connection: AtomicU64::new(1),
                seeds: Mutex::new(SeedLedger::new()),
                hooks: Arc::new(Hooks::default()),
                supervisor: Supervisor::default(),
                runs: tokio::sync::watch::Sender::new(0),
            }),
        }
    }

    /// Sends keepalives after `silence` on connections served from now on (tests shorten it).
    pub fn set_keepalive_after(&self, silence: Duration) {
        let millis = u64::try_from(silence.as_millis())
            .unwrap_or(u64::MAX)
            .max(1);
        self.shared
            .keepalive_after_ms
            .store(millis, Ordering::Release);
    }

    /// Sets the pauses and graces of supervision (tests shorten them).
    pub fn set_supervision_timings(&self, timings: SupervisionTimings) {
        self.shared.supervisor.set_timings(timings);
    }

    /// Holds `hooks` as a `set_hooks` request would hand them over: a platform that knows its
    /// template's hooks before the node's first connection. A set that breaks the points' rules
    /// is refused and the hooks held stay.
    pub fn set_hooks(
        &self,
        hooks: agentrun_guest_wire::operations::SetHooksRequest,
    ) -> Result<(), agentrun_guest_wire::AgentError> {
        crate::hooks::check_set(&hooks)?;
        self.shared.hooks.set(hooks);
        Ok(())
    }

    /// What holds every supervised liveness check: the guest's filesystems are frozen, its
    /// workload is stopped, a `before_checkpoint` hook runs, or it was restored in between.
    pub fn check_holds(&self) -> crate::CheckHolds {
        crate::supervise::check_holds(&self.shared)
    }

    /// Moves at each restore's seed the agent takes: a liveness check then waits out its initial
    /// delay again.
    pub fn restores(&self) -> tokio::sync::watch::Receiver<u64> {
        self.shared.supervisor.subscribe_restores()
    }

    /// The guest runs on from a capture and was bound to its new run by another way than a seed.
    /// What a seed's restore resets is reset, and every connection of the captured run ends. A
    /// `copy` is another sandbox than the captured one: it also forgets that one's requests and
    /// uploads.
    pub fn bound_to_new_run(&self, copy: bool) {
        self.shared.restored();
        self.shared.runs.send_modify(|runs| *runs += 1);
        if copy {
            self.shared.idempotency.lock().clear();
            let open = self.shared.uploads.lock().clear();
            for upload in open {
                if let Some(sink) = upload.end(&self.shared.upload_budget) {
                    tokio::task::spawn_blocking(move || sink.abort());
                }
                self.shared.open_transfers.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }

    /// The rest of the guest's SDK daemon, which the forwards to its port end.
    pub fn rest(&self) -> &Arc<Rest> {
        &self.shared.rest
    }

    /// Lets the SDK daemon rest whenever nobody talks to it, for as long as the agent runs.
    pub async fn keep_rest(&self) {
        Arc::clone(&self.shared.rest).keep().await;
    }

    /// The platform.
    pub fn platform(&self) -> &Arc<P> {
        &self.shared.platform
    }

    /// The bounds.
    pub fn bounds(&self) -> &AgentBounds {
        &self.shared.bounds
    }

    /// Admits a connection: an ordinary slot, else a recovery slot, else none (the caller
    /// closes it).
    pub fn admit_connection(&self) -> Option<ConnectionSlot> {
        let admission = &self.shared.admission;
        if let Ok(permit) = Arc::clone(&admission.connections).try_acquire_owned() {
            return Some(ConnectionSlot {
                _permit: permit,
                recovery_only: false,
            });
        }
        Arc::clone(&admission.recovery_connections)
            .try_acquire_owned()
            .ok()
            .map(|permit| ConnectionSlot {
                _permit: permit,
                recovery_only: true,
            })
    }

    /// Serves one connection until it ends. `accepted_uptime_us` is the guest's uptime when it
    /// was accepted.
    pub async fn serve<T>(&self, transport: T, slot: ConnectionSlot, accepted_uptime_us: u64)
    where
        T: AsyncRead + AsyncWrite + Send + 'static,
    {
        crate::connection::serve(
            Arc::clone(&self.shared),
            transport,
            slot,
            accepted_uptime_us,
        )
        .await;
    }

    /// The guest's OOM handling ended the process `pid`: marks its leader, while unreaped.
    /// Answers whether a leader was marked.
    pub fn mark_oom_killed(&self, pid: u32) -> bool {
        let leader = self.shared.leaders.lock().get(&pid).cloned();
        leader.is_some_and(|process| process.mark_oom_killed())
    }

    /// Processes started and not yet exited.
    pub fn running_processes(&self) -> usize {
        self.shared.processes.lock().running()
    }

    /// Whether a process exited, by kind and ID: `None` when the agent holds no such record.
    pub fn exit_code(&self, process: ProcessRef) -> Option<Option<i64>> {
        let record = self.shared.processes.lock().get(process)?;
        Some(record.finished().map(|info| info.code))
    }
}

impl<P: GuestPlatform> Shared<P> {
    /// The guest took a new restore's seed: every supervised check waits out its initial delay
    /// again, the hooks' hold ends and the keys of their runs before it are forgotten, so the
    /// same key runs the hook again.
    pub(crate) fn restored(&self) {
        self.supervisor.restored();
        let keys = self.hooks.restored();
        let mut table = self.idempotency.lock();
        for key in keys {
            table.forget(&key);
        }
    }

    /// Gives back output budget: the exited processes' bytes past their floor, the first to exit
    /// first, until `need` is free.
    pub(crate) fn reclaim_output(&self, need: u64) {
        let exited: Vec<Arc<Process>> = self.processes.lock().exited_records().cloned().collect();
        for record in exited {
            if self.budgets.output.available() >= need {
                break;
            }
            record.shrink_output(&self.budgets);
        }
    }

    /// An upload ended: the ledger remembers its result, or forgets it.
    pub(crate) fn upload_ended(&self, upload: &Arc<Upload>, end: UploadEnd) {
        let removed = {
            let mut ledger = self.uploads.lock();
            match end {
                UploadEnd::Done(result) => ledger.complete(&upload.key, result),
                UploadEnd::Failed(_) => ledger.remove(&upload.key),
            }
        };
        if removed.is_some() {
            self.open_transfers.fetch_sub(1, Ordering::AcqRel);
        }
        self.feed_starved();
    }

    /// Gives starved uploads the budget other uploads gave back.
    pub(crate) fn feed_starved(&self) {
        let starved: Vec<Arc<Upload>> = {
            let mut list = self.starved_uploads.lock();
            list.retain(|weak| weak.strong_count() > 0);
            list.iter().filter_map(std::sync::Weak::upgrade).collect()
        };
        for upload in starved {
            upload.regrant(&self.upload_budget);
        }
        self.starved_uploads
            .lock()
            .retain(|weak| weak.upgrade().is_some_and(|upload| upload.starved()));
    }
}
