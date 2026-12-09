//! A startup build's recorder: the order a first restore of the build's checkpoint reads its
//! memory in, which the checkpoint's memory chain carries as its prefetch list.
//!
//! - **Where.** Only a node whose remote process serves memory devices records, and only a
//!   checkpoint whose memory is one image. The build encodes the image into a seed chain in the
//!   node's publication store, whose objects the remote process reads whole.
//! - **The recorder.** One more sandbox of the checkpoint's owner, its ID derived from the build's
//!   operation and its role `build`, restores the checkpoint over the device of that chain under
//!   the build's network, playing nothing back. It is admitted as a create is; a refusal ends the
//!   record. Once its
//!   restore is ready, the node reads the device's record every [`SAMPLE`] until it settles: the
//!   record grew by at most 1/[`GROWTH`] in the last [`WINDOW`], or [`BOUND`] passed. Then the
//!   node ends it.
//! - **The order.** The record's runs become the prefetch list of a chain document of their own
//!   over the seed's objects, which the publication takes as the checkpoint's sealed chain. A
//!   recording that fails costs the checkpoint its order and nothing else.
//! - **The disk.** The recorder restores over the checkpoint's own disks: the ones its closure
//!   serves, with their holds above, else its local chains. Its writable disk keeps no record: a
//!   restored guest reads nothing of it, since what the build's guest read of it is in the page
//!   cache its memory holds.

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use agentrun_artifact_format::PageRun;
use agentrun_domain::{SandboxClass, SandboxLimits};
use agentrun_identity::{
    ArtifactId, ChainIdentity, ExecutionGeneration, ObjectDigest, OperationId, SandboxId,
    SemanticDigest,
};
use agentrun_node_store::WriterUse;
use agentrun_publication::Stop;
use agentrun_publication::memory::{SeedInput, encode_seed, with_prefetch};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::Engine;
use crate::entry::admit::NetworkBinding;
use crate::entry::create::load_checkpoint;
use crate::entry::{CreateRequest, StartOptions, StartSource};
use crate::error::{EngineError, Result, StoreSnafu};
use crate::subsystems::{ServedChain, ServedClosure};

/// How often the node reads a recorder's record.
pub const SAMPLE: Duration = Duration::from_millis(250);
/// The span over which a settled record grew by at most 1/[`GROWTH`].
pub const WINDOW: Duration = Duration::from_secs(2);
/// A record that grew by at most its 1/`GROWTH` over [`WINDOW`] settled.
pub const GROWTH: u64 = 64;
/// How long after its restore a recorder runs at most.
pub const BOUND: Duration = Duration::from_secs(30);

/// The metadata key of the chain whose prefetch list is the recorded order of `artifact`.
pub(crate) fn recorded_key(artifact: ArtifactId) -> String {
    format!("recorded-chain:{artifact}")
}

/// A record's growth, read by read: whether it settled.
#[derive(Debug, Default)]
pub(crate) struct Settling {
    /// The samples since the newest one at least [`WINDOW`] old: `(since the restore, pages)`.
    samples: VecDeque<(Duration, u64)>,
}

impl Settling {
    /// Takes a read of the record, `pages` pages `at` after the restore: whether the record
    /// settled.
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

/// What a recording made.
#[derive(Debug)]
struct Recorded {
    chain: ChainIdentity,
    runs: usize,
    pages: u64,
}

impl<D: Driver + 'static> Engine<D> {
    /// Records the order a first restore of the startup checkpoint `artifact` of the build
    /// `operation` reads its memory in, where this node records one, the recorder running under
    /// the build's `network`. Never fails the build.
    pub(crate) fn record_startup(
        &self,
        artifact: ArtifactId,
        operation: OperationId,
        network: Option<NetworkBinding>,
    ) {
        let started = Instant::now();
        match self.recorded_order(artifact, operation, network) {
            Ok(Some(recorded)) => tracing::info!(
                %artifact,
                chain = %recorded.chain,
                runs = recorded.runs,
                pages = recorded.pages,
                took_ms = started.elapsed().as_millis() as u64,
                "a startup checkpoint's first reads are recorded"
            ),
            Ok(None) => {}
            Err(error) => tracing::warn!(
                %artifact,
                %error,
                "a startup build's recording failed: its checkpoint has no recorded order"
            ),
        }
    }

    fn recorded_order(
        &self,
        artifact: ArtifactId,
        operation: OperationId,
        network: Option<NetworkBinding>,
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
        };
        let recorder = SandboxId::build_recorder(
            artifact.tenant(),
            operation,
            core.identity.instance(),
            core.identity.node_tag(),
        );
        core.assembly.record_over(recorder, Some(closure));
        let recorded = self.run_recorder(recorder, artifact, operation, &checkpoint, network);
        core.assembly.record_over(recorder, None);
        let runs = recorded?;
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
        Ok(Some(Recorded {
            chain,
            runs: count,
            pages,
        }))
    }

    /// Runs the recorder `recorder` over `checkpoint` under `network` until its record settles,
    /// then ends it.
    fn run_recorder(
        &self,
        recorder: SandboxId,
        artifact: ArtifactId,
        operation: OperationId,
        checkpoint: &crate::engine::CheckpointRecord,
        network: Option<NetworkBinding>,
    ) -> Result<Vec<PageRun>> {
        let core = &self.core;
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
            lifecycle: crate::entry::prepare::build_lifecycle(core.settings.max_create_budget),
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
        let settled =
            created.and_then(|created| self.settle_record(recorder, created.sandbox.generation()));
        self.end_build(recorder, operation);
        settled
    }

    /// Reads the record of the recorder `recorder`'s memory device until it settles: its runs.
    fn settle_record(
        &self,
        recorder: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<Vec<PageRun>> {
        let core = &self.core;
        let restored = Instant::now();
        let mut settling = Settling::default();
        loop {
            let record = core
                .assembly
                .memory_reads(recorder, generation)
                .map_err(|error| unavailable(format!("the recorder's read record: {error}")))?
                .ok_or_else(|| unavailable("the recorder's device keeps no record".to_owned()))?;
            let pages: u64 = record.runs.iter().map(|[_, pages]| *pages).sum();
            if settling.sample(restored.elapsed(), pages) {
                let runs = record
                    .runs
                    .iter()
                    .map(|[first_page, pages]| PageRun {
                        first_page: *first_page,
                        pages: *pages,
                    })
                    .collect();
                return Ok(runs);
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
