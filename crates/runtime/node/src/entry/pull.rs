//! A placed create of a registered template the node does not hold: the node pulls the template
//! through the remote process (its disk an image object, or a chain decoded into the decoded
//! store), holds it, then boots it.
//!
//! The pull gives up at the attempt's deadline. A node pulls at most `template_pulls` (8)
//! templates at once from one origin, and never waits for a place: every place taken answers
//! `node_busy`, retry after 1 s. A start that finds the template's pull in flight joins it, and
//! a pull that did not land by its deadline answers `node_busy` too. An origin that is not the
//! node's own answers `node_infeasible` before any place is taken; an object that cannot be
//! fetched answers `node_fault`. A held template starts no pull.
//!
//! A restore of a checkpoint over a registered template the node does not hold need not wait for
//! the template's pull: where the node serves remote roots and its VMM can map each image as the
//! checkpoint does, the node holds the template's tools image, maps each image it does not hold
//! decoded from the remote process's device of it, and leaves the template to the hydration loop,
//! which pulls it once, behind what running guests and starts read
//! ([`Engine::pull_in_background`]). Later starts map the decoded files. A boot that comes while
//! such a pull runs joins it, and the pull goes on as the boot's own would.
//!
//! A boot need not wait either, where the template's disk is a chain or holes: the node holds the
//! template *at its head* and the guest's writer stands on the device that serves the disk's chain
//! ([`Engine::hold_for_boot`]). The pull goes on behind it, and later boots stand on the decoded
//! file. A boot that needs the files waits for the pull: one that builds warm stock, and one whose
//! disks keep versions.
//!
//! Held at its head, a template has the tools files it pins, the chain of its disk and of each
//! image, and its record apart from the templates held whole; nothing is decoded. A push at `head`
//! or `hot` holds it so ahead of any start. Its record goes once the template is pulled whole, or
//! once no push names it and no pull of it is waited for.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::{DiskChainDocument, DiskLayer};
use agentrun_chains::names::temporary_name;
use agentrun_identity::ObjectDigest;
use agentrun_internal_api::models as internal;
use agentrun_launch::{Refusal, RefusalCode, RefusalSubject};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::{Condvar, Mutex};

use crate::engine::{Core, Engine};
use crate::entry::capture::prepare_staging;
use crate::entry::decoded;
use crate::entry::registered::{PoolPin, decoded_path};
use crate::entry::warm::WarmSpec;
use crate::entry::{CreateOutcome, CreateRequest, StartOptions, StartSource};
use crate::error::{EngineError, Result, StaleInstanceSnafu};
use crate::ledger::{Charge, Need};
use crate::subsystems::{
    FetchPurpose, HeadDisk, RemoteFile, ResolvedTemplate, ServedChain, ServedClosure, ServedDisk,
    chain_documents,
};

/// How long the pull behind a boot over served devices may take.
pub const BACKGROUND_PULL: Duration = Duration::from_secs(600);
/// The wait a busy pull advises.
const BUSY_RETRY_MS: u64 = 1_000;

/// A template's disk as its registration publishes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateDisk {
    /// No base: the disk is holes.
    Holes,
    /// A flat image object of the disk's size.
    Image(RemoteFile),
    /// A chain, decoded into a flat image of the decoded store.
    Chain {
        /// The chain document's bytes.
        document: Vec<u8>,
    },
}

/// A registered template the create names, as the placement resolved it: where it is published
/// and what the node holds of it once pulled.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplatePull {
    /// The origin the template is published to.
    pub origin: String,
    /// The digest of its root's manifest: what holders of its objects are found by.
    pub source: String,
    /// The template: its reference (the create's), VM, hooks and wire.
    pub template: ResolvedTemplate,
    /// Its writable disk's base.
    pub disk: TemplateDisk,
    /// The chain documents of the read-only images its VM names, each decoded into the decoded
    /// store where the store does not hold it.
    pub images: Vec<Vec<u8>>,
    /// The files of the tools pool its VM names, fetched where the pool does not hold them.
    pub pool: Vec<PoolPin>,
    /// The copy at the origin of each object its documents name, by object name; an object
    /// with none is read by its name alone.
    pub copies: BTreeMap<String, String>,
}

/// A pull in flight, which later starts of the same template join.
#[derive(Debug)]
struct Flight {
    /// Whether a start waits for it: one that joins a pull for later starts says so here.
    purpose: FetchPurpose,
    landed: Mutex<Option<std::result::Result<(), String>>>,
    woken: Condvar,
}

impl Flight {
    fn new(purpose: FetchPurpose) -> Self {
        Flight {
            purpose,
            landed: Mutex::default(),
            woken: Condvar::new(),
        }
    }

    fn land(&self, outcome: std::result::Result<(), String>) {
        *self.landed.lock() = Some(outcome);
        self.woken.notify_all();
    }

    /// The pull's outcome, or none where it did not land by `deadline`.
    fn wait(&self, deadline: Instant) -> Option<std::result::Result<(), String>> {
        let mut landed = self.landed.lock();
        while landed.is_none() {
            if self.woken.wait_until(&mut landed, deadline).timed_out() {
                break;
            }
        }
        landed.clone()
    }
}

/// The pulls in flight and the places each origin's take.
#[derive(Debug, Default)]
pub(crate) struct Pulls {
    places: Mutex<AHashMap<String, usize>>,
    flights: Mutex<AHashMap<String, Arc<Flight>>>,
}

impl Pulls {
    pub(crate) fn new() -> Self {
        Pulls::default()
    }
}

/// The end of the pull a start leads, however it ends: one that panicked lands as a failure for
/// those who joined it and gives its place back.
struct Landing<'a> {
    pulls: &'a Pulls,
    reference: &'a str,
    /// The origin whose place the pull holds.
    place: Option<&'a str>,
    flight: Arc<Flight>,
    outcome: std::result::Result<(), String>,
}

impl Drop for Landing<'_> {
    fn drop(&mut self) {
        // Before it lands: a start that comes after a failed pull pulls again.
        self.pulls.flights.lock().remove(self.reference);
        let outcome = std::mem::replace(&mut self.outcome, Ok(()));
        self.flight.land(outcome);
        if let Some(origin) = self.place
            && let Some(taken) = self.pulls.places.lock().get_mut(origin)
        {
            *taken = taken.saturating_sub(1);
        }
    }
}

/// What a start found of a template's pull.
enum Joined {
    /// It leads the pull, holding a place of the origin.
    Lead(Arc<Flight>),
    /// It joined a pull in flight.
    Follow(Arc<Flight>),
}

fn busy(origin: &str, detail: impl Into<String>) -> EngineError {
    EngineError::refused(
        Refusal::busy(detail, BUSY_RETRY_MS)
            .with_subject(RefusalSubject::Origin(origin.to_owned())),
    )
}

fn fault(origin: &str, detail: impl Into<String>) -> EngineError {
    EngineError::refused(
        Refusal::new(RefusalCode::NodeFault, detail)
            .with_subject(RefusalSubject::Origin(origin.to_owned())),
    )
}

impl<D: Driver + 'static> Engine<D> {
    /// A create of a registered template the node may not hold: the template is pulled through
    /// the remote process first, within the attempt's budget, then booted. A held template
    /// starts no pull.
    pub fn create_pulling(
        &self,
        request: CreateRequest,
        pull: TemplatePull,
    ) -> Result<CreateOutcome> {
        self.create_pulling_with(request, pull, StartOptions::default())
    }

    /// [`Engine::create_pulling`] that binds `options` beside its request.
    pub fn create_pulling_with(
        &self,
        request: CreateRequest,
        pull: TemplatePull,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        self.create_pulling_as(request, pull, None, options)
    }

    /// [`Engine::create_pulling_with`] that builds warm stock where `warm` names its key.
    pub(crate) fn create_pulling_as(
        &self,
        mut request: CreateRequest,
        pull: TemplatePull,
        warm: Option<&WarmSpec>,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        let core = &self.core;
        core.check_alive()?;
        let received = Instant::now();
        let StartSource::Template { reference } = &request.source else {
            return Err(EngineError::invalid(
                "a pull of a template names the template",
            ));
        };
        if *reference != pull.template.reference {
            return Err(EngineError::invalid(
                "the create names another template than its pull",
            ));
        }
        if let Some(target) = request.target_instance
            && target != core.identity.instance()
        {
            return StaleInstanceSnafu.fail();
        }
        if core.assembly.resolve_template(reference).is_ok() {
            self.hold_pool_of(&pull, request.budget)?;
            return self.create_with(&request, warm, &options);
        }
        self.check_origin(&pull.origin)?;
        // A pulled template's root stands on what the remote process fetched: a start that
        // allows no served root is no start of a template this node does not hold.
        if !options.roots.served {
            return Err(EngineError::refused(
                Refusal::new(
                    RefusalCode::NodeInfeasible,
                    "the allowed root realizations exclude served, which a pull needs",
                )
                .with_subject(RefusalSubject::RootRealization(options.roots.subject())),
            ));
        }
        if core.gate.in_inventory() {
            return Err(EngineError::recovering("its inventory"));
        }
        if warm.is_none() && self.hold_for_boot(&pull, &options, request.budget)? {
            request.budget = request.budget.saturating_sub(received.elapsed());
            return self.create_with(&request, warm, &options);
        }
        let deadline = received + request.budget;
        self.pull_template(&pull, deadline, FetchPurpose::start_waits(), true)?;
        request.budget = request.budget.saturating_sub(received.elapsed());
        if request.budget.is_zero() {
            return Err(EngineError::BudgetExhausted {
                what: "the template's pull spent the attempt's budget".to_owned(),
                location: snafu::location!(),
            });
        }
        self.create_with(&request, warm, &options)
    }

    /// Holds the tools files the held template of `pull` pins, within `budget`. The pool lets a
    /// file go once no push, no pushed template and no sandbox keeps it, while the node still
    /// holds a template that pins it: a start of that template finds each file with one stat,
    /// and fetches the one that left before its VMM is given a path that is gone.
    fn hold_pool_of(&self, pull: &TemplatePull, budget: std::time::Duration) -> Result<()> {
        self.hold_pins(&pull.origin, &pull.pool, budget)
    }

    /// Holds the tools files a boot of the held registered template `template` opens, within
    /// `budget`: a boot that starts no pull calls it first, since the pool lets a file go while
    /// the node still holds a template that pins it (a retired release's, once its last sandbox
    /// ended). A file that stands costs one stat.
    pub fn hold_pinned_files(
        &self,
        template: &internal::RegisteredTemplateRef,
        budget: std::time::Duration,
    ) -> Result<()> {
        self.core.check_alive()?;
        let pins = crate::entry::registered::pinned_files(template, self.virt())?;
        self.hold_pins(&template.origin, &pins, budget)
    }

    /// Holds each file of `pins` in the tools pool, within `budget`: the starts that lack one
    /// file fetch it once.
    fn hold_pins(&self, origin: &str, pins: &[PoolPin], budget: std::time::Duration) -> Result<()> {
        let core = &self.core;
        let data = &core.settings.data_dir;
        let deadline = Instant::now() + budget;
        let deadline_ms = u64::try_from(core.now_ms())
            .unwrap_or(0)
            .saturating_add(u64::try_from(budget.as_millis()).unwrap_or(u64::MAX));
        for pin in pins {
            let path = pin.path(data);
            let held = || fs::metadata(&path).is_ok_and(|meta| meta.len() == pin.size);
            let fetch = || {
                tracing::info!(digest = %pin.digest, "a held template's tools file was let go: it is fetched again");
                hold_pool(
                    core.remote.as_ref(),
                    data,
                    origin,
                    std::slice::from_ref(pin),
                    deadline_ms,
                    &FetchPurpose::start_waits(),
                )
            };
            crate::entry::pushed_tools::fetch_once(&path, deadline, &held, &fetch)?;
        }
        Ok(())
    }

    /// Refuses a template published to another origin than the one the node reads.
    pub fn check_origin(&self, origin: &str) -> Result<()> {
        match &self.core.settings.durable_origin {
            Some(durable) if durable != origin => Err(EngineError::refused(
                Refusal::new(
                    RefusalCode::NodeInfeasible,
                    "the template is published to another origin than the node's",
                )
                .with_subject(RefusalSubject::Origin(origin.to_owned())),
            )),
            _ => Ok(()),
        }
    }

    /// Pulls the registered template a restore of one of its checkpoints lays out over (its
    /// images and the tools image it pins), or joins its pull in flight, within `budget`: a
    /// checkpoint names the template's files where the node that captured it held them, and a
    /// restore runs only over files this node holds. A held template starts no pull.
    pub fn pull_for_restore(&self, pull: &TemplatePull, budget: std::time::Duration) -> Result<()> {
        self.pull_as(pull, budget, FetchPurpose::start_waits(), true)
    }

    /// [`Engine::pull_for_restore`] of a template that only later starts need, as a pushed one
    /// is: its fetches wait with the fills of disks until a start joins it.
    pub fn pull_for_later_starts(
        &self,
        pull: &TemplatePull,
        budget: std::time::Duration,
    ) -> Result<()> {
        self.pull_as(pull, budget, FetchPurpose::later_starts(), true)
    }

    /// The hydration loop's pull of a template that a restore left to it. It takes no pull place
    /// of the origin, which a boot would then find taken: the loop bounds its fills.
    pub(crate) fn pull_wanted(
        &self,
        pull: &TemplatePull,
        budget: std::time::Duration,
    ) -> Result<()> {
        self.pull_as(pull, budget, FetchPurpose::later_starts(), false)
    }

    fn pull_as(
        &self,
        pull: &TemplatePull,
        budget: std::time::Duration,
        purpose: FetchPurpose,
        placed: bool,
    ) -> Result<()> {
        let core = &self.core;
        core.check_alive()?;
        let deadline = Instant::now() + budget;
        if core
            .assembly
            .resolve_template(&pull.template.reference)
            .is_ok()
        {
            return self.hold_pool_of(pull, budget);
        }
        self.check_origin(&pull.origin)?;
        if core.gate.in_inventory() {
            return Err(EngineError::recovering("its inventory"));
        }
        self.pull_template(pull, deadline, purpose, placed)
    }

    /// Readies a restore of a checkpoint over the registered template of `pull`, which the node
    /// does not hold, to map the template's images from the remote process's devices of them,
    /// within `budget`: holds the tools files the template pins, and names each image's chain
    /// and the copies its layers are read by in the closure `served`, so the restore maps each
    /// image it does not hold decoded from the device that serves it. The caller pulls the
    /// template in the background; later starts map its decoded files. Answers false, holding
    /// nothing, where the restore waits for the pull instead: the node serves no roots, the start
    /// allows no served root, the closure is served by no backing, the node maps its images as
    /// pmem and its VMM maps no served device as pmem, or an image's chain does not decode or
    /// names a layer of no known copy.
    pub fn serve_images_for_restore(
        &self,
        pull: &TemplatePull,
        served: Option<&mut crate::subsystems::ServedClosure>,
        options: &StartOptions,
        budget: std::time::Duration,
    ) -> Result<bool> {
        let core = &self.core;
        core.check_alive()?;
        let Some(served) = served else {
            return Ok(false);
        };
        if core
            .assembly
            .resolve_template(&pull.template.reference)
            .is_ok()
        {
            return Ok(false);
        }
        if !options.roots.served {
            return Ok(false);
        }
        let Some(images) = self.served_images_of(pull) else {
            return Ok(false);
        };
        if core.gate.in_inventory() {
            return Err(EngineError::recovering("its inventory"));
        }
        let deadline_ms = u64::try_from(core.now_ms())
            .unwrap_or(0)
            .saturating_add(u64::try_from(budget.as_millis()).unwrap_or(u64::MAX));
        hold_pool(
            core.remote.as_ref(),
            &core.settings.data_dir,
            &pull.origin,
            &pull.pool,
            deadline_ms,
            &FetchPurpose::start_waits(),
        )?;
        // The node is told each image's chain, whose layers the origin holds: a capture over an
        // image references them, as it does once the pull decodes it.
        for document in &pull.images {
            chain_documents::tell_or_warn(&core.settings.data_dir, document, held_at(pull));
        }
        served.images = images;
        Ok(true)
    }

    /// The images of the registered template of `pull` as a restore maps them from the remote
    /// process's devices: none where it would wait for the pull instead, as
    /// [`Engine::serve_images_for_restore`] says (the start's allowed roots aside).
    fn served_images_of(&self, pull: &TemplatePull) -> Option<Vec<crate::subsystems::ServedImage>> {
        let core = &self.core;
        let chained = matches!(pull.disk, TemplateDisk::Chain { .. });
        if (pull.images.is_empty() && !chained)
            || !core.assembly.offers_remote()
            || (core.settings.lower_dax && !core.settings.served_pmem_images)
        {
            return None;
        }
        self.check_origin(&pull.origin).ok()?;
        pull.images
            .iter()
            .map(|document| served_image(document, Some(&pull.copies)))
            .collect()
    }

    /// Holds the registered template of `pull` at its head, within `budget`, where a restore of
    /// its checkpoints maps its images from the remote process's devices: the tools files it
    /// pins, the chain of its disk and of each image told to the node, and its record held
    /// apart from the templates the node holds whole, naming what the head jobs of its root
    /// read (by `source`, the template's manifest digest, under the copies its push names).
    /// Nothing is decoded: a start maps the images from the devices that serve them and pulls
    /// the template in the background. Answers true where the node holds the template whole
    /// already; false, holding nothing, where a restore would wait for the pull instead
    /// ([`Engine::serve_images_for_restore`]).
    pub fn hold_template_head(
        &self,
        pull: &TemplatePull,
        budget: std::time::Duration,
    ) -> Result<bool> {
        let core = &self.core;
        core.check_alive()?;
        if core
            .assembly
            .resolve_template(&pull.template.reference)
            .is_ok()
        {
            return Ok(true);
        }
        if self.served_images_of(pull).is_none() {
            return Ok(false);
        }
        if core.gate.in_inventory() {
            return Err(EngineError::recovering("its inventory"));
        }
        let deadline_ms = u64::try_from(core.now_ms())
            .unwrap_or(0)
            .saturating_add(u64::try_from(budget.as_millis()).unwrap_or(u64::MAX));
        // The chains first: a startup checkpoint's lay-out finds its image records' chains.
        // The disk's chain leads them, as it leads the root: untold, the root's own image
        // would have no head for a job to fill, and the template would never state its head.
        let head = told_chains(&core.settings.data_dir, pull)?;
        hold_pool(
            core.remote.as_ref(),
            &core.settings.data_dir,
            &pull.origin,
            &pull.pool,
            deadline_ms,
            &FetchPurpose::later_starts(),
        )?;
        core.assembly
            .install_template_head(&pull.template, head)
            .map_err(|error| {
                fault(
                    &pull.origin,
                    format!("the template's head is not held: {error}"),
                )
            })?;
        Ok(true)
    }

    /// Makes the template of `pull` ready for a boot with `options` that stands on served devices,
    /// within `budget`: holds it at its head, and wants it whole behind the boot. Answers false,
    /// holding nothing, where the boot waits for the pull instead: it allows no served root, a disk
    /// of it keeps versions, the template's disk is a flat image, or a restore would wait too
    /// ([`Engine::serve_images_for_restore`]).
    pub fn hold_for_boot(
        &self,
        pull: &TemplatePull,
        options: &StartOptions,
        budget: std::time::Duration,
    ) -> Result<bool> {
        if !options.stands_on_devices() || matches!(pull.disk, TemplateDisk::Image(_)) {
            return Ok(false);
        }
        // One of a burst finds the head that another holds; the pool may have let a file go.
        if self
            .core
            .served_template(&pull.template.reference)
            .is_some()
        {
            self.hold_pool_of(pull, budget)?;
        } else if !self.hold_template_head(pull, budget)? {
            return Ok(false);
        }
        if !self.holds_template(&pull.template.reference) {
            self.pull_in_background(pull.clone(), BACKGROUND_PULL);
        }
        Ok(true)
    }

    /// Whether this node boots the template `reference` with `options` now: it holds it whole, or
    /// at its head with the devices that serve it.
    pub fn boots_template(&self, reference: &str, options: &StartOptions) -> bool {
        self.holds_template(reference)
            || options.stands_on_devices() && self.core.served_template(reference).is_some()
    }

    /// Whether the node holds the template `reference` at its head, or whole.
    pub fn holds_template_head(&self, reference: &str) -> bool {
        self.core.assembly.holds_template_head(reference) || self.holds_template(reference)
    }

    /// Lets go of the head records of the templates `kept` does not keep, but for those that the
    /// hydration loop is about to pull whole; answers how many went.
    pub fn let_go_template_heads(&self, kept: &dyn Fn(&str) -> bool) -> usize {
        let assembly = &self.core.assembly;
        let mut gone = 0;
        for head in assembly.template_heads() {
            let reference = &head.template.reference;
            if kept(reference) || self.core.hydration.wants_template(reference) {
                continue;
            }
            match assembly.let_go_template_head(reference) {
                Ok(true) => {
                    gone += 1;
                    tracing::info!(template = %reference, "a template no longer pushed is no longer held at its head");
                }
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(template = %reference, %error, "a template's head record was not let go");
                }
            }
        }
        gone
    }

    /// Leaves the template of `pull` to the hydration loop: a restore that maps the template's
    /// images from served devices does not wait for its pull, and only later starts map its
    /// decoded files. The loop pulls it within `budget`, `hydration.disk_delay_secs` after the
    /// first restore that asked: until then the starts of a burst read what they need alone. A
    /// template asked for again before that is pulled once.
    pub fn pull_in_background(&self, pull: TemplatePull, budget: std::time::Duration) {
        self.core.hydration.want_template(pull, budget);
    }

    /// Pulls the template for `purpose`, or joins its pull in flight, until `deadline`. A pull
    /// that is `placed` takes one of the origin's places.
    fn pull_template(
        &self,
        pull: &TemplatePull,
        deadline: Instant,
        purpose: FetchPurpose,
        placed: bool,
    ) -> Result<()> {
        let core = &self.core;
        let reference = &pull.template.reference;
        let origin = &pull.origin;
        let joined = {
            let mut flights = core.pulls.flights.lock();
            match flights.get(reference) {
                Some(flight) => Joined::Follow(Arc::clone(flight)),
                None => {
                    if placed {
                        let mut places = core.pulls.places.lock();
                        let taken = places.entry(origin.clone()).or_insert(0);
                        if *taken >= core.settings.template_pulls.max(1) {
                            return Err(busy(origin, "every pull place of the origin is taken"));
                        }
                        *taken += 1;
                    }
                    let flight = Arc::new(Flight::new(purpose.clone()));
                    flights.insert(reference.clone(), Arc::clone(&flight));
                    Joined::Lead(flight)
                }
            }
        };
        match joined {
            Joined::Follow(flight) => {
                if purpose.is_waited() {
                    flight.purpose.start_waits_now();
                }
                match flight.wait(deadline) {
                    Some(Ok(())) => Ok(()),
                    Some(Err(reason)) => Err(fault(origin, reason)),
                    None => Err(busy(
                        origin,
                        "another start's pull did not land by the deadline",
                    )),
                }
            }
            Joined::Lead(flight) => {
                let mut landing = Landing {
                    pulls: &core.pulls,
                    reference,
                    place: placed.then_some(origin.as_str()),
                    flight,
                    outcome: Err("the pull ended without an outcome".to_owned()),
                };
                let pulled = self.fetch_template(pull, deadline, &purpose);
                landing.outcome = pulled.as_ref().map(drop).map_err(ToString::to_string);
                pulled
            }
        }
    }

    /// Fetches the template's disk and holds the template.
    fn fetch_template(
        &self,
        pull: &TemplatePull,
        deadline: Instant,
        purpose: &FetchPurpose,
    ) -> Result<()> {
        let core = &self.core;
        let left = deadline.saturating_duration_since(Instant::now());
        let deadline_ms = u64::try_from(core.now_ms())
            .unwrap_or(0)
            .saturating_add(u64::try_from(left.as_millis()).unwrap_or(u64::MAX));
        let room =
            |dir: &Path, need: &Need| core.room_to_bring(dir, need, purpose.is_waited(), deadline);
        let (key, home) = self.home_of_pulled(pull)?;
        let held = hold_files(
            core.remote.as_ref(),
            &core.settings.data_dir,
            &PulledFiles {
                origin: &pull.origin,
                disk: &pull.disk,
                images: &pull.images,
                pool: &pull.pool,
                copies: &pull.copies,
                home: &home,
                shards: &core.settings.shard_dirs(),
                purpose,
                room: Some(&room),
            },
            deadline_ms,
            deadline,
        );
        core.homes.decoded(&key);
        let held = held?;
        if Instant::now() >= deadline {
            return Err(EngineError::BudgetExhausted {
                what: "the template's pull did not land by the attempt's deadline".to_owned(),
                location: snafu::location!(),
            });
        }
        let template = located(&pull.template, &held)?;
        let chains = told_chains(&core.settings.data_dir, pull)
            .inspect_err(|error| {
                tracing::warn!(template = %template.reference, %error, "the chains of a pulled template are not told");
            })
            .ok();
        core.assembly
            .install_pulled(&template, held.disk.as_deref(), chains)
            .map_err(|error| {
                fault(
                    &pull.origin,
                    format!("the pulled template is not held: {error}"),
                )
            })
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The data directory that the disk and the images of `pull` are decoded in, and the key that it
    /// was chosen by. A template of a base of holes goes by its first image.
    fn home_of_pulled(&self, pull: &TemplatePull) -> Result<(String, PathBuf)> {
        let core = &self.core;
        let document = match &pull.disk {
            TemplateDisk::Chain { document } => Some(document),
            TemplateDisk::Image(image) => {
                let name = super::remote::decoded_image(Path::new(""), &image.digest)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let home = core.home_of(&name, image.size);
                return Ok((name, home));
            }
            TemplateDisk::Holes => pull.images.first(),
        };
        let Some(document) = document else {
            return Ok((String::new(), core.settings.data_dir.clone()));
        };
        let document = template_chain(document)?;
        let name = chain_documents::decoded_name(document.assembly_digest().as_bytes());
        let home = core.home_of(&name, document.virtual_size);
        Ok((name, home))
    }
}

/// The files of a template as the node holds them.
#[derive(Debug, Default)]
struct HeldFiles {
    /// The disk's decoded image, where it has one.
    disk: Option<PathBuf>,
    /// The decoded overlay images, in the order the template names them.
    images: Vec<PathBuf>,
}

/// `template` over the files `held`: its VM was described before they had a place.
fn located(template: &ResolvedTemplate, held: &HeldFiles) -> Result<ResolvedTemplate> {
    let host_path = |path: &Path| {
        agentrun_vmm_ir::HostPath::from_path(path)
            .map_err(|error| EngineError::invalid(error.to_string()))
    };
    let mut template = template.clone();
    if let (
        Some(disk),
        agentrun_vmm_ir::Root::Block {
            backing: agentrun_vmm_ir::RootBacking::LocalChain { writer, .. },
            ..
        },
    ) = (&held.disk, &mut template.spec.root)
    {
        *writer = host_path(disk)?;
    }
    let images = template.spec.overlay.iter_mut();
    for (image, path) in images
        .flat_map(|overlay| &mut overlay.images)
        .zip(&held.images)
    {
        image.path = host_path(path)?;
    }
    Ok(template)
}

/// Asks for room for what a job is about to bring into a directory, before its first byte.
type AskRoom<'a> = dyn Fn(&Path, &Need) -> Result<Charge<'a>> + 'a;

/// What bringing `layers` and decoding them takes: the objects that are not here already, and at
/// most what each layer decodes to.
pub(super) fn need_of(layers: &[DiskLayer], is_here: &dyn Fn(&DiskLayer) -> bool) -> Need {
    let sum = |sizes: &mut dyn Iterator<Item = u64>| sizes.fold(0, u64::saturating_add);
    let fetched = layers.iter().filter(|layer| !is_here(layer));
    Need {
        staging: sum(&mut fetched.map(|layer| layer.encoded_size)),
        output: sum(&mut layers.iter().map(|layer| layer.layer_size)),
        pins: Vec::new(),
    }
}

impl<D: Driver + 'static> Core<D> {
    /// Room for `need` in `dir`, for bytes that come from an origin: where a start waits for them
    /// it waits for room until `until`, and work that nobody waits for is told at once. Refused
    /// retryably, so the start finds another node rather than fill this one's disk.
    pub(super) fn room_to_bring(
        &self,
        dir: &Path,
        need: &Need,
        is_waited: bool,
        until: Instant,
    ) -> Result<Charge<'_>> {
        let charge = if is_waited {
            self.ledger.foreground(dir, need, until)
        } else {
            self.ledger.background(dir, need)
        };
        charge.map_err(|refused| {
            EngineError::refused(Refusal::busy(
                format!("what the start needs of an origin is not brought here: {refused}"),
                agentrun_domain::BUSY_RETRY_AFTER_MS,
            ))
        })
    }
}

/// The files of a template a pull holds.
struct PulledFiles<'a> {
    origin: &'a str,
    disk: &'a TemplateDisk,
    images: &'a [Vec<u8>],
    pool: &'a [PoolPin],
    copies: &'a BTreeMap<String, String>,
    /// The data directory that what is not held yet is decoded in.
    home: &'a Path,
    /// The data directories whose decoded images are held too, where they are.
    shards: &'a [PathBuf],
    purpose: &'a FetchPurpose,
    /// None where the files are made for another host's disk.
    room: Option<&'a AskRoom<'a>>,
}

impl<'a> PulledFiles<'a> {
    /// Room for `need` under `data`, until the answer drops.
    fn room(&self, data: &Path, need: &Need) -> Result<Option<Charge<'a>>> {
        self.room.map(|ask| ask(data, need)).transpose()
    }
}

/// Holds `files`, fetched through `remote` before `deadline_ms`: the disk and each image decoded
/// into the decoded store of their home, each pinned file in the tools pool of `data`. A file held
/// already is not fetched again, and one that another caller makes is waited for until `until`.
/// Answers the decoded images.
fn hold_files(
    remote: &dyn crate::subsystems::RemoteStore,
    data: &Path,
    files: &PulledFiles<'_>,
    deadline_ms: u64,
    until: Instant,
) -> Result<HeldFiles> {
    let (origin, home) = (files.origin, files.home);
    let staging = home.join("decoded").join(temporary_name("pull", "objects"));
    prepare_staging(&staging)?;
    let fetch_to = |staging: &Path, fetched: &[RemoteFile]| {
        remote
            .fetch(fetched, staging, deadline_ms, None, files.purpose)
            .map_err(|error| fault(origin, format!("the template's objects: {error}")))
    };
    let fetch = |fetched: &[RemoteFile]| fetch_to(&staging, fetched);
    let pulled = (|| -> Result<Option<PathBuf>> {
        match files.disk {
            TemplateDisk::Holes => Ok(None),
            TemplateDisk::Image(image) => {
                let path = (files.shards.iter())
                    .map(|dir| super::remote::decoded_image(dir, &image.digest))
                    .find(|path| decoded::stands(path, image.size))
                    .unwrap_or_else(|| super::remote::decoded_image(home, &image.digest));
                decoded::hold(&path, image.size, Some(until), || {
                    let need = Need {
                        output: image.size,
                        ..Need::default()
                    };
                    let _room = files.room(home, &need)?;
                    let mut file = image.clone();
                    file.name = "image".to_owned();
                    fetch(std::slice::from_ref(&file))?;
                    decoded::place(&staging.join("image"), &path, image.size)
                })?;
                Ok(Some(path))
            }
            TemplateDisk::Chain { document } => {
                decode_fetched(document, files, data, &staging, "root", &fetch, until).map(Some)
            }
        }
    })();
    // Each image the VM names, then each pinned file of the tools pool, which a rename brings from
    // a staging of its own filesystem.
    let pool_staging = data.join("decoded").join(temporary_name("pool", "objects"));
    let fetch_pool = |fetched: &[RemoteFile]| {
        prepare_staging(&pool_staging)?;
        fetch_to(&pool_staging, fetched)
    };
    let pulled = pulled.and_then(|disk| {
        let mut held = HeldFiles {
            disk,
            images: Vec::with_capacity(files.images.len()),
        };
        for (index, document) in files.images.iter().enumerate() {
            held.images.push(decode_fetched(
                document,
                files,
                data,
                &staging,
                &format!("image-{index}"),
                &fetch,
                until,
            )?);
        }
        for (index, pin) in files.pool.iter().enumerate() {
            let need = Need {
                output: pin.size,
                ..Need::default()
            };
            let is_held = fs::metadata(pin.path(data)).is_ok_and(|meta| meta.len() == pin.size);
            let _room = if is_held {
                None
            } else {
                files.room(data, &need)?
            };
            pool_file(pin, data, &pool_staging, index, &fetch_pool)
                .map_err(|error| fault(origin, error.to_string()))?;
        }
        Ok(held)
    });
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_dir_all(&pool_staging);
    pulled
}

/// Holds what a start of the registered template `root` names fetches, as its pull would: the
/// root and each image decoded into the decoded store under `data_dir`, the pinned tools image
/// and the kernel of each kind of node in the tools pool, fetched through `remote` before
/// `deadline_unix_ms`: the directory may be made on another host than the one it serves. A start
/// of the template then fetches nothing; that start installs the template. A file held already
/// is not fetched again.
pub fn hold_registered_files(
    remote: &dyn crate::subsystems::RemoteStore,
    data_dir: &Path,
    root: &crate::entry::RegisteredRoot,
    deadline_unix_ms: u64,
) -> Result<()> {
    let template = &root.template;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let left = Duration::from_millis(deadline_unix_ms).saturating_sub(now.unwrap_or_default());
    let pool: Vec<PoolPin> = template
        .tools
        .iter()
        .map(|tools| tools.file.clone())
        .chain(template.kernels.iter().map(|(_, kernel)| kernel.clone()))
        .collect();
    hold_files(
        remote,
        data_dir,
        &PulledFiles {
            origin: &template.origin,
            disk: &TemplateDisk::Chain {
                document: root.root.clone(),
            },
            images: &root.images,
            pool: &pool,
            copies: &template.copies,
            home: data_dir,
            shards: &[],
            purpose: &FetchPurpose::start_waits(),
            room: None,
        },
        deadline_unix_ms,
        Instant::now() + left,
    )
    .map(drop)
}

/// Decodes the images that the registered template `root` names, but not its root, into the
/// decoded store of the node, fetched before `until`. An image that one of the data directories
/// `shards` holds is not fetched again.
pub(super) fn hold_registered_images<D: Driver + 'static>(
    core: &Core<D>,
    shards: &[PathBuf],
    root: &crate::entry::RegisteredRoot,
    until: Instant,
) -> Result<()> {
    let data_dir = &core.settings.data_dir;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let left = until.saturating_duration_since(Instant::now());
    let deadline = now.unwrap_or_default().saturating_add(left).as_millis();
    let room = |dir: &Path, need: &Need| core.room_to_bring(dir, need, true, until);
    let files = PulledFiles {
        origin: &root.template.origin,
        disk: &TemplateDisk::Holes,
        images: &root.images,
        pool: &[],
        copies: &root.template.copies,
        home: data_dir,
        shards,
        purpose: &FetchPurpose::later_starts(),
        room: Some(&room),
    };
    let deadline = u64::try_from(deadline).unwrap_or(u64::MAX);
    hold_files(core.remote.as_ref(), data_dir, &files, deadline, until).map(drop)
}

/// What a boot of a template held at its head stands on.
#[derive(Clone, Debug)]
pub(crate) struct ServedTemplate {
    pub(crate) template: ResolvedTemplate,
    /// The chain of its disk, where it has one, and its images, as the remote process serves them.
    pub(crate) closure: ServedClosure,
}

impl<D: Driver + 'static> Core<D> {
    /// The template `reference` as the node knows it: held whole, or at its head.
    pub(crate) fn known_template(
        &self,
        reference: &str,
    ) -> std::result::Result<ResolvedTemplate, agentrun_error::BoxError> {
        self.assembly.resolve_template(reference).or_else(|error| {
            (self.assembly.template_head(reference))
                .map(|(template, _)| template)
                .ok_or(error)
        })
    }

    /// What a boot of the template `reference`, held at its head, stands on: none where the node
    /// holds no head of it, serves no devices now, or was not told a chain or a copy that the boot
    /// reads.
    pub(crate) fn served_template(&self, reference: &str) -> Option<ServedTemplate> {
        if !self.assembly.offers_remote()
            || (self.settings.lower_dax && !self.settings.served_pmem_images)
        {
            return None;
        }
        let (template, head) = self.assembly.template_head(reference)?;
        let closure = self.served_closure_of(reference, head)?;
        Some(ServedTemplate { template, closure })
    }

    /// What a boot of the template `reference`, which the node holds whole, stands on where it
    /// serves what it holds: none where it does not, where the boot needs the files all the same,
    /// or where the template's disk has no chain.
    pub(crate) fn served_held_template(
        &self,
        reference: &str,
        options: &super::StartOptions,
    ) -> Option<ServedClosure> {
        let serves = self.settings.serve_held_images
            && options.stands_on_devices()
            && self.assembly.offers_remote();
        let head = serves
            .then(|| self.assembly.template_chains(reference))
            .flatten()?;
        self.served_closure_of(reference, head)
            .filter(|closure| !closure.disks.is_empty())
    }

    /// The chains that `head` names, as the remote process serves them.
    fn served_closure_of(
        &self,
        reference: &str,
        head: crate::subsystems::TemplateHead,
    ) -> Option<ServedClosure> {
        let mut chains = Vec::with_capacity(head.images.len());
        for text in &head.images {
            let assembly = chain_documents::assembly_bytes(text)?;
            let told = chain_documents::told(&self.settings.data_dir, &assembly)?;
            let copies = (!head.here).then_some(&head.copies);
            chains.push(served_image(told.bytes(), copies)?);
        }
        let disk = match head.disk {
            HeadDisk::Image => return None,
            HeadDisk::Holes => None,
            HeadDisk::Chain if chains.is_empty() => return None,
            HeadDisk::Chain => Some(chains.remove(0)),
        };
        let mut closure = ServedClosure {
            source: head.source,
            artifact: agentrun_identity::ArtifactId::parse(reference).ok(),
            grants: Vec::new(),
            memory: None,
            disks: Vec::new(),
            images: chains,
            image_reads: None,
        };
        if let Some(disk) = disk {
            closure.grants = disk.grants;
            closure.disks.push(ServedDisk {
                // The layout names the drive, which is the VM's to say.
                drive: 0,
                chain: ServedChain {
                    document: ObjectDigest::of_bytes(disk.manifest.as_bytes()),
                    manifest: disk.manifest,
                },
            });
        }
        Some(closure)
    }
}

/// The chains of the template of `pull`, told to the node of `data_dir`: its disk's leads them, as
/// it leads the root.
fn told_chains(data_dir: &Path, pull: &TemplatePull) -> Result<crate::subsystems::TemplateHead> {
    let (kind, disk) = match &pull.disk {
        TemplateDisk::Chain { document } => (HeadDisk::Chain, Some(document)),
        TemplateDisk::Holes => (HeadDisk::Holes, None),
        TemplateDisk::Image(_) => (HeadDisk::Image, None),
    };
    let images = (disk.into_iter().chain(&pull.images))
        .map(|document| {
            let assembly = chain_documents::tell(data_dir, document, held_at(pull))?;
            Ok(chain_documents::assembly_text(&assembly))
        })
        .collect::<Result<_>>()?;
    Ok(crate::subsystems::TemplateHead {
        source: pull.source.clone(),
        disk: kind,
        images,
        copies: pull.copies.clone(),
        here: false,
    })
}

/// Where the origin of `pull` holds what the template names.
fn held_at(pull: &TemplatePull) -> chain_documents::HeldAt<'_> {
    chain_documents::HeldAt {
        origin: &pull.origin,
        copies: &pull.copies,
    }
}

/// The image whose chain document is `document`, served by its layers' copies in `copies`;
/// none where the chain does not decode or a layer has no known copy.
fn served_image(
    document: &[u8],
    copies: Option<&BTreeMap<String, String>>,
) -> Option<crate::subsystems::ServedImage> {
    let manifest = String::from_utf8(document.to_vec()).ok()?;
    let Some(copies) = copies else {
        let grants = Vec::new();
        return Some(crate::subsystems::ServedImage { manifest, grants });
    };
    let chain = DiskChainDocument::decode(document).ok()?.into_parts().0;
    let grants = chain
        .lowers
        .iter()
        .map(|layer| {
            let blob = layer.name.to_string();
            let copy = agentrun_identity::CopyId::parse(copies.get(&blob)?).ok()?;
            Some(agentrun_node_channel::records::backing::Grant { blob, copy })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(crate::subsystems::ServedImage { manifest, grants })
}

/// Holds each file of the tools pool `pool` names under `data`, fetched from `origin` through
/// `remote` before `deadline_ms` for `purpose`; a file held already is not fetched again.
pub(crate) fn hold_pool(
    remote: &dyn crate::subsystems::RemoteStore,
    data: &Path,
    origin: &str,
    pool: &[PoolPin],
    deadline_ms: u64,
    purpose: &FetchPurpose,
) -> Result<()> {
    if pool
        .iter()
        .all(|pin| fs::metadata(pin.path(data)).is_ok_and(|meta| meta.len() == pin.size))
    {
        return Ok(());
    }
    let staging = data.join("decoded").join(temporary_name("pool", "objects"));
    prepare_staging(&staging)?;
    let fetch = |fetched: &[RemoteFile]| {
        remote
            .fetch(fetched, &staging, deadline_ms, None, purpose)
            .map_err(|error| fault(origin, format!("the template's tools: {error}")))
    };
    let held = pool.iter().enumerate().try_for_each(|(index, pin)| {
        pool_file(pin, data, &staging, index, &fetch)
            .map(drop)
            .map_err(|error| fault(origin, error.to_string()))
    });
    let _ = fs::remove_dir_all(&staging);
    held
}

/// The key an object of a template is fetched by: its copy at the origin, else its name.
fn key_of(name: &str, copies: &BTreeMap<String, String>) -> String {
    match copies.get(name) {
        Some(copy) => format!("objects/{name}.{copy}"),
        None => name.to_owned(),
    }
}

/// The chain of a template's disk or image whose canonical text is `document`.
fn template_chain(document: &[u8]) -> Result<DiskChainDocument> {
    DiskChainDocument::decode(document)
        .map(|frozen| frozen.into_parts().0)
        .map_err(|error| EngineError::ArtifactUnavailable {
            what: format!("the template's chain does not decode: {error}"),
            location: snafu::location!(),
        })
}

/// Decodes the chain `document` into the decoded store of the home of `files` where no data
/// directory of theirs holds it, fetching its layers into `staging` (named after `label`) through
/// `fetch`; an image that another caller makes is waited for until `until`. Answers the decoded
/// image. The node records the chain it was told under `data`, whose layers the origin holds: a
/// capture over the image references them.
fn decode_fetched(
    document: &[u8],
    files: &PulledFiles<'_>,
    data: &Path,
    staging: &Path,
    label: &str,
    fetch: &dyn Fn(&[RemoteFile]) -> Result<u64>,
    until: Instant,
) -> Result<PathBuf> {
    let bytes = document;
    let document = template_chain(document)?;
    let held = chain_documents::HeldAt {
        origin: files.origin,
        copies: files.copies,
    };
    chain_documents::tell_or_warn(data, bytes, held);
    if let Some(path) = super::registered::held_path(files.shards, &document) {
        return Ok(path);
    }
    let path = decoded_path(files.home, &document);
    decoded::hold(&path, document.virtual_size, Some(until), || {
        let _room = files.room(files.home, &need_of(&document.lowers, &|_| false))?;
        let files: Vec<RemoteFile> = document
            .lowers
            .iter()
            .enumerate()
            .map(|(index, layer)| RemoteFile {
                digest: key_of(&layer.name.to_string(), held.copies),
                size: layer.encoded_size,
                name: format!("{label}-layer-{index}"),
                source: None,
            })
            .collect();
        fetch(&files)?;
        let layers: Vec<PathBuf> = files.iter().map(|file| staging.join(&file.name)).collect();
        decoded::decode_chain(&document, &layers, &path)
    })?;
    Ok(path)
}

/// Holds `pin` in the tools pool: a file of its size already there is the pool's; otherwise it
/// is fetched into `staging`, hashed against its digest, made read-only and placed.
fn pool_file(
    pin: &PoolPin,
    data: &Path,
    staging: &Path,
    index: usize,
    fetch: &dyn Fn(&[RemoteFile]) -> Result<u64>,
) -> Result<PathBuf> {
    let path = pin.path(data);
    if fs::metadata(&path).is_ok_and(|meta| meta.len() == pin.size) {
        return Ok(path);
    }
    let name = format!("pool-{index}");
    fetch(&[RemoteFile {
        digest: pin.key(),
        size: pin.size,
        name: name.clone(),
        source: None,
    }])?;
    let fetched = staging.join(&name);
    let io = |what: &'static str, at: &Path| {
        let at = at.to_path_buf();
        move |error: std::io::Error| EngineError::Io {
            what,
            path: at,
            error,
            location: snafu::location!(),
        }
    };
    let mut file = fs::File::open(&fetched).map_err(io("open a fetched pool file", &fetched))?;
    let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(io("hash a fetched pool file", &fetched))?;
        if read == 0 {
            break;
        }
        sha2::Digest::update(&mut hasher, buffer.get(..read).unwrap_or_default());
    }
    let digest = agentrun_identity::ObjectDigest::from_bytes(sha2::Digest::finalize(hasher).into());
    if digest != pin.digest {
        return Err(EngineError::ArtifactUnavailable {
            what: format!(
                "the pool file fetched for {} hashes to {digest}",
                pin.digest
            ),
            location: snafu::location!(),
        });
    }
    fs::set_permissions(&fetched, fs::Permissions::from_mode(0o444))
        .map_err(io("make a pool file read-only", &fetched))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(io("create the tools pool", dir))?;
    }
    fs::rename(&fetched, &path).map_err(io("place a pool file", &path))?;
    crate::entry::pushed_tools::record_copy(data, pin);
    Ok(path)
}

#[cfg(test)]
#[path = "pull.test.rs"]
mod tests;
