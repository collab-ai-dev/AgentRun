//! Startup checkpoints: the steps of every startup build between its ready guest and its
//! capture, and a node-configured template's startup checkpoint.
//!
//! **The steps** (a registered template's build and a node-configured one's alike):
//!
//! 1. **The SDK's command.** Where the template runs the SDK daemon, one command runs through it
//!    as the SDK runs one, and one that does not fails the build: every sandbox of the template
//!    would run none. What it read stays in the page cache that the checkpoint keeps, so the
//!    first command of each sandbox finds it in memory.
//! 2. **Settle.** The agent runs each settle command as root within its bound; one the guest
//!    refuses, that fails or that runs past its bound (ended by the node) is logged and the build
//!    goes on; one whose end the node did not see fails it, as the capture could hold it running.
//!    Then the node waits a fixed time.
//! 3. **Trim.** The guest trims its disks within the trim budget, as before every capture: best
//!    effort, a trim that does not run is logged. It comes before the shed, so the shed drops the
//!    block bitmaps the trim read.
//! 4. **Shed and stop.** One reclaim request carries the configured steps and, last,
//!    `stop_reclaim`, each within the step budget. A step or a stop that does not answer `ran`
//!    fails the build; a stop answered `unsupported` (a guest that runs no reclaim) is counted.
//! 5. **The backend's shed.** Where the plan names steps, the backend then sheds the guest's
//!    free pages within the shed bound (Firecracker's free page hinting run, Cloud Hypervisor's
//!    wait for its anonymous memory to hold). A shed that ends short of its goal (`not_applied`:
//!    refused, or stopped at its bound) costs the checkpoint only its size, so it is counted and
//!    the build goes on; one whose end the driver cannot see fails the build, since the guest
//!    could still hold the pages it hinted.
//!
//! **The images.** A build maps an overlay root's images as pmem where the node lays them out so
//! and its VMM attaches pmem, so no drive's page cache enters the checkpoint: the decoded files
//! where the node holds every image decoded, else the devices that serve them where its VMM maps
//! one as pmem, else the decoded files after the hydration loop filled every image, which a build
//! that names `hydrate: false` refuses (`unsupported`). A node that lays images out as drives
//! maps them as drives and refuses nothing.
//!
//! **A node-configured template's checkpoint** is the template booted at a shape, ready, its
//! `before_checkpoint` hook run, captured, and the build sandbox ended. A start of the template
//! from its startup checkpoint is a restore of that capture; until one exists it answers
//! `snapshot_not_ready`.
//!
//! - A build runs synchronously in its caller's place; a build of a template whose build runs is
//!   refused, retryable. A later build replaces the earlier checkpoint, which is released once
//!   the new one is recorded.
//! - The build sandbox belongs to the node's own tenant, which no tenant bearer names: the
//!   checkpoint is the template's, restored by every tenant that starts it.
//! - The record is kept in the node database's metadata, by template name.

use std::time::Duration;

use agentrun_domain::{SandboxClass, SandboxLimits, Size};
use agentrun_guest_wire::ReclaimGuestRequest;
use agentrun_guest_wire::operations::{ReclaimResult, ReclaimStep};
use agentrun_identity::{ArtifactId, OperationId, SandboxId, SemanticDigest, TenantId, Uuid};
use agentrun_node_store::{SandboxRole, WriterUse};
use agentrun_vmm_driver::{Disposition, Driver, ShedRequest};
use agentrun_vmm_ir::{OverlayTransport, Support};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::Engine;
use crate::entry::registered::image_transport;
use crate::entry::{CreateRequest, StartOptions, StartSource, StartupPrime, live_row};
use crate::error::{EngineError, Result, StoreSnafu};
use crate::metrics::StartupShort;
use crate::restore::guest_failure;
use crate::subsystems::{CommandEnd, GuestError};

/// The metadata key prefix of a template's startup checkpoint.
const KEY_PREFIX: &str = "startup-checkpoint:";

/// The longest step budget the agent wire takes.
const STEP_BUDGET_MAX: Duration = Duration::from_secs(60);

/// How a startup build's VM maps an overlay root's images.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildImages {
    /// As read-only drives: the node does not lay images out as pmem.
    Drives,
    /// As pmem over the decoded files the node holds.
    Decoded,
    /// As pmem over the devices that serve them, waiting on no fill.
    ServedDevices,
    /// As pmem over the decoded files, once the hydration loop filled every image's objects.
    Filled,
}

/// What decides how a startup build maps its images.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageFacts {
    /// The node lays an overlay root's images out as pmem, and its VMM attaches pmem.
    pub pmem: bool,
    /// The node holds every image decoded once it holds the template.
    pub every_image_decoded: bool,
    /// The VMM maps a device the remote process serves as a pmem device.
    pub pmem_over_served_device: bool,
}

impl ImageFacts {
    /// How the build maps its images; one that would fill them first refuses `hydrate: false`.
    pub fn build_images(self, hydrate: bool) -> Result<BuildImages> {
        if !self.pmem {
            return Ok(BuildImages::Drives);
        }
        if self.every_image_decoded {
            return Ok(BuildImages::Decoded);
        }
        if self.pmem_over_served_device {
            return Ok(BuildImages::ServedDevices);
        }
        if !hydrate {
            return Err(EngineError::Unsupported {
                what: "a startup build with hydrate false: the build fills its images before \
                       it maps them, and this node's VMM maps no served device"
                    .to_owned(),
                location: snafu::location!(),
            });
        }
        Ok(BuildImages::Filled)
    }
}

/// The bounds of a startup build's steps between its ready guest and its capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupBuildSettings {
    /// The settle's commands, each an argv the agent runs as root.
    pub settle_commands: Vec<Vec<String>>,
    /// Each settle command's bound.
    pub settle_command_budget: Duration,
    /// The fixed wait after the settle's commands.
    pub settle_wait: Duration,
    /// The guest's trim of its disks.
    pub trim_budget: Duration,
    /// The shed's steps, before `stop_reclaim`.
    pub reclaim_steps: Vec<ReclaimStep>,
    /// Each shed step's bound, the stop's included.
    pub reclaim_step_budget: Duration,
    /// The bound of the backend's shed after the steps.
    pub shed_bound: Duration,
}

impl Default for StartupBuildSettings {
    fn default() -> Self {
        StartupBuildSettings {
            settle_commands: vec![vec!["ls".to_owned(), "-al".to_owned(), "/".to_owned()]],
            settle_command_budget: Duration::from_millis(5_000),
            settle_wait: Duration::from_millis(3_000),
            trim_budget: Duration::from_millis(1_000),
            reclaim_steps: Vec::new(),
            reclaim_step_budget: Duration::from_millis(5_000),
            shed_bound: Duration::from_millis(10_000),
        }
    }
}

impl StartupBuildSettings {
    /// The steps the node file's `[template]` and `[reclaim]` sections set. A shed step the
    /// agent wire does not name, or one a startup build sends on its own, is refused.
    pub fn from_config(
        template: &agentrun_node_config::TemplateSettings,
        reclaim: &agentrun_node_config::ReclaimSettings,
    ) -> Result<Self> {
        let reclaim_steps = shed_steps(
            "template.startup_reclaim.steps",
            &template.startup_reclaim.steps,
        )?;
        Ok(StartupBuildSettings {
            settle_commands: template.startup_settle.commands.clone(),
            settle_command_budget: Duration::from_millis(
                template.startup_settle.command_budget_ms.max(1),
            ),
            settle_wait: Duration::from_millis(template.startup_settle.wait_ms),
            trim_budget: Duration::from_millis(reclaim.trim_budget_ms.max(1)),
            reclaim_steps,
            reclaim_step_budget: Duration::from_millis(
                template.startup_reclaim.step_budget_ms.max(1),
            ),
            shed_bound: Duration::from_millis(template.startup_reclaim.hinting_bound_ms.max(1)),
        })
    }
}

/// The part of the settle's wait over which a startup guest's CPU time is read.
const REST_READ: Duration = Duration::from_secs(1);

/// The shed steps that `key` of the node file names. One the agent wire does not name, and one that
/// a build sends on its own, is refused.
pub(crate) fn shed_steps(key: &str, names: &[String]) -> Result<Vec<ReclaimStep>> {
    let step = |name: &String| {
        serde_json::from_value::<ReclaimStep>(serde_json::Value::String(name.clone()))
            .ok()
            .filter(|step| !matches!(step, ReclaimStep::Fstrim | ReclaimStep::StopReclaim))
            .ok_or_else(|| EngineError::invalid(format!("{key}: `{name}` is no shed step")))
    };
    names.iter().map(step).collect()
}

/// A step budget as the agent wire carries it: 1 ms to 60 s.
fn wire_budget(budget: Duration) -> u32 {
    u32::try_from(
        budget
            .clamp(Duration::from_millis(1), STEP_BUDGET_MAX)
            .as_millis(),
    )
    .unwrap_or(u32::MAX)
}

/// The bound of a reclaim request of `steps` steps of `budget` each: every step, and one budget
/// more for the exchange itself.
pub(crate) fn reclaim_bound(budget: Duration, steps: usize) -> Duration {
    budget.saturating_mul(u32::try_from(steps).unwrap_or(u32::MAX).saturating_add(1))
}

/// A build's trim of its guest's disks at `generation`, as before every capture.
pub(crate) fn trim_request(generation: u64, plan: &StartupBuildSettings) -> ReclaimGuestRequest {
    ReclaimGuestRequest {
        generation,
        steps: vec![ReclaimStep::Fstrim],
        step_budget_ms: wire_budget(plan.trim_budget),
        trim_round: None,
    }
}

/// A build's shed of its guest at `generation`: the plan's steps, then `stop_reclaim`.
pub(crate) fn shed_request(generation: u64, plan: &StartupBuildSettings) -> ReclaimGuestRequest {
    let mut steps = plan.reclaim_steps.clone();
    steps.push(ReclaimStep::StopReclaim);
    ReclaimGuestRequest {
        generation,
        steps,
        step_budget_ms: wire_budget(plan.reclaim_step_budget),
        trim_round: None,
    }
}

/// The node's own tenant: the owner of what the node builds for itself, `00000000`, which no
/// tenant bearer names.
pub fn node_tenant() -> Result<TenantId> {
    TenantId::from_value(0).ok_or_else(|| EngineError::invalid("the node's own tenant"))
}

/// A template's startup checkpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartupCheckpoint {
    /// The template.
    pub template: String,
    /// The checkpoint a start of the template restores.
    pub artifact_id: ArtifactId,
    /// The vCPUs it was built at.
    pub vcpus: u32,
    /// The memory it was built at, in MiB.
    pub mem_mib: u64,
    /// When it was built, Unix milliseconds.
    pub built_at_ms: i64,
}

/// A build's place: a template's build at a time; leaving gives the place back.
struct Building<'a> {
    builds: &'a parking_lot::Mutex<ahash::AHashSet<String>>,
    template: String,
}

impl Drop for Building<'_> {
    fn drop(&mut self) {
        self.builds.lock().remove(&self.template);
    }
}

fn key(template: &str) -> String {
    format!("{KEY_PREFIX}{template}")
}

impl<D: Driver + 'static> Engine<D> {
    /// This node's facts for how a startup build maps a registered template's images. Its pull
    /// decodes every image into the decoded store before the VM boots, so it holds each decoded.
    pub fn startup_image_facts(&self) -> ImageFacts {
        let matrix = self.core.driver.capabilities();
        ImageFacts {
            pmem: image_transport(&self.core.settings) == OverlayTransport::Pmem
                && matrix.overlay_pmem,
            every_image_decoded: true,
            // The node checks its descriptions against every host proof.
            pmem_over_served_device: matrix.pmem_over_served_device != Support::No,
        }
    }

    /// The startup checkpoint of `template`, where one was built.
    pub fn startup_checkpoint(&self, template: &str) -> Result<Option<StartupCheckpoint>> {
        self.core.check_alive()?;
        let text = self
            .core
            .store
            .node()
            .read(|view| view.metadata(&key(template)))
            .context(StoreSnafu)?;
        text.map(|text| {
            serde_json::from_str(&text).map_err(|error| EngineError::Record {
                what: "a startup checkpoint",
                error,
                location: snafu::location!(),
            })
        })
        .transpose()
    }

    /// The checkpoint a start of `template` from its startup checkpoint restores; refused
    /// `snapshot_not_ready` until one exists.
    pub fn startup_artifact(&self, template: &str) -> Result<ArtifactId> {
        self.startup_checkpoint(template)?
            .map(|startup| startup.artifact_id)
            .ok_or_else(|| EngineError::SnapshotNotReady {
                template: template.to_owned(),
                location: snafu::location!(),
            })
    }

    /// Waits `wait` for the guest of `sandbox` to come to rest. Answers what its VMM used of the CPUs
    /// over the last second of it, in thousandths of one; none where the wait is shorter than
    /// that, or the backend reads no CPU time.
    fn come_to_rest(&self, sandbox: &SandboxId, wait: Duration) -> Option<u64> {
        let Some(rest) = wait.checked_sub(REST_READ) else {
            std::thread::sleep(wait);
            return None;
        };
        std::thread::sleep(rest);
        let used = || Some(self.vm_usage(sandbox)??.cpu_usec);
        let (before, began) = (used(), std::time::Instant::now());
        std::thread::sleep(REST_READ);
        let passed = u64::try_from(began.elapsed().as_micros()).ok()?;
        let used = used()?.saturating_sub(before?);
        Some(used.saturating_mul(1_000) / passed.max(1))
    }

    /// The steps of a startup build between its ready guest `sandbox` and its capture: the SDK's
    /// command, the settle, the look at an Android's services, the trim, and the shed with the stop of the guest's reclaim, keyed by
    /// `operation`. A guest whose profile has no reclaim is asked for none of it: a refusal of a
    /// guest whose profile has one means another agent than its template's, and fails the build.
    pub(crate) fn startup_steps(&self, sandbox: SandboxId, operation: OperationId) -> Result<()> {
        let core = &self.core;
        let plan = &core.settings.startup_build;
        let entry = live_row(core, sandbox)?;
        let Some((backend, generation)) = core.live.filed(&sandbox) else {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: the node does not hold its VM"
            )));
        };
        let target = core
            .target(&entry, backend, generation)
            .ok_or_else(|| EngineError::invalid("a running row names no execution"))?;
        let failed = |reason: String| EngineError::StartFailed {
            sandbox,
            reason,
            output: None,
            location: snafu::location!(),
        };
        let key = format!("{operation}:sdk-programs");
        crate::envd::check_command(core, &target, &entry.record, &key)?;
        let profile = core.guest_profile();
        let commands: &[Vec<String>] = match profile.settle_commands {
            true => &plan.settle_commands,
            false => &[],
        };
        for (index, argv) in commands.iter().enumerate() {
            let key = format!("{operation}:settle:{index}");
            match core
                .guest
                .run_command(&target, &key, argv, plan.settle_command_budget)
            {
                Ok(CommandEnd::Exited { exit_code: 0, .. }) => {}
                Ok(CommandEnd::Exited { exit_code, .. }) => {
                    tracing::info!(%sandbox, ?argv, exit_code, "a settle command failed");
                }
                Ok(CommandEnd::Refused { reason }) | Err(GuestError::Unanswered { reason }) => {
                    tracing::info!(%sandbox, ?argv, reason, "a settle command did not run");
                }
                Ok(CommandEnd::TimedOut) => {
                    tracing::info!(%sandbox, ?argv, "a settle command ran past its bound");
                }
                Ok(CommandEnd::Unseen { reason }) => {
                    return Err(failed(format!(
                        "the settle command {argv:?} may run on: {reason}"
                    )));
                }
                Err(error) => return Err(guest_failure(sandbox, error)),
            }
        }
        if let Some(millicores) = self.come_to_rest(&sandbox, plan.settle_wait) {
            tracing::info!(%sandbox, millicores, "what a startup guest still does at rest, every sandbox of its version does");
        }
        if core.settings.boots_android() {
            core.android_serves(&target, &format!("{operation}:android-serving"))?;
        }
        if !profile.reclaim {
            let short = StartupShort::NoReclaim;
            crate::METRICS.startup_builds_short_total.with(short).inc();
            tracing::info!(%sandbox, guest = profile.name, "a startup guest whose agent gives no memory back is captured as it is: every page it touched");
            return Ok(());
        }
        let trim = trim_request(generation.0, plan);
        match core.guest.reclaim(
            &target,
            &format!("{operation}:trim"),
            &trim,
            reclaim_bound(plan.trim_budget, 1),
        ) {
            Ok(outcomes) => {
                for outcome in outcomes.iter().filter(|o| o.outcome != ReclaimResult::Ran) {
                    tracing::info!(%sandbox, outcome = %outcome.outcome, "the build's trim did not run whole");
                }
            }
            Err(error) => tracing::info!(%sandbox, %error, "the build's trim did not run"),
        }
        let shed = shed_request(generation.0, plan);
        let steps = shed.steps.clone();
        let outcomes = core
            .guest
            .reclaim(
                &target,
                &format!("{operation}:shed"),
                &shed,
                reclaim_bound(plan.reclaim_step_budget, steps.len()),
            )
            .map_err(|error| failed(format!("the guest's shed did not answer: {error}")))?;
        for step in &steps {
            let outcome = outcomes
                .iter()
                .find(|outcome| outcome.step == *step)
                .map(|outcome| outcome.outcome);
            match (step, outcome) {
                (_, Some(ReclaimResult::Ran)) => {}
                (ReclaimStep::StopReclaim, Some(ReclaimResult::Unsupported)) => {
                    let short = StartupShort::NoReclaim;
                    crate::METRICS.startup_builds_short_total.with(short).inc();
                    tracing::warn!(%sandbox, "a startup guest runs no reclaim: no sandbox of its version gives back a file page it no longer reads");
                }
                (step, Some(outcome)) => {
                    return Err(failed(format!("the shed's step {step} answered {outcome}")));
                }
                (step, None) => {
                    return Err(failed(format!("the shed's step {step} has no answer")));
                }
            }
        }
        if plan.reclaim_steps.is_empty() {
            return Ok(());
        }
        self.backend_shed(sandbox, operation)
    }

    /// The backend's shed of the build sandbox's free pages, within the plan's shed bound.
    fn backend_shed(&self, sandbox: SandboxId, operation: OperationId) -> Result<()> {
        let core = &self.core;
        let Some(live) = core.live.take(&sandbox) else {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: the node does not hold its VM"
            )));
        };
        let started = std::time::Instant::now();
        let shed = core.driver.shed(
            operation,
            &live.vm,
            ShedRequest {
                deadline: started + core.settings.startup_build.shed_bound,
            },
        );
        core.file(sandbox, live);
        match shed {
            Ok(()) => {
                tracing::info!(%sandbox, took_ms = started.elapsed().as_millis(), "the backend shed the build's free pages");
                Ok(())
            }
            Err(error) if error.disposition() == Disposition::NotApplied => {
                let short = StartupShort::PagesKept;
                crate::METRICS.startup_builds_short_total.with(short).inc();
                tracing::warn!(%sandbox, %error, "the backend did not shed the build's free pages: the checkpoint is larger");
                Ok(())
            }
            Err(source) => Err(EngineError::Driver {
                operation: "shed the guest's free pages",
                source,
                location: snafu::location!(),
            }),
        }
    }

    /// Builds the startup checkpoint of the held template `template` at `size`: a boot, ready,
    /// its `before_checkpoint` hook run, settled, trimmed and shed, captured, then ended. A build
    /// during another build of the template is refused, retryable; an aborting hook fails the build.
    pub fn build_startup(&self, template: &str, size: Size) -> Result<StartupCheckpoint> {
        self.build_startup_under(template, size, None)
    }

    /// Builds the startup checkpoint of `template` at `size`, its build sandbox bound to
    /// `network` (the node's default network on a node that runs one).
    pub fn build_startup_under(
        &self,
        template: &str,
        size: Size,
        network: Option<crate::NetworkBinding>,
    ) -> Result<StartupCheckpoint> {
        let core = &self.core;
        core.check_alive()?;
        // Read before the template is looked for: a registration that ends between the two is seen.
        let registering = core.registering.lock().contains(template);
        if core.assembly.resolve_template(template).is_err() {
            if registering {
                return Err(EngineError::recovering(format!(
                    "template {template} of the node file is being registered: retry once it is held"
                )));
            }
            return Err(EngineError::TemplateNotFound {
                template: template.to_owned(),
                location: snafu::location!(),
            });
        }
        if !core.startup_builds.lock().insert(template.to_owned()) {
            return Err(EngineError::recovering(format!(
                "a startup build of {template} runs: retry once it ended"
            )));
        }
        let _building = Building {
            builds: &core.startup_builds,
            template: template.to_owned(),
        };
        let sandbox = SandboxId::standalone_create(node_tenant()?, core.identity.node_tag());
        let operation = OperationId::from_uuid(Uuid::now_v7());
        let start = self.template_start(template);
        let prime = start.as_ref().map(StartupPrime::of).transpose()?.flatten();
        let lives = crate::entry::prepare::build_work(start.as_ref(), prime.as_ref())
            + core.settings.max_create_budget;
        let request = CreateRequest {
            sandbox_id: sandbox,
            placement_operation_id: None,
            target_instance: None,
            not_after_ms: None,
            budget: core.settings.max_create_budget,
            digest: SemanticDigest::of_bytes(format!("startup:{template}:{operation}").as_bytes()),
            source: StartSource::Template {
                reference: template.to_owned(),
            },
            size: Some(size),
            vcpus_resize: None,
            mem_resize: None,
            class: SandboxClass::LatencySensitive,
            limits: SandboxLimits::UNLIMITED,
            lifecycle: crate::entry::prepare::build_lifecycle(lives),
            labels: std::collections::BTreeMap::new(),
            metadata: std::collections::BTreeMap::new(),
            disk_mib: None,
        };
        self.create_with_options(
            request,
            StartOptions {
                role: Some(SandboxRole::Build),
                network,
                ..StartOptions::default()
            },
        )?;
        let captured = self.capture_startup(sandbox, operation, None, prime.as_ref())?;
        let startup = StartupCheckpoint {
            template: template.to_owned(),
            artifact_id: captured,
            vcpus: size.vcpus(),
            mem_mib: size.mem_mib(),
            built_at_ms: core.now_ms(),
        };
        let earlier = self.startup_checkpoint(template)?;
        let text = serde_json::to_string(&startup).map_err(|error| EngineError::Record {
            what: "a startup checkpoint",
            error,
            location: snafu::location!(),
        })?;
        core.store
            .node()
            .write(WriterUse::Metadata, |txn| {
                txn.put_metadata(&key(template), &text)
            })
            .context(StoreSnafu)?;
        if let Some(earlier) = earlier.filter(|earlier| earlier.artifact_id != startup.artifact_id)
            && let Err(error) = self.release_artifact(node_tenant()?, earlier.artifact_id)
        {
            tracing::warn!(template, %error, "an earlier startup checkpoint was not released");
        }
        Ok(startup)
    }
}

#[cfg(test)]
#[path = "startup.test.rs"]
mod tests;
