//! A startup build's recorder: the order a first restore of the build's checkpoint reads its
//! memory in, which the checkpoint's memory chain carries as its prefetch list.
//!
//! - **Where.** Only a node whose remote process serves memory devices records, and only a
//!   checkpoint whose memory is one image. The build encodes the image into a seed chain in the
//!   node's publication store, whose objects the remote process reads whole.
//! - **The recorder.** One more sandbox of the checkpoint's owner, its ID derived from the build's
//!   operation and its role `build`, restores the checkpoint over the device of that chain under
//!   the build's network, playing nothing back. It is admitted as a create is; a refusal ends the
//!   record. A restored guest answers its agent before its services touched their memory, so the
//!   template's readiness check runs again first: it is the first request that goes through them,
//!   and what it reads is what the first client of each sandbox reads. Then the commands that the
//!   template names for its build run again. A check that does not pass and a command that fails
//!   end the record. From then on the node reads the device's record every [`SAMPLE`] until it
//!   settles: the record grew by at most 1/[`GROWTH`] in the last [`WINDOW`], or [`BOUND`] passed.
//!   Then the node ends the recorder.
//! - **The order.** The record's runs become the prefetch list of a chain document of their own
//!   over the seed's objects, which the publication takes as the checkpoint's sealed chain. A
//!   recording that fails costs the checkpoint its order and nothing else; the caller fails the
//!   build of a template that names commands.
//! - **The disk.** The recorder restores over the checkpoint's own disks: the ones its closure
//!   serves, with their holds above, else its local chains. Its writable disk keeps no record: a
//!   restored guest reads nothing of it, since what the build's guest read of it is in the page
//!   cache its memory holds.
//! - **The images.** Where the node maps overlay images as pmem, its VMM maps a served device as
//!   pmem, the checkpoint maps its images as pmem and the recorder's closure serves no disk, the
//!   recorder maps each image the node holds decoded from a recording device of one root backing
//!   of the images alone, which reads the decoded file. The settle counts the images' blocks with
//!   the memory's pages; the images read become one image-reads document in the publication
//!   store, which the node names under [`image_reads_key`]. A failure to record them costs the
//!   checkpoint its images' records only.

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use agentrun_artifact_format::{
    Extent, ImageReads, ImageRecord, MAX_IMAGE_READS, MAX_IMAGE_READS_IMAGES, ObjectName, PageRun,
};
use agentrun_domain::{SandboxClass, SandboxLimits};
use agentrun_guest_wire::operations::StartApplicationRequest;
use agentrun_identity::{
    ArtifactId, ChainIdentity, ExecutionGeneration, ObjectDigest, OperationId, SandboxId,
    SemanticDigest,
};
use agentrun_node_channel::records::backing::DiskReadRecord;
use agentrun_node_store::WriterUse;
use agentrun_publication::Stop;
use agentrun_publication::memory::{SeedInput, encode_seed, with_prefetch};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::{Engine, Patience};
use crate::entry::admit::NetworkBinding;
use crate::entry::create::{load_checkpoint, wait_ready};
use crate::entry::prime::{PrimeRun, StartupPrime};
use crate::entry::{CreateRequest, StartOptions, StartSource, live_row};
use crate::error::{EngineError, Result, StoreSnafu};
use crate::metrics::StartupShort;
use crate::subsystems::{RecordingImage, ServedChain, ServedClosure};

/// How often the node reads a recorder's record.
pub const SAMPLE: Duration = Duration::from_millis(250);
/// The span over which a settled record grew by at most 1/[`GROWTH`].
pub const WINDOW: Duration = Duration::from_secs(2);
/// A record that grew by at most its 1/`GROWTH` over [`WINDOW`] settled.
pub const GROWTH: u64 = 64;
/// How long after its guest made its first calls a recorder runs at most.
pub const BOUND: Duration = Duration::from_secs(30);

/// The metadata key of the chain whose prefetch list is the recorded order of `artifact`.
pub(crate) fn recorded_key(artifact: ArtifactId) -> String {
    format!("recorded-chain:{artifact}")
}

/// The metadata key of the image-reads document the startup build of `artifact` wrote.
pub(crate) fn image_reads_key(artifact: ArtifactId) -> String {
    format!("image-reads:{artifact}")
}

/// The media type an image-reads document is stored under.
pub(crate) const IMAGE_READS_MEDIA_TYPE: &str = "application/json";

/// The text the node's store keeps of an image-reads document: its object name and its size.
pub(crate) fn image_reads_text(name: &ObjectName, size: u64) -> String {
    format!("{name} {size}")
}

/// The object name and size [`image_reads_text`] wrote; none for another text.
pub(crate) fn parse_image_reads(text: &str) -> Option<(ObjectName, u64)> {
    let (name, size) = text.split_once(' ')?;
    let name = ObjectName::parse(name).ok()?;
    name.content()?;
    Some((name, size.parse().ok()?))
}

/// An image a recorder records: what the restore maps, and the identity of its chain.
#[derive(Clone, Debug)]
pub(crate) struct ImageToRecord {
    pub image: RecordingImage,
    pub chain: ChainIdentity,
}

/// The image-reads document of the records `read` of `images`, each a recorder's record of the
/// image at its place: none where no image was read.
pub(crate) fn image_reads_of(
    images: &[ImageToRecord],
    read: &[(usize, Option<DiskReadRecord>)],
) -> Option<ImageReads> {
    let records: Vec<ImageRecord> = images
        .iter()
        .filter_map(|image| {
            let (_, record) = read.iter().find(|(place, _)| *place == image.image.index)?;
            let reads: Vec<Extent> = record
                .as_ref()?
                .extents()
                .into_iter()
                .take(MAX_IMAGE_READS)
                .map(|(offset, length)| Extent { offset, length })
                .collect();
            (!reads.is_empty()).then_some(ImageRecord {
                image: image.chain,
                reads,
            })
        })
        .take(MAX_IMAGE_READS_IMAGES)
        .collect();
    (!records.is_empty()).then_some(ImageReads { images: records })
}

/// The blocks `read` holds in all: what the settle counts of the images.
fn image_blocks(read: &[(usize, Option<DiskReadRecord>)]) -> u64 {
    read.iter()
        .filter_map(|(_, record)| record.as_ref())
        .flat_map(|record| record.runs.iter().map(|[_, blocks]| *blocks))
        .sum()
}

/// What a recording read.
#[derive(Debug)]
pub(super) struct Settled {
    /// The memory's runs.
    pub(super) runs: Vec<PageRun>,
    /// Each recorded image's record at its place among the overlay's images.
    pub(super) images: Vec<(usize, Option<DiskReadRecord>)>,
    /// Whether the guest stopped reading, and not the bound the recording.
    pub(super) quiet: bool,
}

/// A record's growth, read by read: whether it settled.
#[derive(Debug, Default)]
pub(crate) struct Settling {
    /// The samples since the newest one at least [`WINDOW`] old: `(since the first, pages)`.
    samples: VecDeque<(Duration, u64)>,
}

impl Settling {
    /// Takes a read of the record, `pages` pages `at` after the first calls: whether the
    /// record settled.
    pub(crate) fn sample(&mut self, at: Duration, pages: u64) -> bool {
        self.samples.push_back((at, pages));
        while self
            .samples
            .get(1)
            .is_some_and(|(then, _)| then.saturating_add(WINDOW) <= at)
        {
            self.samples.pop_front();
        }
        if at >= BOUND {
            return true;
        }
        match self.samples.front() {
            Some((then, before)) if at.saturating_sub(*then) >= WINDOW => {
                pages.saturating_sub(*before) <= pages / GROWTH
            }
            _ => false,
        }
    }
}

/// What the recorder has its guest do before its reads settle, as the first calls of a sandbox
/// would.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FirstCalls<'a> {
    /// The template's application, whose readiness check is asked; none where it starts none.
    pub application: Option<&'a StartApplicationRequest>,
    /// The commands that the template names for its build.
    pub prime: Option<&'a StartupPrime>,
}

/// What a recording made.
#[derive(Debug)]
struct Recorded {
    chain: ChainIdentity,
    runs: usize,
    pages: u64,
    quiet: bool,
}

/// What a build's checkpoint lacks after its recording ended so; nothing on a node that records
/// none.
fn short_of(recorded: &Result<Option<Recorded>>) -> Option<StartupShort> {
    match recorded {
        Err(_) => Some(StartupShort::NoFirstReads),
        Ok(Some(recorded)) if !recorded.quiet => Some(StartupShort::FirstReadsUnsettled),
        Ok(_) => None,
    }
}

/// Offers `image`, the memory image of the startup checkpoint `artifact`, as the flat memory
/// image of its recorded chain `chain` as soon as the recording ends: the chain is encoded from
/// the image whole, so the image is linked and no byte is copied. A restore of the checkpoint
/// before its publication maps it.
pub(crate) fn offer_recorded<D: Driver + 'static>(
    core: &crate::engine::Core<D>,
    artifact: ArtifactId,
    chain: ChainIdentity,
    image: &Path,
) {
    let linked = crate::entry::flat_build::link_image(core, chain, image);
    tracing::debug!(%artifact, %chain, ?linked, "a startup checkpoint's image is offered");
}

/// Every startup checkpoint whose recording ended, by its recorded chain, with its memory image:
/// a link of the image the first build pass makes again where a stop or an unreconciled catalog
/// left it unmade.
pub(crate) fn recorded_images<D: Driver + 'static>(
    core: &crate::engine::Core<D>,
) -> Vec<(ChainIdentity, std::path::PathBuf)> {
    let rows = match core.store.node().read(|view| view.artifacts()) {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "the startups' recorded images were not read");
            return Vec::new();
        }
    };
    rows.iter()
        .filter_map(|row| {
            let text = core
                .store
                .node()
                .read(|view| view.metadata(&recorded_key(row.artifact_id)))
                .ok()??;
            let chain = ChainIdentity::parse(&text).ok()?;
            let checkpoint = crate::entry::create::checkpoint_of_row(row).ok()?;
            let directory = Path::new(&checkpoint.directory);
            let layout = core.driver.memory_image(directory).ok()??;
            Some((chain, directory.join(layout.image)))
        })
        .collect()
}

impl<D: Driver + 'static> Engine<D> {
    /// Records the order a first restore of the startup checkpoint `artifact` of the build
    /// `operation` reads its memory in, where this node records one, the recorder running under
    /// the build's `network` and making the calls `first`.
    pub(crate) fn record_startup(
        &self,
        artifact: ArtifactId,
        operation: OperationId,
        network: Option<NetworkBinding>,
        first: FirstCalls<'_>,
    ) -> Result<()> {
        let started = Instant::now();
        let recorded = self.recorded_order(artifact, operation, network, first);
        if let Some(short) = short_of(&recorded) {
            crate::METRICS.startup_builds_short_total.with(short).inc();
        }
        match recorded {
            Ok(Some(recorded)) => {
                tracing::info!(
                    %artifact,
                    chain = %recorded.chain,
                    runs = recorded.runs,
                    pages = recorded.pages,
                    quiet = recorded.quiet,
                    took_ms = started.elapsed().as_millis() as u64,
                    "a startup checkpoint's first reads are recorded"
                );
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(error) => {
                tracing::warn!(
                    %artifact,
                    %error,
                    "a startup build's recording failed: its checkpoint has no recorded order"
                );
                Err(error)
            }
        }
    }

    fn recorded_order(
        &self,
        artifact: ArtifactId,
        operation: OperationId,
        network: Option<NetworkBinding>,
        first: FirstCalls<'_>,
    ) -> Result<Option<Recorded>> {
        let core = &self.core;
        if !core.assembly.serves_remote() {
            return Ok(None);
        }
        let checkpoint = load_checkpoint(core, &artifact)?;
        let directory = Path::new(&checkpoint.directory);
        let Some(layout) =
            core.driver
                .memory_image(directory)
                .map_err(|error| EngineError::Driver {
                    operation: "read a checkpoint's memory image",
                    source: error,
                    location: snafu::location!(),
                })?
        else {
            return Ok(None);
        };
        let store = crate::entry::maintenance::publication_store(&core.settings)?;
        let regions: Vec<agentrun_artifact_format::Region> = layout
            .regions
            .iter()
            .map(|(guest_base, len)| agentrun_artifact_format::Region {
                guest_base: *guest_base,
                len: *len,
            })
            .collect();
        let producer = format!("agentrun-node {}", env!("CARGO_PKG_VERSION"));
        let seed = encode_seed(
            &store,
            &SeedInput {
                image: &directory.join(&layout.image),
                state: &directory.join(&layout.state),
                regions: &regions,
                vmm: agentrun_artifact_format::VmmIdentity {
                    backend: layout.backend,
                    snapshot_format: layout.snapshot_format,
                    cpu_template: checkpoint.cpu_template.clone(),
                },
                compression: core.settings.memory_object_compression,
                subject: artifact,
                producer: &producer,
            },
            &Stop::new(),
        )
        .map_err(|error| unavailable(format!("the seed of {artifact}: {error}")))?;
        let manifest = String::from_utf8(seed.document.bytes().to_vec())
            .map_err(|error| unavailable(format!("the seed's document: {error}")))?;
        // A checkpoint whose disks a closure serves keeps them served, with their holds above;
        // one that stands on local chains restores over them. No disk is recorded.
        let own = ServedClosure::read(directory)
            .map_err(|error| unavailable(format!("the checkpoint's served closure: {error}")))?;
        let (source, closure_artifact, grants, disks) = own
            .map(|own| (own.source, own.artifact, own.grants, own.disks))
            .unwrap_or_default();
        let closure = ServedClosure {
            source,
            artifact: closure_artifact,
            grants,
            memory: Some(ServedChain {
                manifest,
                document: ObjectDigest::from_bytes(*seed.identity().as_bytes()),
            }),
            disks,
            images: Vec::new(),
            image_reads: None,
        };
        let recorder = SandboxId::build_recorder(
            artifact.tenant(),
            operation,
            core.identity.instance(),
            core.identity.node_tag(),
        );
        // One root backing serves an execution: a recorder over a served disk maps its images
        // as the build did.
        let images = if closure.disks.is_empty() {
            self.images_to_record(directory)
        } else {
            tracing::info!(%artifact, "a startup build records no image: its recorder's closure serves a disk");
            Vec::new()
        };
        if !images.is_empty() {
            core.assembly.record_images(
                recorder,
                Some(images.iter().map(|image| image.image.clone()).collect()),
            );
        }
        core.assembly.record_over(recorder, Some(closure));
        let recorded =
            self.run_recorder(recorder, artifact, operation, &checkpoint, network, first);
        core.assembly.record_over(recorder, None);
        core.assembly.record_images(recorder, None);
        let Settled {
            runs,
            images: read,
            quiet,
        } = recorded?;
        // The images' records are kept whatever the memory's: a failure of either costs the
        // checkpoint that record only.
        if !images.is_empty() {
            self.keep_image_reads(artifact, &store, &images, &read);
        }
        if runs.is_empty() {
            return Err(unavailable("the recorder read no page".to_owned()));
        }
        let pages = runs.iter().map(|run| run.pages).sum();
        let count = runs.len();
        let chain = with_prefetch(&store, seed.identity(), runs)
            .map_err(|error| unavailable(format!("the recorded order of {artifact}: {error}")))?
            .identity();
        core.store
            .node()
            .write(WriterUse::Metadata, |txn| {
                txn.put_metadata(&recorded_key(artifact), &chain.to_string())
            })
            .context(StoreSnafu)?;
        offer_recorded(core, artifact, chain, &directory.join(&layout.image));
        Ok(Some(Recorded {
            chain,
            runs: count,
            pages,
            quiet,
        }))
    }

    /// Runs the recorder `recorder` over `checkpoint` under `network` until its guest made the
    /// calls `first` and its record settled, then ends it.
    fn run_recorder(
        &self,
        recorder: SandboxId,
        artifact: ArtifactId,
        operation: OperationId,
        checkpoint: &crate::engine::CheckpointRecord,
        network: Option<NetworkBinding>,
        first: FirstCalls<'_>,
    ) -> Result<Settled> {
        let core = &self.core;
        let lives = first.prime.map_or(Duration::ZERO, StartupPrime::bound)
            + core.settings.max_create_budget;
        let request = CreateRequest {
            sandbox_id: recorder,
            placement_operation_id: None,
            target_instance: None,
            not_after_ms: None,
            budget: core.settings.max_create_budget,
            digest: SemanticDigest::of_bytes(
                format!("startup-recorder:{artifact}:{operation}").as_bytes(),
            ),
            source: StartSource::Checkpoint {
                artifact_id: artifact,
            },
            size: Some(checkpoint.size),
            vcpus_resize: None,
            mem_resize: None,
            class: SandboxClass::LatencySensitive,
            limits: SandboxLimits::UNLIMITED,
            lifecycle: crate::entry::prepare::build_lifecycle(lives),
            labels: std::collections::BTreeMap::new(),
            metadata: std::collections::BTreeMap::new(),
            disk_mib: None,
        };
        let created = self.create_with_options(
            request,
            StartOptions {
                role: Some(agentrun_node_store::SandboxRole::Build),
                network,
                ..StartOptions::default()
            },
        );
        let settled = created.and_then(|created| {
            self.record_reads(recorder, operation, created.sandbox.generation(), first)
        });
        self.end_build(recorder, operation);
        settled
    }

    /// Has the guest of the restored `recorder` make the calls `first`, then reads its records
    /// until they settle.
    pub(super) fn record_reads(
        &self,
        recorder: SandboxId,
        operation: OperationId,
        generation: ExecutionGeneration,
        first: FirstCalls<'_>,
    ) -> Result<Settled> {
        self.ready_again(recorder, first.application)?;
        if let Some(prime) = first.prime {
            self.run_prime(recorder, operation, prime, PrimeRun::Record)?;
        }
        self.settle_record(recorder, generation)
    }

    /// Waits until `application`, that of the restored `sandbox`, passes its readiness check
    /// again; at once where the template starts none.
    fn ready_again(
        &self,
        sandbox: SandboxId,
        application: Option<&StartApplicationRequest>,
    ) -> Result<()> {
        let Some(application) = application else {
            return Ok(());
        };
        let core = &self.core;
        let entry = live_row(core, sandbox)?;
        let target = (core.live.filed(&sandbox))
            .and_then(|(backend, generation)| core.target(&entry, backend, generation))
            .ok_or_else(|| {
                EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"))
            })?;
        let attempt = core.enter_start(
            sandbox,
            entry.record.execution_id,
            core.settings.max_create_budget,
        );
        let ended = (core.live).with(&sandbox, |live| core.driver.when_ended(&live.vm));
        let waiting = match ended {
            Some(ended) => attempt.cancel_flag().or_exit(ended),
            None => attempt.cancel_flag().clone(),
        };
        let patience = Patience {
            until: attempt.deadline(),
            cancel: &waiting,
        };
        wait_ready(core, &target, application, patience)
    }

    /// The overlay images a recorder of the checkpoint in `directory` maps from recording
    /// devices: each image the checkpoint maps as pmem that the node holds decoded, with its
    /// chain document; none where the node's VMM maps no served device as pmem.
    fn images_to_record(&self, directory: &Path) -> Vec<ImageToRecord> {
        let core = &self.core;
        let facts = self.startup_image_facts();
        if !facts.pmem {
            tracing::info!(
                "a startup build records no image: this node maps its images as drives, whose reads the guest's page cache holds"
            );
            return Vec::new();
        }
        if !facts.pmem_over_served_device {
            tracing::info!(
                "a startup build records no image: this node's VMM maps no served device as pmem"
            );
            return Vec::new();
        }
        let Some(description) = crate::restore::describe(core, directory) else {
            return Vec::new();
        };
        let Some(overlay) = &description.spec().overlay else {
            return Vec::new();
        };
        if overlay.transport != agentrun_vmm_ir::OverlayTransport::Pmem {
            tracing::info!("a startup build records no image: its checkpoint maps them as drives");
            return Vec::new();
        }
        let data_dir = &core.settings.data_dir;
        let dirs = match core.settings.data_dirs.as_slice() {
            [] => std::slice::from_ref(data_dir),
            dirs => dirs,
        };
        let mut images = Vec::new();
        for (index, file) in overlay.images.iter().enumerate() {
            let named = file.path.as_path();
            // Each node decodes an image under one of its own data directories, by the same name.
            let decoded = named
                .file_name()
                .and_then(|name| {
                    dirs.iter().find_map(|dir| {
                        let path = dir.join("decoded").join(name);
                        crate::entry::image_uses::uses(&path);
                        path.is_file().then_some(path)
                    })
                })
                .unwrap_or_else(|| named.to_path_buf());
            let chain = crate::subsystems::chain_documents::decoded_assembly(&decoded)
                .and_then(|assembly| crate::subsystems::chain_documents::told(data_dir, &assembly));
            let (Some(chain), true) = (chain, decoded.is_file()) else {
                tracing::info!(image = index, path = %decoded.display(), "a startup build records no read of an image it holds no decoded chain of");
                continue;
            };
            let Ok(manifest) = String::from_utf8(chain.bytes().to_vec()) else {
                continue;
            };
            images.push(ImageToRecord {
                image: RecordingImage {
                    index,
                    manifest,
                    decoded,
                },
                chain: chain.identity(),
            });
        }
        images
    }

    /// Writes the image-reads document of what the recorder read of `images` into `store`, and
    /// names it in the node's store for the publication of `artifact`. A failure costs the
    /// checkpoint its images' records only.
    fn keep_image_reads(
        &self,
        artifact: ArtifactId,
        store: &agentrun_publication::store::PublicationStore,
        images: &[ImageToRecord],
        read: &[(usize, Option<DiskReadRecord>)],
    ) {
        let Some(document) = image_reads_of(images, read) else {
            // Each image's record as the settle read it: its runs, or none where its device kept
            // no record.
            let records: Vec<(usize, Option<usize>)> = read
                .iter()
                .map(|(index, record)| (*index, record.as_ref().map(|record| record.runs.len())))
                .collect();
            tracing::info!(%artifact, images = images.len(), ?records, "a startup build's recorder read nothing of its images: no image-reads document");
            return;
        };
        let counts: Vec<usize> = document
            .images
            .iter()
            .map(|image| image.reads.len())
            .collect();
        let kept = document
            .freeze()
            .map_err(|error| error.to_string())
            .and_then(|frozen| {
                let name = ObjectName::Content(frozen.digest());
                store
                    .write_object(&name, frozen.bytes())
                    .map_err(|error| error.to_string())?;
                let size = frozen.bytes().len() as u64;
                self.core
                    .store
                    .node()
                    .write(WriterUse::Metadata, |txn| {
                        txn.put_metadata(&image_reads_key(artifact), &image_reads_text(&name, size))
                    })
                    .map_err(|error| error.to_string())?;
                Ok((name, size))
            });
        match kept {
            Ok((name, size)) => tracing::info!(
                %artifact,
                document = %name,
                bytes = size,
                images = counts.len(),
                runs = ?counts,
                "a startup checkpoint's image reads are recorded"
            ),
            Err(reason) => tracing::warn!(
                %artifact,
                %reason,
                "a startup build's image reads are not kept: its checkpoint names none"
            ),
        }
    }

    /// Reads the records of the ready recorder `recorder`'s memory device and recording image devices
    /// until they settle together, or the bound passed.
    fn settle_record(
        &self,
        recorder: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<Settled> {
        let core = &self.core;
        let ready = Instant::now();
        let mut settling = Settling::default();
        loop {
            let record = core
                .assembly
                .memory_reads(recorder, generation)
                .map_err(|error| unavailable(format!("the recorder's read record: {error}")))?
                .ok_or_else(|| unavailable("the recorder's device keeps no record".to_owned()))?;
            // An image record that cannot be read costs the images only.
            let images = core
                .assembly
                .image_reads(recorder, generation)
                .unwrap_or_else(|error| {
                    tracing::warn!(%recorder, %error, "a recorder's image records are not read");
                    Vec::new()
                });
            let pages: u64 = record.runs.iter().map(|[_, pages]| *pages).sum();
            let at = ready.elapsed();
            if settling.sample(at, pages + image_blocks(&images)) {
                let runs = record
                    .runs
                    .iter()
                    .map(|[first_page, pages]| PageRun {
                        first_page: *first_page,
                        pages: *pages,
                    })
                    .collect();
                tracing::info!(
                    %recorder,
                    pages,
                    runs = record.runs.len(),
                    took_ms = at.as_millis() as u64,
                    bound = at >= BOUND,
                    "a recorder's reads settled"
                );
                return Ok(Settled {
                    runs,
                    images,
                    quiet: at < BOUND,
                });
            }
            core.check_alive()?;
            std::thread::sleep(SAMPLE);
        }
    }
}

fn unavailable(what: String) -> EngineError {
    EngineError::ArtifactUnavailable {
        what,
        location: snafu::location!(),
    }
}

#[cfg(test)]
#[path = "recorder.test.rs"]
mod tests;
