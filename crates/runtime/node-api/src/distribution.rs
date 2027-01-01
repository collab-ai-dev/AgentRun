//! The distribution owner of pushed templates: each template target a cell pushes is held ahead
//! of any create of it, on a node with a durable origin and a remote disk plane. A target pushed
//! at `disk` or `full` is pulled whole; one at `head` or `hot` is held at its head (its images'
//! chains told, its tools files held, nothing decoded), or pulled whole where a restore of it
//! would wait for the pull anyway.
//!
//! A target is *wanted*, *pulling*, *held* or *failed* with a time it is retried. A target named
//! again with the same content (its artifact, manifest and origin) keeps its state and failure
//! count, so a level change starts no pull of its own; one that leaves the push is forgotten,
//! and each push lets go of the head records of the templates it no longer names. Each wake
//! reads *held* from the node's templates at the target's level, never from memory: at `head`
//! or `hot` a head record or a whole hold, at `disk` or `full` a whole hold only, so a target
//! raised to `disk` or `full` is *wanted* again. A held target given back is *wanted* again, and
//! one that becomes held lays out again the image records its startup checkpoints could not lay
//! out and wakes the hydration pass. It turns a failed target whose retry time passed *wanted*,
//! and starts pulls of wanted targets, in push order, while fewer than 8 pull. Each pull runs on
//! a thread of its own through the same flight a create of the template joins. A pull ends
//! *held*, *busy* (every pull place taken: *wanted* again) or *failed*, retried 5 s later,
//! doubling to 5 minutes. An accepted push and an owner's pull's end wake the owner, and so does
//! the remote process that serves again, with every failed target due; besides the earliest retry, a wanted target is looked at again after 1 s, since the place that was taken
//! may be a create's, whose end does not wake the owner.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_internal_api::models as internal;
use agentrun_metrics::LabelSet;
use agentrun_mounts::ScratchShape;
use agentrun_mounts::declaration::ScratchFs;
use agentrun_node::{Engine, METRICS, TemplateTargetState};
use agentrun_vmm_driver::Driver;
use parking_lot::{Condvar, Mutex};

use crate::error::NodeApiError;
use crate::resolve::ArtifactResolver;
use crate::startups::PushedStartups;

/// The most pulls the owner runs at once.
pub const MAX_PULLS: usize = 8;

/// The first wait after a failed pull.
pub const FIRST_RETRY: Duration = Duration::from_secs(5);

/// The longest wait after failed pulls.
pub const LAST_RETRY: Duration = Duration::from_secs(300);

/// How long one pull may take.
pub const PULL_BUDGET: Duration = Duration::from_secs(600);

/// The longest the owner's thread sleeps before it looks at the engine again.
const IDLE: Duration = Duration::from_secs(5);

/// How long a wanted target that found no free pull place waits before it is looked at again.
const BUSY_WAIT: Duration = Duration::from_secs(1);

/// Where a target stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetPhase {
    /// Its pull is due at the next wake.
    Wanted,
    /// Its pull runs.
    Pulling,
    /// The node holds the template.
    Held,
    /// Its last pull failed; it is wanted again at `retry`.
    Failed { retry: Instant, reason: String },
}

/// How a pull ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PullEnd {
    /// The node holds the template.
    Held,
    /// Every pull place of the origin was taken.
    Busy,
    /// The pull failed for the reason named.
    Failed(String),
}

/// What the owner does to the node: what it holds, its pulls and its hydration's wake.
pub trait Puller: Send + Sync {
    /// Whether the node still runs.
    fn alive(&self) -> bool;
    /// Whether the node holds `template` as its level asks: at its head or whole at `head` and
    /// `hot`, whole at `disk` and `full`.
    fn holds(&self, template: &internal::RegisteredTemplateRef) -> bool;
    /// Pulls `template`, or joins its pull in flight.
    fn pull(&self, template: &internal::RegisteredTemplateRef) -> PullEnd;
    /// A target became held.
    fn became_held(&self);
    /// A target that declares `disks` became held: the node builds the base of each ahead of the
    /// creates that mount it.
    fn prepare_scratch(&self, _disks: &[internal::TemplateScratchDisk]) {}
    /// A push named `templates`: the node lets go of what it holds at their head of the
    /// templates it does not name.
    fn let_go_heads(&self, _templates: &[internal::RegisteredTemplateRef]) {}
}

/// Whether `template` is held at its head, where the node's restores map its images from served
/// devices: pushed at `head` or `hot`. A boot of it pulls it whole, as a boot of a template the
/// push does not name does; `disk` and `full` hold it whole ahead of its creates.
pub(crate) fn at_head(template: &internal::RegisteredTemplateRef) -> bool {
    matches!(
        template.level,
        internal::DistributionLevel::Head | internal::DistributionLevel::Hot
    )
}

#[derive(Clone, Debug)]
struct Entry {
    template: internal::RegisteredTemplateRef,
    phase: TargetPhase,
    /// Failed pulls since the last that held.
    failures: u32,
    /// Whether the bases of its scratch disks were asked for since it became held. The disk guard
    /// may take one away, and the create that mounts it builds it again.
    scratch_asked: bool,
}

impl Entry {
    fn same(&self, other: &internal::RegisteredTemplateRef) -> bool {
        self.template.artifact_id == other.artifact_id
            && self.template.manifest_digest == other.manifest_digest
            && self.template.origin == other.origin
    }
}

#[derive(Debug, Default)]
struct State {
    entries: Vec<Entry>,
    worker: bool,
    pulling: usize,
    woken: bool,
    /// What this owner last added to the process's targets of each state.
    reported: [i64; TemplateTargetState::CARDINALITY],
}

impl State {
    /// Moves the process's targets of each state by what changed of this owner's.
    fn report(&mut self) {
        let mut counts = [0i64; TemplateTargetState::CARDINALITY];
        for entry in &self.entries {
            let state = match entry.phase {
                TargetPhase::Wanted => TemplateTargetState::Wanted,
                TargetPhase::Pulling => TemplateTargetState::Pulling,
                TargetPhase::Held => TemplateTargetState::Held,
                TargetPhase::Failed { .. } => TemplateTargetState::Failed,
            };
            counts[state.index()] += 1;
        }
        for state in [
            TemplateTargetState::Wanted,
            TemplateTargetState::Pulling,
            TemplateTargetState::Held,
            TemplateTargetState::Failed,
        ] {
            let index = state.index();
            METRICS
                .template_targets
                .with(state)
                .add(counts[index] - self.reported[index]);
        }
        self.reported = counts;
    }
}

/// What one wake of the owner found.
#[derive(Debug, Default)]
struct Step {
    /// The pulls to start, each marked pulling.
    starts: Vec<internal::RegisteredTemplateRef>,
    /// Whether a target became held.
    became_held: bool,
    /// The scratch disks of the targets that became held, whose bases are to be built.
    scratch: Vec<internal::TemplateScratchDisk>,
    /// The earliest retry still ahead.
    next_retry: Option<Instant>,
}

/// The pushed templates and their pulls.
#[derive(Debug, Default)]
pub struct PushedTemplates {
    state: Mutex<State>,
    wake: Condvar,
}

impl PushedTemplates {
    /// No template pushed yet.
    pub fn new() -> Arc<Self> {
        Arc::new(PushedTemplates::default())
    }

    /// Each target the set names and where it stands, in push order.
    #[cfg(test)]
    pub fn phases(&self) -> Vec<(String, TargetPhase)> {
        self.state
            .lock()
            .entries
            .iter()
            .map(|entry| (entry.template.artifact_id.clone(), entry.phase.clone()))
            .collect()
    }

    /// Applies the accepted set `templates`: each target the set names again with the same
    /// content keeps where it stood; the owner's thread starts with the first push and is woken.
    pub fn push(
        self: &Arc<Self>,
        puller: Arc<dyn Puller>,
        templates: &[internal::RegisteredTemplateRef],
    ) {
        let start = self.apply(templates);
        puller.let_go_heads(templates);
        self.wake_owner();
        if start {
            let owner = Arc::clone(self);
            let spawned = std::thread::Builder::new()
                .name("template-distribution".to_owned())
                .spawn(move || owner.run(&puller));
            if let Err(error) = spawned {
                tracing::warn!(%error, "the distribution of pushed templates did not start");
                self.state.lock().worker = false;
            }
        }
    }

    /// The state half of [`PushedTemplates::push`]: answers whether the owner's thread is to
    /// start.
    fn apply(&self, templates: &[internal::RegisteredTemplateRef]) -> bool {
        let mut state = self.state.lock();
        let mut entries: Vec<Entry> = Vec::new();
        for template in templates {
            if entries
                .iter()
                .any(|entry| entry.template.artifact_id == template.artifact_id)
            {
                continue;
            }
            let entry = match state.entries.iter().find(|entry| entry.same(template)) {
                Some(before) => Entry {
                    template: template.clone(),
                    ..before.clone()
                },
                None => Entry {
                    template: template.clone(),
                    phase: TargetPhase::Wanted,
                    failures: 0,
                    scratch_asked: false,
                },
            };
            entries.push(entry);
        }
        state.entries = entries;
        state.report();
        let start = !state.worker && !state.entries.is_empty();
        if start {
            state.worker = true;
        }
        start
    }

    /// The remote process serves after it did not: each failed target is due now, and keeps its
    /// failure count for the wait after its next failure.
    pub fn retry_now(&self) {
        let mut due = false;
        for entry in &mut self.state.lock().entries {
            if matches!(entry.phase, TargetPhase::Failed { .. }) {
                entry.phase = TargetPhase::Wanted;
                due = true;
            }
        }
        if due {
            self.wake_owner();
        }
    }

    fn wake_owner(&self) {
        self.state.lock().woken = true;
        self.wake.notify_all();
    }

    /// One wake at `now`: reads what the node holds, turns each failed target whose retry passed
    /// wanted, and marks the wanted targets it starts pulling, in push order, while fewer than
    /// [`MAX_PULLS`] pull.
    fn step(&self, puller: &dyn Puller, now: Instant) -> Step {
        let mut step = Step::default();
        let mut state = self.state.lock();
        let mut pulling = state.pulling;
        for entry in &mut state.entries {
            if entry.phase == TargetPhase::Pulling {
                continue;
            }
            let held = puller.holds(&entry.template);
            entry.phase = match std::mem::replace(&mut entry.phase, TargetPhase::Wanted) {
                _ if held => {
                    step.became_held |= entry.phase != TargetPhase::Held;
                    if !std::mem::replace(&mut entry.scratch_asked, true) {
                        step.scratch
                            .extend(entry.template.scratch_disks.iter().flatten().cloned());
                    }
                    entry.failures = 0;
                    TargetPhase::Held
                }
                TargetPhase::Failed { retry, reason } if retry > now => {
                    step.next_retry = Some(step.next_retry.map_or(retry, |next| next.min(retry)));
                    TargetPhase::Failed { retry, reason }
                }
                // Given back, retry passed, or wanted.
                _ => TargetPhase::Wanted,
            };
            entry.scratch_asked &= held;
            if entry.phase == TargetPhase::Wanted && pulling < MAX_PULLS {
                entry.phase = TargetPhase::Pulling;
                pulling += 1;
                step.starts.push(entry.template.clone());
            }
        }
        state.pulling = pulling;
        state.report();
        step
    }

    /// Where the pull of `artifact_id` ended at `now`; answers whether it wakes the owner.
    fn ended(&self, artifact_id: &str, end: &PullEnd, now: Instant) -> bool {
        let mut state = self.state.lock();
        state.pulling = state.pulling.saturating_sub(1);
        if let Some(entry) = state.entries.iter_mut().find(|entry| {
            entry.template.artifact_id == artifact_id && entry.phase == TargetPhase::Pulling
        }) {
            entry.phase = match end {
                PullEnd::Held => {
                    entry.failures = 0;
                    TargetPhase::Held
                }
                PullEnd::Busy => TargetPhase::Wanted,
                PullEnd::Failed(reason) => {
                    entry.failures = entry.failures.saturating_add(1);
                    TargetPhase::Failed {
                        retry: now + backoff(entry.failures),
                        reason: reason.clone(),
                    }
                }
            };
        }
        state.report();
        !matches!(end, PullEnd::Busy)
    }

    /// The owner's thread: a wake, then the pulls it starts, until the node stops.
    fn run(self: &Arc<Self>, puller: &Arc<dyn Puller>) {
        let mut due = true;
        while puller.alive() {
            if due {
                let step = self.step(puller.as_ref(), Instant::now());
                if step.became_held {
                    puller.became_held();
                }
                for template in step.starts {
                    self.spawn_pull(puller, template);
                }
                if !step.scratch.is_empty() {
                    puller.prepare_scratch(&step.scratch);
                }
            }
            let mut state = self.state.lock();
            let next_retry = state
                .entries
                .iter()
                .filter_map(|entry| match entry.phase {
                    TargetPhase::Failed { retry, .. } => Some(retry),
                    _ => None,
                })
                .min();
            // A wanted target no place was free for is looked at again after the wait a busy
            // refusal advises: the place may be a create's, whose end does not wake the owner.
            let wanted = state
                .entries
                .iter()
                .any(|entry| entry.phase == TargetPhase::Wanted);
            let now = Instant::now();
            let idle = if wanted { BUSY_WAIT } else { IDLE };
            let wait =
                next_retry.map_or(idle, |retry| retry.saturating_duration_since(now).min(idle));
            if !state.woken {
                let _ = self.wake.wait_for(&mut state, wait);
            }
            let retry_due = next_retry.is_some_and(|retry| retry <= Instant::now());
            due = std::mem::take(&mut state.woken) || retry_due || wanted;
        }
    }

    /// Pulls `template` on a thread of its own; its end is recorded and wakes the owner.
    fn spawn_pull(
        self: &Arc<Self>,
        puller: &Arc<dyn Puller>,
        template: internal::RegisteredTemplateRef,
    ) {
        let owner = Arc::clone(self);
        let thread_puller = Arc::clone(puller);
        let artifact = template.artifact_id.clone();
        let spawned = std::thread::Builder::new()
            .name("template-pull".to_owned())
            .spawn(move || {
                let started = Instant::now();
                let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    thread_puller.pull(&template)
                }))
                .unwrap_or_else(|_| PullEnd::Failed("the pull panicked".to_owned()));
                match &end {
                    PullEnd::Failed(reason) => tracing::warn!(
                        template = %template.artifact_id,
                        %reason,
                        "a pushed template's pull failed"
                    ),
                    end => tracing::info!(
                        template = %template.artifact_id,
                        manifest = %template.manifest_digest,
                        level = ?template.level,
                        ?end,
                        took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                        "a pushed template's pull ended"
                    ),
                }
                if owner.ended(&template.artifact_id, &end, Instant::now()) {
                    owner.wake_owner();
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, template = %artifact, "a pushed template's pull did not start");
            if self.ended(
                &artifact,
                &PullEnd::Failed(error.to_string()),
                Instant::now(),
            ) {
                self.wake_owner();
            }
        }
    }
}

/// The wait after `failures` failed pulls in a row: 5 s, doubling, at most 5 minutes.
fn backoff(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    FIRST_RETRY.saturating_mul(1 << doublings).min(LAST_RETRY)
}

/// The node's own pulls: through the resolver and the engine, as a create's.
pub struct EnginePuller<D: Driver + 'static> {
    engine: Engine<D>,
    resolver: Arc<dyn ArtifactResolver>,
    /// The pushed startup checkpoints, whose image records a template that became held lets
    /// the node lay out again.
    startups: Option<Arc<PushedStartups>>,
}

impl<D: Driver + 'static> EnginePuller<D> {
    /// The pulls of `engine`, resolved by `resolver`; a target that becomes held lays out again
    /// the image records of `startups`.
    pub fn new(
        engine: Engine<D>,
        resolver: Arc<dyn ArtifactResolver>,
        startups: Option<Arc<PushedStartups>>,
    ) -> Self {
        EnginePuller {
            engine,
            resolver,
            startups,
        }
    }

    /// Whether the node holds `template` as its level asks.
    fn held(&self, template: &internal::RegisteredTemplateRef) -> bool {
        if at_head(template) {
            self.engine.holds_template_head(&template.artifact_id)
        } else {
            self.engine.holds_template(&template.artifact_id)
        }
    }
}

impl<D: Driver + 'static> Puller for EnginePuller<D> {
    fn alive(&self) -> bool {
        self.engine.is_alive()
    }

    fn holds(&self, template: &internal::RegisteredTemplateRef) -> bool {
        self.held(template)
    }

    fn pull(&self, template: &internal::RegisteredTemplateRef) -> PullEnd {
        let at_head = at_head(template);
        let pulled = crate::control::registered_pull(
            &self.engine,
            Some(self.resolver.as_ref()),
            template,
            &template.artifact_id,
            PULL_BUDGET,
        )
        .and_then(|pull| match pull {
            None => Ok(()),
            Some(pull) => {
                // Held at its head where a restore maps its images; otherwise pulled whole.
                let head = at_head
                    && self.engine.hold_template_head(
                        &pull,
                        &template.manifest_digest,
                        PULL_BUDGET,
                    )?;
                if head {
                    tracing::info!(template = %template.artifact_id, "a pushed template is held at its head");
                    Ok(())
                } else {
                    self.engine
                        .pull_for_later_starts(&pull, PULL_BUDGET)
                        .map_err(NodeApiError::from)
                }
            }
        });
        match pulled {
            Ok(()) if self.held(template) => PullEnd::Held,
            Ok(()) => {
                PullEnd::Failed("the pull ended and the node does not hold the template".to_owned())
            }
            Err(error)
                if error
                    .engine()
                    .and_then(agentrun_node::EngineError::refusal)
                    .is_some_and(|refusal| {
                        refusal.code() == agentrun_launch::RefusalCode::NodeBusy
                    }) =>
            {
                PullEnd::Busy
            }
            Err(error) => PullEnd::Failed(error.to_string()),
        }
    }

    fn became_held(&self) {
        // A held target told the node its images' chains: the image records that named one it
        // did not know are laid out again.
        if let Some(startups) = &self.startups {
            startups.relay_images(&self.engine);
        }
        self.engine.wake_hydration();
    }

    fn prepare_scratch(&self, disks: &[internal::TemplateScratchDisk]) {
        let shapes: Vec<ScratchShape> = (disks.iter())
            .filter_map(|disk| {
                let fs = match disk.fs {
                    internal::NodeMountEphemeralFs::Ext4 => ScratchFs::Ext4,
                    internal::NodeMountEphemeralFs::Xfs => ScratchFs::Xfs,
                };
                // One that no node can address is refused to the create that mounts it.
                ScratchShape::of_size(fs, disk.size_bytes).ok()
            })
            .collect();
        self.engine.prepare_scratch_bases(&shapes);
    }

    fn let_go_heads(&self, templates: &[internal::RegisteredTemplateRef]) {
        self.engine.let_go_template_heads(&|reference| {
            templates
                .iter()
                .any(|template| template.artifact_id == reference)
        });
    }
}

#[cfg(test)]
#[path = "distribution.test.rs"]
mod tests;
