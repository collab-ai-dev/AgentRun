//! The rounds of a running handoff on its source: the guest's written pages copied while its
//! vCPUs run, before the stop.
//!
//! The rounds run inside the handoff's pause, after its journal and the guest's
//! `before_checkpoint` hook, with the row still `running`; the `pausing` commit comes after the
//! last round. Each round:
//!
//! 1. records that a round is in flight, then has the driver harvest and copy the pages written
//!    since the round before into the round's directory (kill point H2 at its entry);
//! 2. cuts the root's chain while the guest runs, where the root is a local chain;
//! 3. has the publisher encode the round as one more generation of the memory chain named for
//!    the handoff's checkpoint (and the root's chain at its cut): the first over the chain of
//!    the checkpoint the guest's record of written pages starts at (the row's `memory` section),
//!    or as a seed for a booted guest's;
//! 4. asks the cell to have the plan's target fetch the round (`archives:handoff-round`). A round
//!    that the target does not take is not lost: it stays here, and the chain that the next round
//!    names has it. So only the last round decides;
//! 5. records where the rounds stand, and decides by the stop rules whether another round runs.
//!
//! Rounds whose last one the target did not take are given back and the move fails before any
//! stop (`target_failed`). Rounds that end without converging fail the move too where the plan
//! aborts (`not_converging`); where it forces completion, the stop comes all the same. A round
//! that cannot be taken or encoded gives every round back: a plan that aborts fails the move
//! (`source_failed`), and where it forces completion the stop captures every page as if no round
//! ran. A guest whose rounds cannot be given back is not captured. In each failure the guest runs
//! on and never stopped.
//!
//! **Recovery.** The record lives beside the checkpoint's staging directory. A control process
//! that restarts during the rounds ends that delivery; recovery runs the pause again from the
//! journal. A record that shows a round in flight disagrees with what the VMM may hold: the
//! capture is refused and the guest runs on. A whole record has its rounds given back, and the
//! move ends as after a round that could not be taken.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_identity::{ChainIdentity, ContentDigest};
use agentrun_node_store::SandboxEntry;
use agentrun_vmm_driver::{Driver, RoundRequest};
use serde::{Deserialize, Serialize};

use crate::engine::{Core, HandoffRecord, LiveVm};
use crate::entry::disk_plan::round_disk;
use crate::entry::memory_start::{MemoryStart, WrittenOver};
use crate::entry::pause::PauseRun;
use crate::entry::served_hold::{Beneath, HeldServed, hold_served, served_by};
use crate::kp;
use crate::metrics::{HandoffUnstopped, METRICS, RoundOffer};
use crate::subsystems::{HandoffRound, RoundEncode};

/// The bytes of a page a round counts.
const PAGE_BYTES: u64 = 4096;
/// The record of the rounds, in the rounds' directory.
pub(crate) const RECORD_FILE: &str = "rounds.json";
/// A round that copied more than this share of the round before, in percent, did not shrink.
const STALL_PERCENT: u64 = 90;

/// What the plan does when the rounds end without converging.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum OnTimeout {
    /// Give the rounds back and fail the move; the guest runs on.
    Abort,
    /// Stop the guest all the same.
    ForceComplete,
}

/// A running handoff's budget of rounds, as its plan states it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RoundsBudget {
    /// The most rounds before the stop.
    pub max_rounds: u32,
    /// A round of at most this many bytes...
    pub residual_bytes: u64,
    /// ...that took at most this long is the last.
    pub residual: Duration,
    /// How long the rounds may run in all.
    pub budget: Duration,
    pub on_timeout: OnTimeout,
}

impl RoundsBudget {
    /// The budget a handoff's plan states; none where it takes no rounds.
    pub(crate) fn of(handoff: &HandoffRecord) -> Option<RoundsBudget> {
        if !handoff.running {
            return None;
        }
        let rounds = handoff.plan.get("mode")?.get("rounds")?;
        let number = |key: &str| rounds.get(key).and_then(serde_json::Value::as_u64);
        let max_rounds = u32::try_from(number("max_rounds")?).ok()?;
        if max_rounds == 0 {
            return None;
        }
        let on_timeout = match rounds.get("on_timeout").and_then(serde_json::Value::as_str) {
            Some("force_complete") => OnTimeout::ForceComplete,
            _ => OnTimeout::Abort,
        };
        Some(RoundsBudget {
            max_rounds,
            residual_bytes: number("residual_mib")?.saturating_mul(1 << 20),
            residual: Duration::from_millis(number("residual_ms")?),
            budget: Duration::from_secs(number("budget_secs")?),
            on_timeout,
        })
    }
}

/// Why the rounds stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RoundsEnd {
    /// The last round was small and quick: the one convergence.
    Converged,
    /// The plan's most rounds were taken.
    MostRounds,
    /// The next round, as long as the last, would end past the budget.
    OutOfTime,
    /// No chain has room for another round beside the stop's.
    Deepest,
    /// The rounds stopped shrinking.
    Stalled,
}

impl RoundsEnd {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            RoundsEnd::Converged => "converged",
            RoundsEnd::MostRounds => "most_rounds",
            RoundsEnd::OutOfTime => "out_of_time",
            RoundsEnd::Deepest => "deepest",
            RoundsEnd::Stalled => "stalled",
        }
    }
}

/// The longest that the target is waited for in one round: what it gives a round itself.
const ROUND_CALL: Duration = Duration::from_secs(20);

/// A refusal this close to the end of a call's time is the target giving up at that end by a
/// clock of its own.
const CLOCKS_APART: Duration = Duration::from_millis(50);

/// How long the rounds wait after one that the target refused: a target that restarts or is busy
/// for a moment is asked again, and not every round spent on it at once.
const MISSED_WAIT: Duration = Duration::from_millis(250);

/// One round taken: what it copied and how long it took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Taken {
    pub pages: u64,
    /// The bytes of the root's blocks that the guest wrote since the cut before.
    pub disk_bytes: u64,
    /// From the start of its copy to its offer.
    pub copied: Duration,
    /// From the start of its copy to the end of its target's fetch.
    pub took: Duration,
    /// What the target made of it.
    pub offer: RoundOffer,
}

impl Taken {
    /// What the round copied: a stop right after it copies as much again.
    fn bytes(&self) -> u64 {
        (self.pages.saturating_mul(PAGE_BYTES)).saturating_add(self.disk_bytes)
    }
}

/// The bytes that the delta sealed by a round's cut owns; none where its map cannot be read, which
/// its encode says.
fn cut_bytes(cut: &agentrun_vmm_driver::RootCut) -> u64 {
    agentrun_chains::owned_blocks(cut.sealed.as_path()).map_or(0, |runs| {
        let blocks: u64 = runs.iter().map(|run| run.end - run.start).sum();
        blocks.saturating_mul(PAGE_BYTES)
    })
}

/// Whether the rounds stop after `taken`, `elapsed` into them; `deepest` where no chain has
/// room for another round. Convergence is checked first: it is the one end that is not a
/// timeout. A target that did not take the last round needs another, so neither its size nor the
/// time that was spent waiting for it ends the rounds.
pub(crate) fn rounds_end(
    budget: &RoundsBudget,
    taken: &[Taken],
    elapsed: Duration,
    deepest: bool,
) -> Option<RoundsEnd> {
    let last = taken.last()?;
    let held = last.offer == RoundOffer::Held;
    if held && last.bytes() <= budget.residual_bytes && last.took <= budget.residual {
        return Some(RoundsEnd::Converged);
    }
    if deepest {
        return Some(RoundsEnd::Deepest);
    }
    if taken.len() >= budget.max_rounds as usize {
        return Some(RoundsEnd::MostRounds);
    }
    if !held {
        let next = last.copied.saturating_add(MISSED_WAIT);
        return (elapsed.saturating_add(next) > budget.budget).then_some(RoundsEnd::OutOfTime);
    }
    if let [.., a, b, c] = taken
        && b.bytes().saturating_mul(100) > a.bytes().saturating_mul(STALL_PERCENT)
        && c.bytes().saturating_mul(100) > b.bytes().saturating_mul(STALL_PERCENT)
    {
        return Some(RoundsEnd::Stalled);
    }
    if elapsed.saturating_add(last.took) > budget.budget {
        return Some(RoundsEnd::OutOfTime);
    }
    None
}

/// Where a handoff's rounds stand, as the source records it after each round.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundsRecord {
    /// The checkpoint the rounds are named for.
    pub checkpoint: String,
    /// The rounds taken whole.
    pub rounds: u32,
    /// A round was started and not recorded whole.
    pub in_flight: bool,
    /// The memory chain of the last round taken whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_chain: Option<String>,
}

impl RoundsRecord {
    pub(crate) fn read(dir: &Path) -> io::Result<Option<RoundsRecord>> {
        match fs::read(dir.join(RECORD_FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Writes the record by rename, so a reader finds a whole one.
    fn write(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let json = serde_json::to_vec(self).map_err(io::Error::other)?;
        let temporary = dir.join(format!("{RECORD_FILE}.tmp"));
        fs::write(&temporary, json)?;
        fs::rename(&temporary, dir.join(RECORD_FILE))
    }
}

/// The directory of a pause's rounds, beside its checkpoint's.
pub(crate) fn rounds_dir(directory: &Path) -> PathBuf {
    let name = directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    directory.with_file_name(format!(".{name}.rounds"))
}

/// Owes the encode of a held capture taken after rounds over the rounds' chain, as the record
/// of the rounds names it; a capture with no rounds standing owes nothing. `sealing` is held
/// until the sandbox's row names the capture.
pub(crate) fn owe_stop<D: Driver + 'static>(
    core: &Core<D>,
    run: &PauseRun,
    sandbox: agentrun_identity::SandboxId,
    sealing: &agentrun_node_store::SealGuard,
) -> crate::error::Result<()> {
    let dir = rounds_dir(&run.directory);
    let record = RoundsRecord::read(&dir).map_err(|error| crate::error::EngineError::Io {
        what: "read the record of a handoff's rounds",
        path: dir.clone(),
        error,
        location: snafu::location!(),
    })?;
    let Some(record) = record.filter(|record| record.rounds > 0) else {
        return Ok(());
    };
    // A seal over another chain would lose the rounds' pages.
    let parent = record
        .memory_chain
        .as_deref()
        .and_then(|text| agentrun_identity::ChainIdentity::parse(text).ok())
        .filter(|_| !record.in_flight && record.checkpoint == run.artifact_id.to_string())
        .ok_or_else(|| {
            crate::error::EngineError::invalid(
                "the record of the handoff's rounds names no chain of this checkpoint",
            )
        })?;
    crate::entry::encode::owe_encode_over(core, run.artifact_id, sandbox, parent, sealing)
}

/// Whether the checkpoint in `directory` holds its memory as a diff over a handoff's rounds:
/// its own file holds only the pages written since their last set, so its memory is whole only
/// over the chain its publication sealed over them. Read from the checkpoint itself, it stands
/// whatever became of the encode the stop owed.
pub(crate) fn is_diff_over_rounds<D: Driver + 'static>(core: &Core<D>, directory: &Path) -> bool {
    matches!(core.driver.memory_diff_layout(directory), Ok(Some(_)))
}

/// Removes a pause's rounds once its checkpoint no longer needs them.
pub(crate) fn remove_rounds(directory: &Path) {
    let dir = rounds_dir(directory);
    match fs::remove_dir_all(&dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            tracing::debug!(dir = %dir.display(), %error, "a handoff's rounds stay for the sweep");
        }
        _ => {}
    }
}

/// How a handoff's rounds ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RoundsOutcome {
    /// No round stands (none was taken, or they were given back): the stop captures every page,
    /// after the guest's reclaim.
    None,
    /// The rounds stand: the held capture is the rest of them, and no reclaim runs.
    Taken {
        rounds: u32,
        end: RoundsEnd,
        memory_chain: ContentDigest,
    },
    /// The rounds did not converge and the plan aborts: they were given back; the guest runs on.
    NotConverging(RoundsEnd),
    /// The target did not take the last round: they were given back; the guest runs on.
    TargetFailed,
    /// A round could not be taken or encoded and the plan aborts: they were given back; the guest
    /// runs on.
    Failed,
    /// The sandbox is being killed, or its VMM is gone: they were given back, and what waits for the
    /// sandbox goes on.
    CutShort,
    /// The rounds' record disagrees with the VMM, or they could not be given back: no capture
    /// may be taken, and the guest runs on.
    Refused(String),
}

impl RoundsOutcome {
    /// Why the move ends here with its guest running on, in words and as the migration is told;
    /// none where the stop comes.
    pub(crate) fn unstopped(&self) -> Option<(String, HandoffUnstopped)> {
        match self {
            RoundsOutcome::None | RoundsOutcome::Taken { .. } => None,
            RoundsOutcome::NotConverging(end) => Some((
                format!("the handoff's rounds did not converge ({})", end.as_str()),
                HandoffUnstopped::NotConverging,
            )),
            RoundsOutcome::TargetFailed => Some((
                "the handoff's target did not take the last round".to_owned(),
                HandoffUnstopped::TargetFailed,
            )),
            RoundsOutcome::Failed => Some((
                "a round of the handoff could not be taken".to_owned(),
                HandoffUnstopped::SourceFailed,
            )),
            RoundsOutcome::CutShort => Some((
                "the sandbox is being killed, or its VMM is gone".to_owned(),
                HandoffUnstopped::SourceFailed,
            )),
            RoundsOutcome::Refused(reason) => {
                Some((reason.clone(), HandoffUnstopped::SourceFailed))
            }
        }
    }
}

/// What a handoff's first round lies over: `Some(None)` for a booted guest's (a seed),
/// `Some(Some(chain))` for a chain of the whole memory of the checkpoint the guest's record of
/// written pages starts at; none where the guest takes no round. A guest takes rounds where the
/// plan budgets them, the publisher carries them, the closure goes to the node's peers, the VM
/// takes them and shares no RAM (a virtiofs mount), and the node knows what its memory lies over.
fn first_parent<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    live: &LiveVm<D::Vm>,
) -> Option<Option<ChainIdentity>> {
    let takes = core.publication.encodes_rounds()
        && core.archives.handoffs_to_peers()
        && core.driver.takes_rounds(&live.vm)
        && core
            .driver
            .vm_description(&live.vm)
            .is_none_or(|description| description.spec().filesystems.is_empty());
    if !takes {
        return None;
    }
    let sandbox = entry.sandbox_id;
    let over = MemoryStart::of(&entry.record).and_then(|start| start.written_over());
    match over {
        None => {
            tracing::debug!(%sandbox, "a guest whose memory the node cannot place takes no round");
            None
        }
        Some(WrittenOver::Nothing) => Some(None),
        Some(WrittenOver::Checkpoint(checkpoint)) => {
            let record = crate::entry::create::load_checkpoint(core, &checkpoint).ok();
            let held = |chain: &ChainIdentity| core.publication.holds_chain(*chain);
            let chain = record
                .as_ref()
                .and_then(|record| record.memory_chain.as_ref())
                .and_then(crate::entry::encode::identity_of)
                .filter(held)
                // A checkpoint the node published itself: the chain its encode made.
                .or_else(|| {
                    crate::entry::publish::published_memory_chain(core, &checkpoint).filter(held)
                })
                .or_else(|| {
                    record
                        .as_ref()
                        .and_then(|record| served_memory(core, record, checkpoint))
                        .filter(held)
                });
            if chain.is_none() {
                tracing::debug!(%sandbox, %checkpoint, "the chain a guest's memory lies over is not held whole; it takes no round");
            }
            chain.map(Some)
        }
    }
}

/// The whole memory of `checkpoint` as a chain, where it lies over a served closure: the served
/// chain, where the checkpoint is that closure, fetched; the memory layers its hold keeps as one
/// generation over that chain, where it is a capture of a run that stood on the closure and
/// carries its record. A round takes the pages the VMM wrote and none it maps from a layer, so
/// rounds over the served chain alone would lose every page of the layers.
fn served_memory<D: Driver + 'static>(
    core: &Core<D>,
    record: &crate::engine::CheckpointRecord,
    checkpoint: agentrun_identity::ArtifactId,
) -> Option<ChainIdentity> {
    let served = crate::entry::create::served_chain(Path::new(&record.directory))?;
    if crate::entry::remote::is_fetched_closure(Path::new(&record.directory)) {
        return Some(served);
    }
    match crate::entry::publish::layers_over_served(core, record, checkpoint, served) {
        Ok(chain) => chain,
        Err(error) => {
            tracing::info!(%checkpoint, %error, "a checkpoint's memory layers were not encoded for a guest's rounds");
            None
        }
    }
}

/// The longest a handoff waits, its guest running, for the chains the guest's served closure
/// stands on. What arrived by then is kept, so the next move waits for the rest alone.
const SERVED_HOLD_BOUND_MS: i64 = 20_000;

/// Holds the chains of the served closure a guest stands on whole, so its rounds and its stop
/// lie over what the node can send: a node that cannot hold them refuses the move while the
/// guest still runs. A guest over no served closure, and one whose closure goes to the origin,
/// hold nothing here. Answers what is held.
fn hold_beneath<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    artifact: agentrun_identity::ArtifactId,
) -> crate::error::Result<Option<HeldServed>> {
    if !core.archives.handoffs_to_peers() {
        return Ok(None);
    }
    let over = MemoryStart::of(&entry.record).and_then(|start| start.written_over());
    let Some(WrittenOver::Checkpoint(checkpoint)) = over else {
        return Ok(None);
    };
    let Some(closure) = crate::entry::create::load_checkpoint(core, &checkpoint)
        .ok()
        .and_then(|record| served_by::<D>(&record.directory).ok().flatten())
    else {
        return Ok(None);
    };
    let deadline = u64::try_from(core.now_ms().saturating_add(SERVED_HOLD_BOUND_MS)).unwrap_or(0);
    let tenant = artifact.tenant();
    hold_served(core, &closure, Beneath::Carried, tenant, deadline).map(Some)
}

/// Runs a running handoff's rounds; answers how they ended. They hold the sandbox's lock, which
/// they lend to what changes the row alone, so a kill and the end of a VMM that died cut short
/// whatever they wait for ([`crate::engine::haste`]).
pub(crate) fn run_rounds<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    entry: &Arc<SandboxEntry>,
    run: &PauseRun,
    live: &LiveVm<D::Vm>,
) -> RoundsOutcome {
    let Some(handoff) = run.handoff.as_deref() else {
        return RoundsOutcome::None;
    };
    let dir = rounds_dir(&run.directory);
    let operation = run.operation.operation_id;
    let sandbox = entry.sandbox_id;
    let budget = RoundsBudget::of(handoff);
    // No round stands: a caller that does not take a stop for the whole memory gets none.
    let failed = || match &budget {
        Some(budget) if budget.on_timeout == OnTimeout::Abort => RoundsOutcome::Failed,
        _ => RoundsOutcome::None,
    };
    // A delivery before this one took rounds: recovery runs the pause again.
    match RoundsRecord::read(&dir) {
        Ok(None) => {}
        Ok(Some(record)) if !record.in_flight => {
            return give_back(core, live, operation, &dir, failed());
        }
        Ok(Some(_)) | Err(_) => {
            let _ = give_back(core, live, operation, &dir, RoundsOutcome::None);
            return RoundsOutcome::Refused(
                "the record of the handoff's rounds disagrees with the VMM".to_owned(),
            );
        }
    }
    let _rounds = core.haste.rounds(sandbox, live.backend_id);
    let held = {
        let (node, entry, artifact) = (Arc::clone(core), Arc::clone(entry), run.artifact_id);
        let holds = move || hold_beneath(&node, &entry, artifact);
        core.haste.unless_cut(&sandbox, holds)
    };
    let held = match held {
        None => return RoundsOutcome::CutShort,
        Some(Ok(held)) => held,
        Some(Err(error)) => {
            tracing::warn!(%sandbox, ?error, "the chains a guest's served closure stands on are not held: the move is refused before the stop");
            return RoundsOutcome::Refused(format!(
                "the node can neither send nor reference what the guest's checkpoint lies over: {error}"
            ));
        }
    };
    let Some(budget) = &budget else {
        return RoundsOutcome::None;
    };
    let Some(base) = first_parent(core, entry, live) else {
        return RoundsOutcome::None;
    };
    let base = base.map(|chain| ContentDigest::from_bytes(*chain.as_bytes()));
    let started = Instant::now();
    let deadline = started + budget.budget;
    let mut record = RoundsRecord {
        checkpoint: run.artifact_id.to_string(),
        ..RoundsRecord::default()
    };
    let mut taken: Vec<Taken> = Vec::new();
    let mut chain: Option<ContentDigest> = None;
    let mut cuts = true;
    let end = loop {
        if core.haste.cuts(&sandbox) {
            break None;
        }
        let number = record.rounds.saturating_add(1);
        record.in_flight = true;
        if let Err(error) = record.write(&dir) {
            tracing::info!(%sandbox, %error, "a handoff's rounds were not recorded");
            break None;
        }
        let round_dir = dir.join(format!("{number:04}"));
        if let Err(error) = fs::create_dir_all(&round_dir) {
            tracing::info!(%sandbox, %error, "a round's directory was not made");
            break None;
        }
        let at = Instant::now();
        kp::kp_h2(&operation);
        let round = match core.driver.take_round(
            operation,
            &live.vm,
            RoundRequest {
                dir: &round_dir,
                deadline,
            },
        ) {
            Ok(round) => round,
            Err(error) => {
                tracing::info!(%sandbox, %error, round = number, "a round failed");
                break None;
            }
        };
        let mut deepest = false;
        let cut = if cuts {
            // Each cut takes an operation of its own: a driver names the sealed delta by it.
            match core
                .driver
                .cut_root(agentrun_identity::OperationId::new_create(), &live.vm)
            {
                Ok(cut) => Some(cut),
                Err(error) if unsupported(&error) => {
                    cuts = false;
                    None
                }
                Err(error) => {
                    // The root's chain has no room for another cut beside the stop's seal.
                    tracing::info!(%sandbox, round = number, %error, "a round's root cut was refused");
                    deepest = true;
                    cuts = false;
                    None
                }
            }
        } else {
            None
        };
        let root = cut.as_ref().and_then(|cut| {
            round_disk(core, cut, held.as_ref())
                .inspect_err(|error| {
                    tracing::warn!(%sandbox, round = number, %error, "a round's root cut is not sent; the target takes the disk after the stop");
                })
                .ok()
        });
        let given_up = agentrun_publication::Stop::new();
        let encoding = {
            let publication = Arc::clone(&core.publication);
            let (artifact, parent) = (run.artifact_id, chain.or(base));
            let lineage = chain.is_none() && base.is_some();
            let given_up = given_up.clone();
            core.haste.unless_cut(&sandbox, move || {
                publication.encode_round(&RoundEncode {
                    sandbox,
                    artifact,
                    round: number,
                    dir: &round_dir,
                    parent,
                    lineage,
                    root: root.as_ref(),
                    given_up: &given_up,
                })
            })
        };
        let encoded = match encoding {
            None => {
                // The remote process would encode it to its end.
                given_up.stop();
                if let Err(error) = (core.publication).cancel(run.artifact_id, u64::from(number)) {
                    tracing::debug!(%sandbox, %error, round = number, "a round that nobody waits for is encoded to its end");
                }
                break None;
            }
            Some(Ok(encoded)) => encoded,
            Some(Err(error)) => {
                tracing::info!(%sandbox, %error, round = number, "a round was not encoded");
                break None;
            }
        };
        let copied = at.elapsed();
        let round_of = |deadline_ms| HandoffRound {
            migration: handoff.migration,
            sandbox,
            artifact: run.artifact_id,
            round: number,
            memory_chain: encoded.memory_chain,
            rootfs_chain: encoded.rootfs_chain,
            rootfs_base: encoded.rootfs_base,
            rootfs_drive: encoded.rootfs_chain.and(cut.as_ref()).map(|cut| cut.drive),
            deadline_ms,
        };
        let rest = deadline.saturating_duration_since(Instant::now());
        let offer = offer(core, round_of, rest.min(ROUND_CALL));
        chain = Some(encoded.memory_chain);
        record.rounds = number;
        record.in_flight = false;
        record.memory_chain = Some(encoded.memory_chain.to_string());
        if let Err(error) = record.write(&dir) {
            tracing::info!(%sandbox, %error, "a handoff's rounds were not recorded");
            break None;
        }
        taken.push(Taken {
            pages: round.pages,
            disk_bytes: cut.as_ref().map_or(0, cut_bytes),
            copied,
            took: at.elapsed(),
            offer,
        });
        if let Some(end) = rounds_end(budget, &taken, started.elapsed(), deepest) {
            break Some(end);
        }
        if offer == RoundOffer::Missed {
            std::thread::sleep(MISSED_WAIT);
        }
    };
    if core.haste.cuts(&sandbox) {
        tracing::info!(%sandbox, rounds = record.rounds, "a handoff's rounds were cut short: the sandbox ends");
        return give_back(core, live, operation, &dir, RoundsOutcome::CutShort);
    }
    let (Some(end), Some(memory_chain)) = (end, chain) else {
        return give_back(core, live, operation, &dir, failed());
    };
    let last = taken.last().map(|taken| taken.offer);
    tracing::info!(
        %sandbox,
        migration = %handoff.migration,
        artifact = %run.artifact_id,
        rounds = record.rounds,
        root_cuts = cuts,
        end = end.as_str(),
        missed = taken.iter().filter(|taken| taken.offer != RoundOffer::Held).count(),
        "a handoff's rounds ended"
    );
    if last == Some(RoundOffer::Missed) {
        return give_back(core, live, operation, &dir, RoundsOutcome::TargetFailed);
    }
    if end != RoundsEnd::Converged && budget.on_timeout == OnTimeout::Abort {
        return give_back(
            core,
            live,
            operation,
            &dir,
            RoundsOutcome::NotConverging(end),
        );
    }
    RoundsOutcome::Taken {
        rounds: record.rounds,
        end,
        memory_chain,
    }
}

/// Asks the plan's target to fetch a round (`round`, of the time it gives up) within `wait`;
/// answers what became of it. One whose wait is cut short counts as missed: no other follows it.
fn offer<D: Driver + 'static>(
    core: &Core<D>,
    round: impl FnOnce(i64) -> HandoffRound,
    wait: Duration,
) -> RoundOffer {
    let asked = Instant::now();
    let wait_ms = i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
    let round = round(core.now_ms().saturating_add(wait_ms));
    let asked_of = Arc::clone(&core.archives);
    let answer = (core.haste).unless_cut(&round.sandbox, move || asked_of.handoff_round(&round));
    let offer = match answer {
        None => return RoundOffer::Missed,
        Some(Ok(_)) => RoundOffer::Held,
        Some(Err(error)) => {
            let late = asked.elapsed().saturating_add(CLOCKS_APART) >= wait;
            tracing::info!(sandbox = %round.sandbox, %error, round = round.round, late, "the target did not take a round; the next one brings it too");
            if late {
                RoundOffer::Late
            } else {
                RoundOffer::Missed
            }
        }
    };
    METRICS.handoff_rounds_total.with(offer).inc();
    offer
}

fn unsupported(error: &agentrun_vmm_driver::DriverError) -> bool {
    matches!(error, agentrun_vmm_driver::DriverError::Unsupported { .. })
}

/// Gives the rounds of a move back whose stop does not come: the guest runs on with every page
/// that they took in its written set again.
pub(crate) fn stop_does_not_come<D: Driver + 'static>(
    core: &Core<D>,
    run: &PauseRun,
    live: &LiveVm<D::Vm>,
) {
    let dir = rounds_dir(&run.directory);
    let _ = give_back(core, live, run.id(), &dir, RoundsOutcome::None);
}

/// Gives every round back, so the stop captures every page, and removes the rounds; answers
/// `then`, or a refusal where the VMM did not take them back.
fn give_back<D: Driver + 'static>(
    core: &Core<D>,
    live: &LiveVm<D::Vm>,
    operation: agentrun_identity::OperationId,
    dir: &Path,
    then: RoundsOutcome,
) -> RoundsOutcome {
    match core.driver.give_back_rounds(operation, &live.vm) {
        Ok(()) => {}
        // A VM that took no round holds none to give back.
        Err(error) if unsupported(&error) => {}
        Err(error) => {
            let reason = format!("the handoff's rounds were not given back: {error}");
            if error.disposition() != Disposition::NotApplied {
                tracing::warn!(%reason, "a handoff's guest runs on");
            }
            return RoundsOutcome::Refused(reason);
        }
    }
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            tracing::debug!(dir = %dir.display(), %error, "a handoff's rounds stay for the sweep");
        }
        _ => {}
    }
    then
}

#[cfg(test)]
#[path = "rounds.test.rs"]
mod tests;
