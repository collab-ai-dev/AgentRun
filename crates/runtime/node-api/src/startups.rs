//! The startup checkpoints of the template targets a cell pushes: the node lays out those of
//! its own class, one at a time, and hands each held one to the engine's hydration.
//!
//! A checkpoint is of the node's class when the node presents its CPU template and the node's
//! restore format reads its format (the same family, at the same or a newer revision). One of
//! another class is ignored and nothing is kept of it; a node that states no class takes every
//! checkpoint as its own, so each is declined. A checkpoint is *wanted* (with a time it is due),
//! *laying*, *held*, or *declined* with a reason: a runtime the node cannot restore, an object
//! location that is not a durable origin, an origin the node does not read, a memory chain
//! without the remote memory plane, a disk chain without the remote disk plane. A decline lasts
//! until the push names another ready revision; a checkpoint named at a new ready revision starts
//! over, and one that leaves the push is forgotten.
//!
//! The lay-out runs on a thread of its own, the earliest due first and in push order among
//! equals. A checkpoint this node built (it holds the artifact as its own capture, not as a
//! closure it fetched) is held at once with nothing to fill. Otherwise its root is read as a
//! restore's would be, with no grant, and the engine writes its memory chain's document and names
//! the objects its jobs fill; the disk is left served, and the engine's settle lays it out once
//! its layers are held. A failure or a panic returns the checkpoint to *wanted*, due 30 s later.
//! Each change of the held set is handed to the engine, with the flat forms each template asks,
//! which wakes its hydration pass; the engine finds which held checkpoints are *ready*. A held
//! checkpoint whose image records named an image whose chain the node was not told (its
//! template not yet pulled nor held at its head) keeps them, and lays them out again each time
//! a pushed template becomes held.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{ArtifactId, SandboxId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_metrics::LabelSet;
use agentrun_node::{DistributionLevel, Engine, FlatAsk, HeldStartup, METRICS, StartupFillState};
use agentrun_vmm_driver::Driver;
use parking_lot::{Condvar, Mutex};

use crate::error::{NodeApiError, Result};
use crate::resolve::ArtifactResolver;

/// How long a lay-out that failed waits before it is due again.
pub const LAY_OUT_RETRY: Duration = Duration::from_secs(30);

/// How long one lay-out's reads may take.
pub const LAY_OUT_BUDGET: Duration = Duration::from_secs(60);

/// The longest the lay-out thread sleeps before it looks at the engine again.
const IDLE: Duration = Duration::from_secs(5);

/// Where a pushed startup checkpoint stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupPhase {
    /// Its lay-out is due at the time named.
    Wanted { due: Instant },
    /// Its lay-out runs.
    Laying,
    /// Laid out: the engine fills its jobs.
    Held(HeldStartup),
    /// Not laid out, for the reason named.
    Declined(String),
}

/// A pushed template's startup checkpoints of the node's class, as its holdings read them: a
/// template with none is named with its level alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateStartups {
    /// The template's level.
    pub level: DistributionLevel,
    /// Those laid out here.
    pub held: Vec<ArtifactId>,
    /// How many are not: wanted, laying or declined.
    pub unheld: usize,
}

/// What makes a checkpoint the node's own, and what the node can lay out.
#[derive(Clone, Debug, Default)]
pub struct NodeClass {
    /// The CPU templates the node presents; none where it states no class.
    pub cpu_templates: Option<Vec<String>>,
    /// The restore format the node reads.
    pub restore_format: internal::RestoreFormat,
    /// The agent wires the node restores (`major.minor`); none restores every one.
    pub agent_wires: Vec<String>,
    /// The durable origins the node reads.
    pub origins: Vec<String>,
    /// The node serves memory from remote chains.
    pub memory_plane: bool,
    /// The node serves disks from remote chains.
    pub disk_plane: bool,
}

/// What a push makes of one startup checkpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Of the node's class: laid out.
    Own,
    /// Of another class: ignored.
    Other,
    /// Declined, for the reason named.
    Declined(String),
}

/// The verdict of `class` on `startup`.
pub(crate) fn classify(startup: &internal::RegisteredStartupRef, class: &NodeClass) -> Verdict {
    let Some(templates) = &class.cpu_templates else {
        return Verdict::Declined("the node states no class".to_owned());
    };
    let format = &startup.restore_format;
    if !templates.contains(&startup.cpu_template)
        || format.family != class.restore_format.family
        || class.restore_format.revision < format.revision
    {
        return Verdict::Other;
    }
    let major = |wire: &str| wire.split_once('.').map(|(major, _)| major.to_owned());
    if !class.agent_wires.is_empty()
        && !class
            .agent_wires
            .iter()
            .any(|wire| major(wire).is_some() && major(wire) == major(&startup.agent_wire))
    {
        return Verdict::Declined(format!(
            "a runtime the node cannot restore: agent wire {}",
            startup.agent_wire
        ));
    }
    let Some(origin) = startup
        .object_url
        .strip_prefix("origin://")
        .and_then(|rest| rest.split('/').next())
        .filter(|origin| !origin.is_empty())
    else {
        return Verdict::Declined("its objects are not on a durable origin".to_owned());
    };
    if !class.origins.iter().any(|read| read == origin) {
        return Verdict::Declined(format!("the node does not read the origin {origin}"));
    }
    if startup.memory_chain.is_some() && !class.memory_plane {
        return Verdict::Declined("a memory chain, and the node has no remote memory plane".into());
    }
    if startup.rootfs_chain.is_some() && !class.disk_plane {
        return Verdict::Declined("a disk chain, and the node has no remote disk plane".into());
    }
    Verdict::Own
}

fn level_of(level: internal::DistributionLevel) -> DistributionLevel {
    match level {
        internal::DistributionLevel::Head => DistributionLevel::Head,
        internal::DistributionLevel::Hot => DistributionLevel::Hot,
        internal::DistributionLevel::Disk => DistributionLevel::Disk,
        internal::DistributionLevel::Full => DistributionLevel::Full,
    }
}

#[derive(Clone, Debug)]
struct Entry {
    startup: internal::RegisteredStartupRef,
    /// The reference of the template the checkpoint starts.
    template: String,
    /// The copy at the origin of each object of the template, by object name: what the hot
    /// jobs of the template's images read its layers by.
    copies: std::collections::BTreeMap<String, String>,
    level: DistributionLevel,
    /// The settled forms its template asks.
    flat: FlatAsk,
    phase: StartupPhase,
}

impl Entry {
    fn is(&self, other: &internal::RegisteredStartupRef) -> bool {
        self.startup.artifact_id == other.artifact_id
            && self.startup.ready_revision == other.ready_revision
    }
}

#[derive(Debug, Default)]
struct State {
    entries: Vec<Entry>,
    /// Each template the last push named, by its reference, with its level, in push order: a
    /// template with no checkpoint of the node's class has no entry.
    templates: Vec<(String, DistributionLevel)>,
    worker: bool,
    /// What this set last added to the process's checkpoints of each state.
    reported: [i64; StartupFillState::CARDINALITY],
}

impl State {
    /// Moves the process's checkpoints of each state by what changed of this set's.
    fn report(&mut self) {
        let mut counts = [0i64; StartupFillState::CARDINALITY];
        for entry in &self.entries {
            let state = match entry.phase {
                StartupPhase::Wanted { .. } => StartupFillState::Wanted,
                StartupPhase::Laying => StartupFillState::Laying,
                StartupPhase::Held(_) => StartupFillState::Held,
                StartupPhase::Declined(_) => StartupFillState::Declined,
            };
            counts[state.index()] += 1;
        }
        for state in [
            StartupFillState::Wanted,
            StartupFillState::Laying,
            StartupFillState::Held,
            StartupFillState::Ready,
            StartupFillState::Declined,
        ] {
            let index = state.index();
            METRICS
                .startup_fill_checkpoints
                .with(state)
                .add(counts[index] - self.reported[index]);
        }
        self.reported = counts;
    }

    fn held(&self) -> Vec<HeldStartup> {
        self.entries
            .iter()
            .filter_map(|entry| match &entry.phase {
                StartupPhase::Held(held) => Some(held.clone()),
                _ => None,
            })
            .collect()
    }
}

/// The pushed startup checkpoints and their lay-out.
#[derive(Debug, Default)]
pub struct PushedStartups {
    state: Mutex<State>,
    wake: Condvar,
}

impl PushedStartups {
    /// No checkpoint pushed yet.
    pub fn new() -> Arc<Self> {
        Arc::new(PushedStartups::default())
    }

    /// Each checkpoint the set names and where it stands, in push order.
    pub fn phases(&self) -> Vec<(String, StartupPhase)> {
        self.state
            .lock()
            .entries
            .iter()
            .map(|entry| (entry.startup.artifact_id.clone(), entry.phase.clone()))
            .collect()
    }

    /// Each pushed template's startup checkpoints of the node's class, by the template's
    /// reference: every template the push names, those with no such checkpoint too, since a
    /// level asks of them what it asks of their root alone.
    pub fn by_template(&self) -> std::collections::BTreeMap<String, TemplateStartups> {
        let mut templates = std::collections::BTreeMap::<String, TemplateStartups>::new();
        let state = self.state.lock();
        for (reference, level) in &state.templates {
            templates
                .entry(reference.clone())
                .or_insert_with(|| TemplateStartups {
                    level: *level,
                    held: Vec::new(),
                    unheld: 0,
                });
        }
        for entry in &state.entries {
            let template =
                templates
                    .entry(entry.template.clone())
                    .or_insert_with(|| TemplateStartups {
                        level: entry.level,
                        held: Vec::new(),
                        unheld: 0,
                    });
            match &entry.phase {
                StartupPhase::Held(held) => template.held.push(held.artifact),
                _ => template.unheld += 1,
            }
        }
        templates
    }

    /// Applies the accepted set `templates` for a node of `class`: the startup checkpoints of
    /// the node's class are kept, each where it stood where the set names it at the same ready
    /// revision; the engine is handed the held set; the lay-out thread starts with the first
    /// push. A node that resolves nothing lays out nothing.
    pub fn push<D: Driver + 'static>(
        self: &Arc<Self>,
        engine: &Engine<D>,
        resolver: Option<&Arc<dyn ArtifactResolver>>,
        templates: &[internal::RegisteredTemplateRef],
        class: &NodeClass,
    ) {
        let Some(resolver) = resolver else {
            return;
        };
        let (held, start) = self.apply(templates, class, Instant::now());
        engine.hold_startups(held);
        self.wake.notify_all();
        if start {
            let startups = Arc::clone(self);
            let engine = engine.clone();
            let resolver = Arc::clone(resolver);
            let spawned = std::thread::Builder::new()
                .name("startup-layout".to_owned())
                .spawn(move || startups.run(&engine, resolver.as_ref()));
            if let Err(error) = spawned {
                tracing::warn!(%error, "the lay-out of pushed startup checkpoints did not start");
                self.state.lock().worker = false;
            }
        }
    }

    /// Lays out again the image records of each held checkpoint whose lay-out named an image the
    /// node was not told the chain of, and hands the engine the held set where one changed: a
    /// template that became held told the node its images' chains.
    pub fn relay_images<D: Driver + 'static>(&self, engine: &Engine<D>) {
        let pending: Vec<HeldStartup> = self
            .state
            .lock()
            .entries
            .iter()
            .filter_map(|entry| match &entry.phase {
                StartupPhase::Held(held) if held.images_pending() => Some(held.clone()),
                _ => None,
            })
            .collect();
        let relaid: Vec<HeldStartup> = pending
            .into_iter()
            .filter_map(|mut held| engine.relay_startup_images(&mut held).then_some(held))
            .collect();
        if relaid.is_empty() {
            return;
        }
        let held = {
            let mut state = self.state.lock();
            for mut held in relaid {
                // A checkpoint a push moved on meanwhile keeps where it stands.
                if let Some(StartupPhase::Held(current)) = state
                    .entries
                    .iter_mut()
                    .map(|entry| &mut entry.phase)
                    .find(|phase| match phase {
                        StartupPhase::Held(current) => current.artifact == held.artifact,
                        _ => false,
                    })
                    && current.images_pending()
                {
                    held.level = current.level;
                    held.flat = current.flat;
                    *current = held;
                }
            }
            state.held()
        };
        engine.hold_startups(held);
    }

    /// The state half of [`PushedStartups::push`] at `now`: answers the held set, and whether
    /// the lay-out thread is to start.
    fn apply(
        &self,
        templates: &[internal::RegisteredTemplateRef],
        class: &NodeClass,
        now: Instant,
    ) -> (Vec<HeldStartup>, bool) {
        let mut state = self.state.lock();
        let mut entries: Vec<Entry> = Vec::new();
        for template in templates {
            let level = level_of(template.level);
            let flat = FlatAsk {
                disk: template.flat_disk,
                memory: template.flat_memory,
            };
            for startup in &template.startups {
                if entries
                    .iter()
                    .any(|entry| entry.startup.artifact_id == startup.artifact_id)
                {
                    continue;
                }
                let before = state.entries.iter().find(|entry| entry.is(startup));
                let phase = match classify(startup, class) {
                    Verdict::Other => continue,
                    Verdict::Declined(reason) => {
                        if before.is_none_or(|before| {
                            before.phase != StartupPhase::Declined(reason.clone())
                        }) {
                            tracing::info!(
                                artifact = %startup.artifact_id,
                                %reason,
                                "a pushed startup checkpoint is declined"
                            );
                        }
                        StartupPhase::Declined(reason)
                    }
                    Verdict::Own => match before.map(|before| before.phase.clone()) {
                        Some(StartupPhase::Held(mut held)) => {
                            held.level = level;
                            held.flat = flat;
                            StartupPhase::Held(held)
                        }
                        Some(phase @ (StartupPhase::Wanted { .. } | StartupPhase::Laying)) => phase,
                        Some(StartupPhase::Declined(_)) | None => StartupPhase::Wanted { due: now },
                    },
                };
                entries.push(Entry {
                    startup: startup.clone(),
                    template: template.artifact_id.clone(),
                    copies: template
                        .copies
                        .iter()
                        .flatten()
                        .map(|copy| (copy.name.clone(), copy.copy.clone()))
                        .collect(),
                    level,
                    flat,
                    phase,
                });
            }
        }
        state.entries = entries;
        state.templates = templates
            .iter()
            .map(|template| (template.artifact_id.clone(), level_of(template.level)))
            .collect();
        state.report();
        let start = !state.worker
            && state
                .entries
                .iter()
                .any(|entry| matches!(entry.phase, StartupPhase::Wanted { .. }));
        if start {
            state.worker = true;
        }
        (state.held(), start)
    }

    /// Where the lay-out of the checkpoint `entry` names ended, unless a push moved it on
    /// meanwhile; answers the held set.
    fn laid(&self, entry: &Entry, phase: StartupPhase) -> Vec<HeldStartup> {
        let mut state = self.state.lock();
        if let Some(current) = state
            .entries
            .iter_mut()
            .find(|current| current.is(&entry.startup) && current.phase == StartupPhase::Laying)
        {
            current.phase = match phase {
                StartupPhase::Held(mut held) => {
                    held.level = current.level;
                    held.flat = current.flat;
                    StartupPhase::Held(held)
                }
                other => other,
            };
        }
        state.report();
        state.held()
    }

    /// The lay-out thread: one checkpoint at a time, until the engine halts.
    fn run<D: Driver + 'static>(&self, engine: &Engine<D>, resolver: &dyn ArtifactResolver) {
        while engine.is_alive() {
            let Some(entry) = self.next_due() else {
                continue;
            };
            let started = Instant::now();
            let laid = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                lay_out(engine, resolver, &entry)
            }));
            let phase = match laid {
                Ok(Ok(held)) => {
                    tracing::info!(
                        artifact = %entry.startup.artifact_id,
                        memory_chain = ?held.memory_chain(),
                        took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                        "a pushed startup checkpoint is laid out"
                    );
                    StartupPhase::Held(held)
                }
                Ok(Err(error)) => {
                    tracing::warn!(
                        artifact = %entry.startup.artifact_id,
                        %error,
                        "a pushed startup checkpoint's lay-out failed"
                    );
                    StartupPhase::Wanted {
                        due: Instant::now() + LAY_OUT_RETRY,
                    }
                }
                Err(_) => {
                    tracing::warn!(
                        artifact = %entry.startup.artifact_id,
                        "a pushed startup checkpoint's lay-out panicked"
                    );
                    StartupPhase::Wanted {
                        due: Instant::now() + LAY_OUT_RETRY,
                    }
                }
            };
            let held = self.laid(&entry, phase);
            engine.hold_startups(held);
        }
        self.state.lock().worker = false;
    }

    /// The checkpoint due first, marked *laying*; none after a wait for a push, a due time or
    /// [`IDLE`].
    fn next_due(&self) -> Option<Entry> {
        self.next_due_at(Instant::now())
    }

    fn next_due_at(&self, now: Instant) -> Option<Entry> {
        let mut state = self.state.lock();
        let due = state
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| match entry.phase {
                StartupPhase::Wanted { due } => Some((due, index)),
                _ => None,
            })
            .min();
        match due {
            Some((due, index)) if due <= now => {
                let entry = &mut state.entries[index];
                entry.phase = StartupPhase::Laying;
                let entry = entry.clone();
                state.report();
                Some(entry)
            }
            Some((due, _)) => {
                let _ = self.wake.wait_for(&mut state, (due - now).min(IDLE));
                None
            }
            None => {
                let _ = self.wake.wait_for(&mut state, IDLE);
                None
            }
        }
    }
}

/// Lays out one checkpoint: held at once where the node built it, else read as a restore of it
/// would be and handed to the engine.
fn lay_out<D: Driver + 'static>(
    engine: &Engine<D>,
    resolver: &dyn ArtifactResolver,
    entry: &Entry,
) -> Result<HeldStartup> {
    let artifact = ArtifactId::parse(&entry.startup.artifact_id)
        .map_err(|error| NodeApiError::invalid(format!("artifact: {error}")))?;
    if engine.built_artifact(&artifact) {
        return Ok(HeldStartup::built_here(artifact, entry.level).of_template(&entry.template));
    }
    let tenant = agentrun_node::node_tenant()?;
    let sandbox = SandboxId::from_uuid(tenant, Uuid::now_v7(), engine.identity().node_tag());
    let deadline = std::time::SystemTime::now()
        .checked_add(LAY_OUT_BUDGET)
        .and_then(|deadline| deadline.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(u64::MAX, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
    let (checkpoint, disks) = resolver
        .startup(&entry.startup, sandbox, deadline)
        .map_err(|error| {
            NodeApiError::refused(
                agentrun_error::InternalCode::ArtifactUnavailable,
                format!("the checkpoint was not read: {error}"),
            )
        })?;
    let mut held = engine
        .lay_out_startup(artifact, entry.level, checkpoint.served.as_ref(), &disks)?
        .of_template(&entry.template);
    // The images the build recorded the first reads of are warmed by the template's copies of
    // their layers, read for the checkpoint's own source.
    let source = checkpoint.served.as_ref().map_or_else(
        || entry.startup.manifest_digest.clone(),
        |served| served.source.clone(),
    );
    engine.lay_out_startup_images(
        &mut held,
        checkpoint.image_reads.as_ref(),
        &source,
        &entry.copies,
    );
    Ok(held.with_closure(checkpoint, disks))
}

#[cfg(test)]
#[path = "startups.test.rs"]
mod tests;
