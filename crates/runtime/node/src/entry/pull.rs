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
//! decoded from the remote process's device of it, and pulls the template on a thread of its own,
//! one per template. Later starts map the decoded files.
//!
//! A template pushed at `head` or `hot` is held at its head where such a restore would not wait
//! for its pull: the node is told each image's chain and holds the tools files it pins, and its
//! record is kept apart from the templates held whole, so no start resolves it; nothing is
//! decoded. Its record goes once the template is pulled whole, or once no push names it.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::os::unix::fs::{FileExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use agentrun_artifact_format::DiskChainDocument;
use agentrun_identity::OperationId;
use agentrun_internal_api::models as internal;
use agentrun_launch::{Refusal, RefusalCode, RefusalSubject};
use agentrun_layer_codec::{ChainReader, ReadScratch};
use agentrun_publication::store::FileSource;
use agentrun_vmm_driver::Driver;
use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex};

use crate::engine::Engine;
use crate::entry::capture::prepare_staging;
use crate::entry::registered::{PoolPin, decoded_path};
use crate::entry::warm::WarmSpec;
use crate::entry::{CreateOutcome, CreateRequest, StartOptions, StartSource};
use crate::error::{EngineError, Result, StaleInstanceSnafu};
use crate::subsystems::{RemoteFile, ResolvedTemplate, chain_documents};

/// The wait a busy pull advises.
const BUSY_RETRY_MS: u64 = 1_000;

/// The bytes a decode reads and writes at once.
const DECODE_CHUNK: u64 = 1 << 20;

/// Distinguishes the staging directories of one process's pulls.
static PULLS: AtomicU64 = AtomicU64::new(0);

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
#[derive(Debug, Default)]
struct Flight {
    landed: Mutex<Option<std::result::Result<(), String>>>,
    woken: Condvar,
}

impl Flight {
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
    /// The templates a thread pulls in the background, by reference: a restore that maps a
    /// template's images from served devices does not wait for its pull.
    background: Mutex<AHashSet<String>>,
}

impl Pulls {
    pub(crate) fn new() -> Self {
        Pulls::default()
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

/// Decodes the chain `document` (each layer a local file in `layers`) into a sparse flat file at
/// `into`, written whole under a staged name and renamed.
pub(super) fn decode_chain(
    document: &DiskChainDocument,
    layers: &[PathBuf],
    into: &Path,
) -> Result<()> {
    let open = |what: &'static str| {
        move |error: agentrun_error::BoxError| EngineError::Subsystem {
            subsystem: "template decode",
            what,
            error,
            location: snafu::location!(),
        }
    };
    let sources = layers
        .iter()
        .map(|path| FileSource::open(path).map_err(agentrun_error::BoxError::new))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(open("open a layer"))?;
    let reader = ChainReader::open(document, sources)
        .map_err(|error| open("open a chain")(agentrun_error::BoxError::new(error)))?;
    let staged = into.with_extension(format!("{}.tmp", std::process::id()));
    let io = |what: &'static str, path: &Path| {
        let path = path.to_path_buf();
        move |error: std::io::Error| EngineError::Io {
            what,
            path,
            error,
            location: snafu::location!(),
        }
    };
    let file = fs::File::create(&staged).map_err(io("stage a decoded image", &staged))?;
    file.set_len(document.virtual_size)
        .map_err(io("size a decoded image", &staged))?;
    let sector = agentrun_layer_codec::SECTOR;
    let mut scratch = ReadScratch::new();
    let mut buffer = vec![0u8; usize::try_from(DECODE_CHUNK).unwrap_or(1 << 20)];
    for mapping in reader.view() {
        if mapping.zeroed() {
            continue;
        }
        let start = mapping.offset().saturating_mul(sector);
        let end = mapping
            .end()
            .saturating_mul(sector)
            .min(document.virtual_size);
        let mut at = start;
        while at < end {
            let step = (end - at).min(DECODE_CHUNK);
            let piece = buffer
                .get_mut(..usize::try_from(step).unwrap_or(0))
                .unwrap_or_default();
            reader
                .read(at, piece, &mut scratch)
                .map_err(|error| open("read a layer")(agentrun_error::BoxError::new(error)))?;
            file.write_all_at(piece, at)
                .map_err(io("write a decoded image", &staged))?;
            at += step;
        }
    }
    drop(file);
    fs::rename(&staged, into).map_err(io("place a decoded image", into))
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
        self.create_pulling_with(request, pull, None, StartOptions::default())
    }

    /// [`Engine::create_pulling`] that binds `options` beside its request and, where `offer`
    /// names a ready offer of the placement actor, redeems it.
    pub fn create_pulling_with(
        &self,
        request: CreateRequest,
        pull: TemplatePull,
        offer: Option<OperationId>,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        self.create_pulling_as(request, pull, None, offer, options)
    }

    /// [`Engine::create_pulling_with`] that builds warm stock where `warm` names its key.
    pub(crate) fn create_pulling_as(
        &self,
        mut request: CreateRequest,
        pull: TemplatePull,
        warm: Option<&WarmSpec>,
        offer: Option<OperationId>,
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
            return self.create_with(&request, warm, offer, &options);
        }
        if let Some(origin) = &core.settings.durable_origin
            && *origin != pull.origin
        {
            return Err(EngineError::refused(
                Refusal::new(
                    RefusalCode::NodeInfeasible,
                    "the template is published to another origin than the node's",
                )
                .with_subject(RefusalSubject::Origin(pull.origin.clone())),
            ));
        }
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
        let deadline = received + request.budget;
        self.pull_template(&pull, deadline)?;
        request.budget = request.budget.saturating_sub(received.elapsed());
        if request.budget.is_zero() {
            return Err(EngineError::BudgetExhausted {
                what: "the template's pull spent the attempt's budget".to_owned(),
                location: snafu::location!(),
            });
        }
        self.create_with(&request, warm, offer, &options)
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
        let pins = crate::entry::registered::pinned_files(template)?;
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
                )
            };
            crate::entry::pushed_tools::fetch_once(&path, deadline, &held, &fetch)?;
        }
        Ok(())
    }

    /// Pulls the registered template a restore of one of its checkpoints lays out over (its
    /// images and the tools image it pins), or joins its pull in flight, within `budget`: a
    /// checkpoint names the template's files where the node that captured it held them, and a
    /// restore runs only over files this node holds. A held template starts no pull.
    pub fn pull_for_restore(&self, pull: &TemplatePull, budget: std::time::Duration) -> Result<()> {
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
        if let Some(origin) = &core.settings.durable_origin
            && *origin != pull.origin
        {
            return Err(EngineError::refused(
                Refusal::new(
                    RefusalCode::NodeInfeasible,
                    "the template is published to another origin than the node's",
                )
                .with_subject(RefusalSubject::Origin(pull.origin.clone())),
            ));
        }
        if core.gate.in_inventory() {
            return Err(EngineError::recovering("its inventory"));
        }
        self.pull_template(pull, deadline)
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
        )?;
        // The node is told each image's chain, whose layers the origin holds: a capture over an
        // image references them, as it does once the pull decodes it.
        for document in &pull.images {
            chain_documents::record_or_warn(&core.settings.data_dir, document);
        }
        served.images = images;
        Ok(true)
    }

    /// The images of the registered template of `pull` as a restore maps them from the remote
    /// process's devices: none where it would wait for the pull instead, as
    /// [`Engine::serve_images_for_restore`] says (the start's allowed roots aside).
    fn served_images_of(&self, pull: &TemplatePull) -> Option<Vec<crate::subsystems::ServedImage>> {
        let core = &self.core;
        if pull.images.is_empty()
            || !core.assembly.serves_remote()
            || (core.settings.lower_dax && !core.settings.served_pmem_images)
        {
            return None;
        }
        if let Some(origin) = &core.settings.durable_origin
            && *origin != pull.origin
        {
            return None;
        }
        pull.images
            .iter()
            .map(|document| served_image(document, &pull.copies))
            .collect()
    }

    /// Holds the registered template of `pull` at its head, within `budget`, where a restore of
    /// its checkpoints maps its images from the remote process's devices: the tools files it
    /// pins, the chain of its disk and of each image told to the node, and its record held
    /// apart from the templates the node holds whole, naming what the head jobs of its root
    /// read (by `source`, the template's manifest digest, under the copies its push names).
    /// Nothing is decoded: a restore maps the images from the devices that serve them and pulls
    /// the template in the background, and a boot pulls it whole. Answers true where the node
    /// holds the template whole already; false, holding nothing, where a restore would wait for
    /// the pull instead ([`Engine::serve_images_for_restore`]).
    pub fn hold_template_head(
        &self,
        pull: &TemplatePull,
        source: &str,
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
        let disk = match &pull.disk {
            TemplateDisk::Chain { document } => Some(document),
            TemplateDisk::Holes | TemplateDisk::Image(_) => None,
        };
        let mut images = Vec::with_capacity(pull.images.len() + 1);
        for document in disk.into_iter().chain(&pull.images) {
            let assembly = chain_documents::record(&core.settings.data_dir, document)?;
            images.push(chain_documents::assembly_text(&assembly));
        }
        hold_pool(
            core.remote.as_ref(),
            &core.settings.data_dir,
            &pull.origin,
            &pull.pool,
            deadline_ms,
        )?;
        core.assembly
            .install_template_head(
                &pull.template,
                crate::subsystems::TemplateHead {
                    source: source.to_owned(),
                    images,
                    copies: pull.copies.clone(),
                },
            )
            .map_err(|error| {
                fault(
                    &pull.origin,
                    format!("the template's head is not held: {error}"),
                )
            })?;
        Ok(true)
    }

    /// Whether the node holds the template `reference` at its head, or whole.
    pub fn holds_template_head(&self, reference: &str) -> bool {
        self.core.assembly.holds_template_head(reference) || self.holds_template(reference)
    }

    /// Lets go of the head records of the templates `kept` does not keep; answers how many went.
    pub fn let_go_template_heads(&self, kept: &dyn Fn(&str) -> bool) -> usize {
        let assembly = &self.core.assembly;
        let mut gone = 0;
        for head in assembly.template_heads() {
            let reference = &head.template.reference;
            if kept(reference) {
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

    /// Pulls the template of `pull` on a thread of its own within `budget`, where no thread
    /// pulls it in the background already: a restore that maps the template's images from served
    /// devices does not wait for it, and later starts map its decoded files. A pull a start
    /// leads is joined; one that fails is logged, and the template's next start pulls it.
    pub fn pull_in_background(&self, pull: TemplatePull, budget: std::time::Duration) {
        let template = pull.template.reference.clone();
        if !self.core.pulls.background.lock().insert(template.clone()) {
            return;
        }
        let engine = self.clone();
        let named = template.clone();
        let spawned = std::thread::Builder::new()
            .name("template-pull".into())
            .spawn(move || {
                let started = Instant::now();
                match engine.pull_for_restore(&pull, budget) {
                    Ok(()) => tracing::info!(
                        template = %named,
                        took_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                        "a template a restore maps from served devices is pulled in the background"
                    ),
                    Err(error) => tracing::warn!(
                        template = %named,
                        %error,
                        "a template a restore maps from served devices was not pulled: its next start pulls it"
                    ),
                }
                engine.core.pulls.background.lock().remove(&named);
            });
        if let Err(error) = spawned {
            self.core.pulls.background.lock().remove(&template);
            tracing::warn!(%template, %error, "no thread pulls a template in the background");
        }
    }

    /// Pulls the template, or joins its pull in flight, until `deadline`.
    fn pull_template(&self, pull: &TemplatePull, deadline: Instant) -> Result<()> {
        let core = &self.core;
        let reference = &pull.template.reference;
        let origin = &pull.origin;
        let joined = {
            let mut flights = core.pulls.flights.lock();
            match flights.get(reference) {
                Some(flight) => Joined::Follow(Arc::clone(flight)),
                None => {
                    let mut places = core.pulls.places.lock();
                    let taken = places.entry(origin.clone()).or_insert(0);
                    if *taken >= core.settings.template_pulls.max(1) {
                        return Err(busy(origin, "every pull place of the origin is taken"));
                    }
                    *taken += 1;
                    let flight = Arc::new(Flight::default());
                    flights.insert(reference.clone(), Arc::clone(&flight));
                    Joined::Lead(flight)
                }
            }
        };
        match joined {
            Joined::Follow(flight) => match flight.wait(deadline) {
                Some(Ok(())) => Ok(()),
                Some(Err(reason)) => Err(fault(origin, reason)),
                None => Err(busy(
                    origin,
                    "another start's pull did not land by the deadline",
                )),
            },
            Joined::Lead(flight) => {
                let pulled = self.fetch_template(pull, deadline);
                // Before it lands: a start that comes after a failed pull pulls again.
                core.pulls.flights.lock().remove(reference);
                flight.land(pulled.as_ref().map(drop).map_err(ToString::to_string));
                if let Some(taken) = core.pulls.places.lock().get_mut(origin) {
                    *taken = taken.saturating_sub(1);
                }
                pulled
            }
        }
    }

    /// Fetches the template's disk and holds the template.
    fn fetch_template(&self, pull: &TemplatePull, deadline: Instant) -> Result<()> {
        let core = &self.core;
        let left = deadline.saturating_duration_since(Instant::now());
        let deadline_ms = u64::try_from(core.now_ms())
            .unwrap_or(0)
            .saturating_add(u64::try_from(left.as_millis()).unwrap_or(u64::MAX));
        let base = hold_files(
            core.remote.as_ref(),
            &core.settings.data_dir,
            &PulledFiles {
                origin: &pull.origin,
                disk: &pull.disk,
                images: &pull.images,
                pool: &pull.pool,
                copies: &pull.copies,
            },
            deadline_ms,
        )?;
        if Instant::now() >= deadline {
            return Err(EngineError::BudgetExhausted {
                what: "the template's pull did not land by the attempt's deadline".to_owned(),
                location: snafu::location!(),
            });
        }
        core.assembly
            .install_pulled(&pull.template, base.as_deref())
            .map_err(|error| {
                fault(
                    &pull.origin,
                    format!("the pulled template is not held: {error}"),
                )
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
}

/// Holds `files` under `data`, fetched through `remote` before `deadline_ms`: the disk and each
/// image decoded into the decoded store, each pinned file in the tools pool. A file held already
/// is not fetched again. Answers the disk's decoded image, where it has one.
fn hold_files(
    remote: &dyn crate::subsystems::RemoteStore,
    data: &Path,
    files: &PulledFiles<'_>,
    deadline_ms: u64,
) -> Result<Option<PathBuf>> {
    let origin = files.origin;
    let staging = data.join("decoded").join(format!(
        ".pull.{}.{}.tmp",
        std::process::id(),
        PULLS.fetch_add(1, Ordering::Relaxed)
    ));
    prepare_staging(&staging)?;
    let fetch = |fetched: &[RemoteFile]| {
        remote
            .fetch(fetched, &staging, deadline_ms, None)
            .map_err(|error| fault(origin, format!("the template's objects: {error}")))
    };
    let pulled = (|| -> Result<Option<PathBuf>> {
        match files.disk {
            TemplateDisk::Holes => Ok(None),
            TemplateDisk::Image(image) => {
                let path = super::remote::decoded_image(data, &image.digest);
                if fs::metadata(&path).is_ok_and(|meta| meta.len() == image.size) {
                    return Ok(Some(path));
                }
                let mut file = image.clone();
                file.name = "image".to_owned();
                fetch(std::slice::from_ref(&file))?;
                place_decoded(&staging.join("image"), &path)?;
                Ok(Some(path))
            }
            TemplateDisk::Chain { document } => {
                decode_fetched(document, files.copies, data, &staging, "root", &fetch).map(Some)
            }
        }
    })();
    // Each image the VM names, then each pinned file of the tools pool.
    let pulled = pulled.and_then(|base| {
        for (index, document) in files.images.iter().enumerate() {
            decode_fetched(
                document,
                files.copies,
                data,
                &staging,
                &format!("image-{index}"),
                &fetch,
            )?;
        }
        for (index, pin) in files.pool.iter().enumerate() {
            pool_file(pin, data, &staging, index, &fetch)
                .map_err(|error| fault(origin, error.to_string()))?;
        }
        Ok(base)
    });
    let _ = fs::remove_dir_all(&staging);
    pulled
}

/// Holds what a start of the registered template `root` names fetches, as its pull would: the
/// root and each image decoded into the decoded store under `data_dir`, the pinned tools image
/// and kernel in the tools pool, fetched through `remote` before `deadline_unix_ms`. A start of
/// the template then fetches nothing; that start installs the template. A file held already is
/// not fetched again.
pub fn hold_registered_files(
    remote: &dyn crate::subsystems::RemoteStore,
    data_dir: &Path,
    root: &crate::entry::RegisteredRoot,
    deadline_unix_ms: u64,
) -> Result<()> {
    let template = &root.template;
    let pool: Vec<PoolPin> = template
        .tools
        .iter()
        .map(|tools| tools.file.clone())
        .chain(template.kernel.iter().cloned())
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
        },
        deadline_unix_ms,
    )
    .map(drop)
}

/// The image whose chain document is `document`, served by its layers' copies in `copies`;
/// none where the chain does not decode or a layer has no known copy.
fn served_image(
    document: &[u8],
    copies: &BTreeMap<String, String>,
) -> Option<crate::subsystems::ServedImage> {
    let manifest = String::from_utf8(document.to_vec()).ok()?;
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
/// `remote` before `deadline_ms`; a file held already is not fetched again.
pub(crate) fn hold_pool(
    remote: &dyn crate::subsystems::RemoteStore,
    data: &Path,
    origin: &str,
    pool: &[PoolPin],
    deadline_ms: u64,
) -> Result<()> {
    if pool
        .iter()
        .all(|pin| fs::metadata(pin.path(data)).is_ok_and(|meta| meta.len() == pin.size))
    {
        return Ok(());
    }
    let staging = data.join("decoded").join(format!(
        ".pool.{}.{}.tmp",
        std::process::id(),
        PULLS.fetch_add(1, Ordering::Relaxed)
    ));
    prepare_staging(&staging)?;
    let fetch = |fetched: &[RemoteFile]| {
        remote
            .fetch(fetched, &staging, deadline_ms, None)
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

/// Decodes the chain `document` into the decoded store where it does not hold it, fetching its
/// layers into `staging` (named after `label`) through `fetch`; answers the decoded image. The
/// node records the chain it was told, whose layers the origin holds: a capture over the image
/// references them.
fn decode_fetched(
    document: &[u8],
    copies: &BTreeMap<String, String>,
    data: &Path,
    staging: &Path,
    label: &str,
    fetch: &dyn Fn(&[RemoteFile]) -> Result<u64>,
) -> Result<PathBuf> {
    let bytes = document;
    let document = DiskChainDocument::decode(document)
        .map(|frozen| frozen.into_parts().0)
        .map_err(|error| EngineError::ArtifactUnavailable {
            what: format!("the template's chain does not decode: {error}"),
            location: snafu::location!(),
        })?;
    chain_documents::record_or_warn(data, bytes);
    let path = decoded_path(data, &document);
    if fs::metadata(&path).is_ok_and(|meta| meta.len() == document.virtual_size) {
        return Ok(path);
    }
    let files: Vec<RemoteFile> = document
        .lowers
        .iter()
        .enumerate()
        .map(|(index, layer)| RemoteFile {
            digest: key_of(&layer.name.to_string(), copies),
            size: layer.encoded_size,
            name: format!("{label}-layer-{index}"),
        })
        .collect();
    fetch(&files)?;
    let layers: Vec<PathBuf> = files.iter().map(|file| staging.join(&file.name)).collect();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|error| EngineError::Io {
            what: "create the decoded store",
            path: dir.to_path_buf(),
            error,
            location: snafu::location!(),
        })?;
    }
    decode_chain(&document, &layers, &path)?;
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

/// Places a fetched image in the decoded store.
fn place_decoded(from: &Path, to: &Path) -> Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir).map_err(|error| EngineError::Io {
            what: "create the decoded store",
            path: dir.to_path_buf(),
            error,
            location: snafu::location!(),
        })?;
    }
    fs::rename(from, to).map_err(|error| EngineError::Io {
        what: "place a fetched image",
        path: to.to_path_buf(),
        error,
        location: snafu::location!(),
    })
}

#[cfg(test)]
#[path = "pull.test.rs"]
mod tests;
