//! What a publication sends of a checkpoint's disks. The closure's file of a drive
//! (`drive-<i>.img`) is the base the disk stands on; what the guest wrote is in the sealed deltas
//! of the checkpoint's hold, and only a plan sends those. A checkpoint whose guest wrote to a
//! disk is therefore published through the disk's chain or refused, never as its base: whoever
//! restored that would run the guest's memory over a disk without the guest's files.
//!
//! A disk that stands on a registered image is published as that image's own layers, named at the
//! copies that the durable origin holds, and the guest's deltas above them: nothing of the image is
//! read or sent, and a node that holds the image finds that the disk stands on it. Where the node
//! cannot name those copies, the image is encoded as one more layer.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use agentrun_chains::{ChainError, DiskChain};
use agentrun_cow::delta::ParentKind;
use agentrun_publication::{
    ArtifactRow, ChainBase, DiskBase, DiskPlan, GrantedCopy, LocalDisk, PublicationError,
    RegisteredBase,
};
use agentrun_vmm_driver::{Driver, RootCut};

use crate::engine::{CheckpointRecord, Core};
use crate::entry::served_hold::{HeldDisk, HeldServed};
use crate::error::{EngineError, Result};
use crate::metrics::PublishedBase;
use crate::subsystems::chain_documents::LayerCopies;
use crate::subsystems::{HeldChains, HeldDrive, chain_documents, drive_reads_name};

/// What a publication sends of a checkpoint's disks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Disks {
    /// The drives that hold a guest's writes.
    pub written: Vec<u32>,
    /// The plan of the one disk that is sent as a chain; none leaves each drive's file a blob.
    pub plan: Option<DiskPlan>,
}

/// One drive of a hold.
struct Held<'a> {
    drive: &'a HeldDrive,
    chain: DiskChain,
    /// The chain of the served disk it lies over, for which the seal stood a hole.
    served: Option<&'a HeldDisk>,
}

/// The disks of `checkpoint`, whose closure is `row` and which lies over the served closure
/// `served`, as a publication sends them. A checkpoint that holds no chain has whole disks as its
/// files. One whose chains do not open is refused, and so is one with writes on two drives, or on
/// a disk of a kind that the node does not publish: for good, as `Unsupported` or
/// `ArtifactUnavailable`. A delta that could not be read this time is a chain's error.
pub(super) fn plan<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &CheckpointRecord,
    row: &ArtifactRow,
    served: Option<&HeldServed>,
) -> Result<Disks> {
    let planned = plan_held(core, checkpoint, row, served);
    if let Err(error) = &planned {
        crate::METRICS.publication_disks_refused_total.inc();
        tracing::warn!(checkpoint = %checkpoint.directory, %error, "a checkpoint is not published: its disk would go without the guest's writes");
    }
    planned
}

fn plan_held<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &CheckpointRecord,
    row: &ArtifactRow,
    served: Option<&HeldServed>,
) -> Result<Disks> {
    let Some(record) = checkpoint.disk_chain.clone() else {
        return Ok(Disks::default());
    };
    let record: HeldChains = serde_json::from_value(record).map_err(|error| {
        unavailable(format!(
            "the chains of checkpoint {} do not read: {error}",
            checkpoint.directory
        ))
    })?;
    let hold = core.hold_root(&record.hold).holds().join(&record.hold);
    if record.keeps_scratch() {
        return Err(unsupported(format!(
            "a publication of checkpoint {}, which keeps its scratch disks: they restore on this node alone",
            checkpoint.directory
        )));
    }
    let mut order: Vec<&HeldDrive> = record.drives.iter().collect();
    order.sort_by_key(|drive| drive.drive);
    let (mut written, mut unwritten) = (Vec::new(), Vec::new());
    for drive in order {
        let opened = DiskChain::from_head(&hold, &drive.head)
            .and_then(|chain| chain.is_written().map(|is_written| (chain, is_written)));
        let (chain, is_written) = opened.map_err(|error| match error {
            ChainError::Io { error: ref io, .. } if io.kind() != ErrorKind::NotFound => {
                EngineError::Chain {
                    what: "open a held chain for its publication".to_owned(),
                    source: error,
                    location: snafu::location!(),
                }
            }
            error => unavailable(format!("the held chain of drive {}: {error}", drive.drive)),
        })?;
        let served = served.and_then(|served| served.disk(drive.drive));
        // The file of a drive over a served disk is a hole: it is sent through its chain, or the
        // disk is lost whole.
        let to = if is_written || served.is_some() {
            &mut written
        } else {
            &mut unwritten
        };
        to.push(Held {
            drive,
            chain,
            served,
        });
    }
    let plan_of = |held: &Held<'_>| plan_drive(core, checkpoint, row, &hold, held);
    match &written[..] {
        // Every drive is its base. The first that can be a chain goes as one, which costs a
        // reader less than a whole file.
        [] => Ok(Disks {
            written: Vec::new(),
            plan: unwritten.iter().find_map(|held| {
                plan_of(held)
                    .inspect_err(|error| {
                        tracing::debug!(checkpoint = %checkpoint.directory, drive = held.drive.drive, %error, "an unwritten drive is published as a blob");
                    })
                    .ok()
            }),
        }),
        [held] => Ok(Disks {
            written: vec![held.drive.drive],
            plan: Some(plan_of(held)?),
        }),
        several => {
            let drives: Vec<u32> = several.iter().map(|held| held.drive.drive).collect();
            Err(unsupported(format!(
                "a publication of checkpoint {}, whose guest wrote to drives {drives:?}: it carries one disk",
                checkpoint.directory
            )))
        }
    }
}

/// Refuses a restore of a checkpoint whose hold lost a chain that the seal retained (`record`). The
/// checkpoint's file of the drive is the base alone, over which the guest would run without what
/// it wrote.
pub(crate) fn check_held<D: Driver + 'static>(
    core: &Core<D>,
    record: Option<&serde_json::Value>,
) -> Result<()> {
    let Some(held) = record.and_then(HeldChains::of) else {
        return Ok(());
    };
    let hold = core.hold_root(&held.hold).holds().join(&held.hold);
    for drive in &held.drives {
        if let Err(error) = std::fs::symlink_metadata(hold.join(&drive.head)) {
            return Err(unavailable(format!(
                "the hold {} keeps no chain of drive {}: {error}",
                held.hold, drive.drive
            )));
        }
    }
    Ok(())
}

/// The encode plan of the drive `held`, whose deltas are in `hold`.
fn plan_drive<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &CheckpointRecord,
    row: &ArtifactRow,
    hold: &Path,
    held: &Held<'_>,
) -> Result<DiskPlan> {
    let drive = held.drive.drive;
    let file = agentrun_chains::names::image_name(drive);
    let size = held.chain.size();
    match row.entry(&file) {
        Some(entry) if entry.size == size => {}
        Some(entry) => {
            return Err(unavailable(format!(
                "the disk of drive {drive} has {size} bytes and its file in checkpoint {} {}",
                checkpoint.directory, entry.size
            )));
        }
        None => {
            return Err(unavailable(format!(
                "checkpoint {} stands no file for its disk {drive}",
                checkpoint.directory
            )));
        }
    }
    let deltas: Vec<PathBuf> = (held.chain.sealed().iter())
        .map(|sealed| hold.join(&sealed.name))
        .collect();
    let (base, derived_from) = match held.served {
        Some(served) => (served_base(served), None),
        None => {
            let image = Path::new(&checkpoint.directory).join(&file);
            let (local, how) = local_base(core, held.drive.base.as_deref(), image, &deltas, size)
                .map_err(|error| {
                unsupported(format!(
                    "a publication of drive {drive}, which stands on no registered image that the node knows and holds no ext4 filesystem ({error})"
                ))
            })?;
            if let Some(how) = how {
                crate::METRICS.publication_bases_total.with(how).inc();
                tracing::debug!(checkpoint = %checkpoint.directory, drive, ?how, "the registered image of a published disk");
            }
            local
        }
    };
    let shared = shared_layers(&core.settings.data_dir, &base);
    // The first reads the run recorded of a served disk, which the seal kept in the hold: the
    // chain's prefetch list in place of its parent's hint. No other disk has a record.
    let recorded = (held.served.is_some())
        .then(|| kept_disk_reads(&hold.join(drive_reads_name(drive))))
        .flatten();
    Ok(DiskPlan::Local(LocalDisk {
        file,
        base,
        deltas,
        compression: core.settings.rootfs.compression,
        // A handoff's target imports the closure from a peer, which serves an object only by its
        // digest.
        content_names: true,
        recorded,
        derived_from,
        shared,
    }))
}

/// The root of a running guest at `cut`, as its stop will send it: over the same base and with the
/// same names, so that the stop finds each delta of the cut encoded. `served` is what the guest
/// stands on where the remote process serves it.
pub(crate) fn round_disk<D: Driver + 'static>(
    core: &Core<D>,
    cut: &RootCut,
    served: Option<&HeldServed>,
) -> Result<LocalDisk> {
    let sealed = cut.sealed.as_path();
    let (Some(dir), Some(name)) = (sealed.parent(), sealed.file_name()) else {
        return Err(unavailable(format!(
            "a cut names no file: {}",
            sealed.display()
        )));
    };
    let chain = DiskChain::from_head(dir, &name.to_string_lossy()).map_err(|error| {
        unavailable(format!(
            "the chain at the cut {}: {error}",
            sealed.display()
        ))
    })?;
    let deltas: Vec<PathBuf> = (chain.sealed().iter())
        .map(|sealed| dir.join(&sealed.name))
        .collect();
    let (kind, base_name) = chain.base();
    let (base, derived_from) = if kind == ParentKind::RawFile {
        let image = dir.join(base_name);
        let assembly = (std::fs::canonicalize(&image).ok())
            .and_then(|path| chain_documents::decoded_assembly(&path))
            .map(|assembly| chain_documents::assembly_text(&assembly));
        let of = local_base(core, assembly.as_deref(), image, &deltas, chain.size());
        of.map_err(|error| unsupported(format!("a root with no ext4 filesystem ({error})")))?
            .0
    } else {
        let served = (served.and_then(|served| served.disk(cut.drive))).ok_or_else(|| {
            unavailable(format!(
                "the root stands on {base_name}, whose chain is not held"
            ))
        })?;
        (served_base(served), None)
    };
    Ok(LocalDisk {
        file: agentrun_chains::names::image_name(cut.drive),
        base,
        deltas,
        compression: core.settings.rootfs.compression,
        content_names: true,
        recorded: None,
        derived_from,
        // A round has no root to name them in.
        shared: None,
    })
}

/// The layers of the chain under `base` that other chains stand on too, where it is a chain.
fn shared_layers(data_dir: &Path, base: &DiskBase) -> Option<ChainBase> {
    let document = match base {
        DiskBase::Chain(document) => document,
        DiskBase::Registered(registered) => &registered.document,
        DiskBase::Image(_) => return None,
    };
    let read = agentrun_publication::disk::read_document(document);
    let document = read
        .inspect_err(|error| {
            tracing::debug!(document = %document.display(), %error, "the chain under a published disk does not read yet");
        })
        .ok()?;
    chain_documents::shared_base(data_dir, &document)
}

/// The base of a disk over the chain `served`.
fn served_base(served: &HeldDisk) -> DiskBase {
    if served.referenced.is_empty() {
        return DiskBase::Chain(served.document.clone());
    }
    DiskBase::Registered(RegisteredBase {
        document: served.document.clone(),
        copies: served.referenced.clone(),
        image: None,
    })
}

/// How a disk's base is sent, and the document of the registered chain that it is the image of.
type LocalBase = (DiskBase, Option<PathBuf>);

/// The base of a disk of `size` bytes whose base file `image` is the realization of `assembly`,
/// where the seal or the run could tell, and what became of the registered image.
fn local_base<D: Driver + 'static>(
    core: &Core<D>,
    assembly: Option<&str>,
    image: PathBuf,
    deltas: &[PathBuf],
    size: u64,
) -> std::result::Result<(LocalBase, Option<PublishedBase>), PublicationError> {
    let (registered, how) = registered_base(core, assembly, size);
    let Some(RegisteredImage { document, copies }) = registered else {
        agentrun_publication::disk::chain_ext4_profile(&image, deltas)?;
        return Ok(((DiskBase::Image(image), None), how));
    };
    let base = match copies {
        Some(copies) => DiskBase::Registered(RegisteredBase {
            document: document.clone(),
            copies,
            image: Some(image),
        }),
        None => DiskBase::Image(image),
    };
    Ok(((base, Some(document)), how))
}

/// The registered image that a drive's base is.
struct RegisteredImage {
    /// Where the document of its chain is.
    document: PathBuf,
    /// The copy that the node's durable origin holds of each of its layers, where a publication may
    /// name them.
    copies: Option<Vec<GrantedCopy>>,
}

/// The registered image that a base is, the realization of `assembly`, and how it is sent. None
/// for a base that the node was told no chain of `size` bytes for.
fn registered_base<D: Driver + 'static>(
    core: &Core<D>,
    assembly: Option<&str>,
    size: u64,
) -> (Option<RegisteredImage>, Option<PublishedBase>) {
    let Some(assembly) = assembly.and_then(chain_documents::assembly_bytes) else {
        return (None, None);
    };
    let data_dir = &core.settings.data_dir;
    let Some(document) = chain_documents::told(data_dir, &assembly) else {
        return (None, Some(PublishedBase::Untold));
    };
    if document.virtual_size != size {
        return (None, Some(PublishedBase::Resized));
    }
    let path = chain_documents::entry_path(data_dir, &assembly);
    let origin = core.settings.durable_origin.as_deref();
    let (copies, how) = if !agentrun_publication::disk::stays_whole_below(&document) {
        (None, PublishedBase::Deep)
    } else {
        let known = origin
            .map(|origin| chain_documents::layer_copies(data_dir, &assembly, &document, origin));
        match known {
            Some(LayerCopies::Known(copies)) => (Some(copies), PublishedBase::Referenced),
            Some(LayerCopies::Unknown) => (None, PublishedBase::NoCopies),
            Some(LayerCopies::Elsewhere) | None => (None, PublishedBase::OtherOrigin),
        }
    };
    let document = path;
    (Some(RegisteredImage { document, copies }), Some(how))
}

/// The first reads a seal kept at `path`, as `[offset, length]` byte extents of the disk; none
/// where the seal kept none, or its record does not read.
fn kept_disk_reads(path: &Path) -> Option<Vec<[u64; 2]>> {
    let bytes = std::fs::read(path).ok()?;
    let record: agentrun_node_channel::records::backing::DiskReadRecord =
        match serde_json::from_slice(&bytes) {
            Ok(record) => record,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "a kept read record does not read: the parent's hint stays");
                return None;
            }
        };
    let extents: Vec<[u64; 2]> = record
        .extents()
        .into_iter()
        .map(|(offset, length)| [offset, length])
        .collect();
    (!extents.is_empty()).then_some(extents)
}

fn unavailable(what: String) -> EngineError {
    EngineError::ArtifactUnavailable {
        what,
        location: snafu::location!(),
    }
}

fn unsupported(what: String) -> EngineError {
    EngineError::Unsupported {
        what,
        location: snafu::location!(),
    }
}

#[cfg(test)]
#[path = "disk_plan.test.rs"]
mod tests;
