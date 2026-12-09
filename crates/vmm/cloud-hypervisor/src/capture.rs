//! Where a capture writes the guest's memory: upstream's own memory file, a fresh image the VMM
//! writes as a layer over a zero baseline, or the writer of the guest's next memory layer.
//!
//! - A guest booted with private memory has no file its pages came from. Its image is written as
//!   a layer at offset 0 over a zero baseline (`memory_zero_base`, the VMM's pagemap lent after
//!   the layer): every page present or swapped but the zero page, at its offset in the memory
//!   file, so the image is sparse, and the VMM holds a baseline from which its dirty log runs.
//!   The image is new and wholly a hole, so the VMM leaves each page that reads as zero unwritten
//!   (`memory_skip_zero`); a layer or a diff never asks it, since a hole there is the page beneath.
//! - A guest the node stood a memory writer for (`memory.cow` in its chain directory) is
//!   captured into that writer at its payload offset: the pages its dirty log holds, or, before
//!   the log runs, the private copies its pagemap finds over its restore's source, or, for a
//!   booted guest, every present page over a zero baseline (a superset of what it wrote).
//! - Shared memory, which a vhost-user device maps, takes no layer and no zero baseline: such a
//!   guest writes every page into upstream's memory file, whatever form the node asked.
//! - A handoff's held capture taken while rounds are held is the rest of them, whatever form the
//!   node asked: a new sparse `memory-ranges` in the checkpoint, into which the node copies the
//!   last set (taken with the guest paused), lent at offset 0 with no zero baseline and no
//!   `memory_skip_zero`, so the VMM adds only the pages its dirty log took after that set. The
//!   checkpoint is a diff: a hole in it is the page beneath, in the rounds' chain.
//!
//! The VMM makes each file of its own ([`made_files`]) with `create_new` in `capture/` of the VM's
//! delta directory, the one place its ruleset lets it make files; the node moves them into the
//! checkpoint once the request answered. A layer the node makes, it makes in the checkpoint or
//! the chain directory, and lends by descriptor alone.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use agentrun_cow::DeltaHeader;
use agentrun_vmm_driver::MemoryForm;
use agentrun_vmm_ir::{MemoryState, OwnerManifest, VmDescription, WrittenPages};

use crate::api::model::SnapshotBody;
use crate::manifest::STATE_FILE;
use crate::restore::{CONFIG_FILE, MEMORY_FILE, file_url};

/// The writer of a layered guest's next memory layer, in its chain directory.
pub const MEMORY_WRITER: &str = "memory.cow";

/// The bytes of the memory file a snapshot lays out: the boot memory and the whole virtio-mem
/// region, which a snapshot saves as one range whatever the guest plugged.
pub fn saved_memory_bytes(description: &VmDescription) -> u64 {
    let boot = description.spec().boot;
    boot.boot_mem_mib()
        .saturating_add(boot.memory_region_mib())
        .saturating_mul(1 << 20)
}

/// Whether the guest's memory is shared, which a vhost-user device maps.
pub fn shared_memory(description: &VmDescription) -> bool {
    !description.spec().filesystems.is_empty()
}

/// Whether the guest runs on the private anonymous memory of its boot: no file maps its pages.
pub fn booted_cold(manifest: &OwnerManifest) -> bool {
    matches!(manifest.memory, MemoryState::Booted { base: None, .. })
}

/// How a capture writes the guest's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryPlan {
    /// Upstream's memory file in the checkpoint: every saved range.
    Whole,
    /// A fresh image in the checkpoint, lent as a layer at offset 0 over a zero baseline.
    ZeroImage,
    /// The memory writer, lent at its payload offset; over a zero baseline where `zero_base`.
    Layer { zero_base: bool },
    /// A fresh diff in the checkpoint, lent at offset 0 over no baseline: the last set's pages
    /// and what the dirty log took after it, the rest of a handoff's rounds.
    RestOfRounds,
}

impl MemoryPlan {
    /// The memory form the checkpoint holds.
    pub fn form(self) -> MemoryForm {
        match self {
            MemoryPlan::Whole | MemoryPlan::ZeroImage => MemoryForm::Image,
            MemoryPlan::Layer { .. } => MemoryForm::Layered,
            MemoryPlan::RestOfRounds => MemoryForm::Diff,
        }
    }

    /// Whether the VMM may leave a page that reads as zero a hole: only in a new image over a
    /// zero baseline, never in a layer or a diff, whose hole means the page beneath.
    pub fn skip_zero(self) -> bool {
        self == MemoryPlan::ZeroImage
    }

    /// Whether the VMM holds a zero baseline once the capture stood.
    pub fn zero_base(self) -> bool {
        matches!(
            self,
            MemoryPlan::ZeroImage | MemoryPlan::Layer { zero_base: true }
        )
    }
}

/// Chooses how a capture asked for `asked` writes the memory of a guest that runs on its boot's
/// private memory (`cold`), shares it (`shared`), and finds its written pages from `written`.
/// A held capture taken while rounds are held (`after_rounds`) is the rest of them, over the
/// dirty log they started. Any other capture asked for a diff is refused.
pub fn plan(
    asked: MemoryForm,
    cold: bool,
    shared: bool,
    written: Option<WrittenPages>,
    after_rounds: bool,
) -> std::result::Result<MemoryPlan, &'static str> {
    if after_rounds {
        return match (shared, written) {
            (false, Some(WrittenPages::DirtyLog)) => Ok(MemoryPlan::RestOfRounds),
            _ => Err("a capture after rounds stands on the dirty log they started"),
        };
    }
    match asked {
        MemoryForm::Diff => {
            Err("a Cloud Hypervisor capture writes a diff only as the rest of a handoff's rounds")
        }
        MemoryForm::Image if cold && !shared => Ok(MemoryPlan::ZeroImage),
        MemoryForm::Image => Ok(MemoryPlan::Whole),
        MemoryForm::Layered if shared => Ok(MemoryPlan::Whole),
        MemoryForm::Layered => match written {
            Some(WrittenPages::DirtyLog | WrittenPages::Pagemap) => {
                Ok(MemoryPlan::Layer { zero_base: false })
            }
            None if cold => Ok(MemoryPlan::Layer { zero_base: true }),
            // A guest restored with no copy-on-write source has no baseline a layer stands on.
            None => Ok(MemoryPlan::Whole),
        },
    }
}

/// The file a capture lends the VMM, and where in it the memory goes.
#[derive(Debug)]
pub struct MemoryTarget {
    pub file: File,
    pub path: PathBuf,
    pub offset: u64,
    /// The checkpoint holds the file (an image), which a failed capture removes.
    pub own: bool,
}

/// Opens the file `plan` writes: the image (or the diff) `dir/memory-ranges`, made new and empty
/// at `bytes`, or the memory writer in `chain_dir`, which must be an unsealed delta of at least
/// `bytes`. None for a whole capture, which lends nothing.
pub fn open_target(
    plan: MemoryPlan,
    dir: &Path,
    chain_dir: Option<&Path>,
    bytes: u64,
) -> io::Result<Option<MemoryTarget>> {
    match plan {
        MemoryPlan::Whole => Ok(None),
        MemoryPlan::ZeroImage | MemoryPlan::RestOfRounds => {
            let path = dir.join(MEMORY_FILE);
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)?;
            if let Err(error) = file.set_len(bytes) {
                let _ = std::fs::remove_file(&path);
                return Err(error);
            }
            Ok(Some(MemoryTarget {
                file,
                path,
                offset: 0,
                own: true,
            }))
        }
        MemoryPlan::Layer { .. } => {
            let chain_dir = chain_dir.ok_or_else(|| {
                io::Error::other("the guest has no chain directory for a memory writer")
            })?;
            let path = chain_dir.join(MEMORY_WRITER);
            let mut file = OpenOptions::new().read(true).write(true).open(&path)?;
            let mut header = vec![0u8; agentrun_cow::delta::HEADER as usize];
            file.read_exact(&mut header)?;
            let header = DeltaHeader::decode(&header)
                .map_err(|error| io::Error::other(format!("the memory writer: {error}")))?;
            if header.sealed {
                return Err(io::Error::other("the memory writer is sealed"));
            }
            if header.size < bytes {
                return Err(io::Error::other(format!(
                    "the memory writer holds {} bytes, fewer than the guest's {bytes}",
                    header.size
                )));
            }
            Ok(Some(MemoryTarget {
                file,
                path,
                offset: agentrun_cow::delta::payload_offset(header.size),
                own: false,
            }))
        }
    }
}

/// The files a capture's VMM makes itself, in its delta directory's `capture/`, which move into
/// the checkpoint once it answers: `config.json`, `state.json`, and upstream's own memory file
/// where no layer is lent (`lent`).
pub fn made_files(lent: bool) -> Vec<&'static str> {
    let mut names = vec![CONFIG_FILE, STATE_FILE];
    if !lent {
        names.push(MEMORY_FILE);
    }
    names
}

/// `vm.snapshot`'s body: the destination (the directory the VMM makes the capture's files in),
/// and the layer's offset and zero baseline where the capture lends one; a new image leaves its
/// zero pages holes.
pub fn snapshot_body(dir: &Path, plan: MemoryPlan, target: Option<&MemoryTarget>) -> SnapshotBody {
    let lent = target.is_some();
    SnapshotBody {
        destination_url: file_url(dir),
        memory_layer_offset: target.map(|target| target.offset),
        memory_zero_base: lent && plan.zero_base(),
        memory_skip_zero: lent && plan.skip_zero(),
    }
}

#[cfg(test)]
#[path = "capture.test.rs"]
mod tests;
