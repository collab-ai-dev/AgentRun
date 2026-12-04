//! The confined children the control process starts for work over untrusted bytes:
//! `toolkit-build` (a tenant's source as a toolkit image) and `layer-encode` (a sandbox's disk
//! cut as a layer's tar stream).
//!
//! Each child confines itself before it reads its input: it gives up new privileges, bounds its
//! heap, and on Linux enters the node's empty network namespace and an unprivileged account
//! where its flags name them. It holds no key and dials nothing. It prints one JSON line of what
//! it made on standard output and exits zero, or exits non-zero, which fails the work whatever
//! it wrote.

use std::io::Read;
use std::path::{Path, PathBuf};

use agentrun_identity::Uuid;
use agentrun_image_builder::{ToolkitBounds, ToolkitImage, ToolkitOwner};
use serde::{Deserialize, Serialize};

use crate::command::Confinement;
use crate::error::{DaemonError, Result};

/// The heap a child keeps where its flags name no bound.
const DEFAULT_HEAP_MIB: u64 = 1024;

/// Confines the calling process as `confinement` names. It must run while the process has one
/// thread: the identity and namespace calls change the calling thread.
pub fn confine(confinement: &Confinement) -> Result<()> {
    let heap = confinement
        .heap_mib
        .unwrap_or(DEFAULT_HEAP_MIB)
        .saturating_mul(1 << 20);
    rustix::process::setrlimit(
        rustix::process::Resource::Data,
        rustix::process::Rlimit {
            current: Some(heap),
            maximum: Some(heap),
        },
    )
    .map_err(|error| DaemonError::refused(format!("the heap bound: {error}")))?;
    confine_os(confinement)
}

#[cfg(target_os = "linux")]
fn confine_os(confinement: &Confinement) -> Result<()> {
    use rustix::thread::{
        LinkNameSpaceType, move_into_link_name_space, set_no_new_privs, set_thread_groups,
        set_thread_res_gid, set_thread_res_uid,
    };
    if let Some(netns) = &confinement.netns {
        let file = std::fs::File::open(netns).map_err(|error| {
            DaemonError::refused(format!(
                "the network namespace {}: {error}",
                netns.display()
            ))
        })?;
        move_into_link_name_space(
            std::os::fd::AsFd::as_fd(&file),
            Some(LinkNameSpaceType::Network),
        )
        .map_err(|error| DaemonError::refused(format!("enter the network namespace: {error}")))?;
    }
    if let Some((uid, gid)) = confinement.user {
        let gid = rustix::thread::Gid::from_raw(gid);
        let uid = rustix::thread::Uid::from_raw(uid);
        set_thread_groups(&[])
            .and_then(|()| set_thread_res_gid(gid, gid, gid))
            .and_then(|()| set_thread_res_uid(uid, uid, uid))
            .map_err(|error| DaemonError::refused(format!("give up root: {error}")))?;
    }
    set_no_new_privs(true)
        .map_err(|error| DaemonError::refused(format!("give up new privileges: {error}")))
}

#[cfg(not(target_os = "linux"))]
fn confine_os(confinement: &Confinement) -> Result<()> {
    if confinement.netns.is_some() || confinement.user.is_some() {
        return Err(DaemonError::refused(
            "a network namespace or an account is unsupported on this host",
        ));
    }
    Ok(())
}

/// What `toolkit-build` prints.
#[derive(Debug, Serialize)]
pub struct ToolkitReport {
    /// The image's digest.
    pub digest: String,
    /// Its size in bytes.
    pub size_bytes: u64,
}

/// Builds a toolkit image at `out` from the source's tar stream on `source`.
pub fn toolkit_build(
    source: &mut dyn Read,
    operation: Uuid,
    out: &Path,
    work: &Path,
    owner: (u32, u32),
    max_image_bytes: Option<u64>,
) -> Result<ToolkitReport> {
    let mut bounds = ToolkitBounds::default();
    if let Some(max) = max_image_bytes {
        bounds.image_bytes = bounds.image_bytes.min(max);
    }
    let build = ToolkitImage {
        operation: *operation.as_bytes(),
        owner: ToolkitOwner {
            uid: owner.0,
            gid: owner.1,
        },
        bounds,
    };
    let built = build
        .build(source, work, out)
        .map_err(|error| DaemonError::refused(format!("the toolkit build: {error}")))?;
    Ok(ToolkitReport {
        digest: built.digest,
        size_bytes: built.size_bytes,
    })
}

/// What `layer-encode` reads: the disk cut's chain and base, and the version's layers.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncodePlan {
    /// The cut: its chain directory, its newest sealed delta, and the base image under the
    /// chain.
    pub disk: CutPlan,
    /// The version's EROFS layers, top first.
    pub layers: Vec<PathBuf>,
    /// The most entries of both streams.
    #[serde(default)]
    pub max_entries: Option<u64>,
}

/// A disk cut a plan names.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutPlan {
    /// The chain directory.
    pub dir: PathBuf,
    /// The newest sealed delta of the cut; none reads the base alone.
    #[serde(default)]
    pub head: Option<String>,
    /// The image under the chain.
    pub base: PathBuf,
}

/// What `layer-encode` prints.
#[derive(Debug, Serialize)]
pub struct EncodeReport {
    /// The layer's entries.
    pub layer_entries: u64,
    /// Its whiteouts.
    pub whiteouts: u64,
    /// Its opaque directories.
    pub opaque_dirs: u64,
    /// Its files whose data came from the version.
    pub metacopies: u64,
    /// The bytes of file data of the layer.
    pub layer_bytes: u64,
    /// The entries of the direct subtrees' stream.
    pub direct_entries: u64,
}

/// A disk cut read through its chain, at any offset.
#[derive(Debug)]
struct CutSource {
    chain: Option<agentrun_chains::ChainReader>,
    base: std::fs::File,
    size: u64,
}

impl agentrun_layer_codec::ByteSource for CutSource {
    type Error = DaemonError;

    fn len(&self) -> u64 {
        self.size
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        const BLOCK: u64 = 4096;
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|end| *end <= self.size)
            .ok_or_else(|| DaemonError::refused("a read past the disk's end"))?;
        let first = offset / BLOCK;
        let last = end.div_ceil(BLOCK);
        let mut block = vec![0u8; BLOCK as usize];
        for index in first..last {
            match &self.chain {
                Some(chain) => chain
                    .read_block(index, &mut block)
                    .map_err(|error| DaemonError::refused(format!("the cut: {error}")))?,
                None => {
                    std::os::unix::fs::FileExt::read_exact_at(&self.base, &mut block, index * BLOCK)
                        .map_err(|error| DaemonError::refused(format!("the base: {error}")))?
                }
            }
            let from = (index * BLOCK).max(offset);
            let to = ((index + 1) * BLOCK).min(end);
            let at = (from - index * BLOCK) as usize;
            buf[(from - offset) as usize..(to - offset) as usize]
                .copy_from_slice(&block[at..at + (to - from) as usize]);
        }
        Ok(())
    }
}

/// Encodes the cut a plan names as a layer's tar stream at `out` and its direct subtrees'
/// stream at `direct_out`, both new files.
pub fn layer_encode(plan: &Path, out: &Path, direct_out: &Path) -> Result<EncodeReport> {
    let text = std::fs::read(plan)
        .map_err(|error| DaemonError::refused(format!("the plan {}: {error}", plan.display())))?;
    let plan: EncodePlan = serde_json::from_slice(&text)
        .map_err(|error| DaemonError::refused(format!("the plan: {error}")))?;
    let base = std::fs::File::open(&plan.disk.base).map_err(|error| {
        DaemonError::refused(format!("the base {}: {error}", plan.disk.base.display()))
    })?;
    let (chain, size) = match &plan.disk.head {
        Some(head) => {
            let chain = agentrun_chains::DiskChain::from_head(&plan.disk.dir, head)
                .map_err(|error| DaemonError::refused(format!("the cut's chain: {error}")))?;
            let reader = agentrun_chains::ChainReader::open(&chain, &plan.disk.base)
                .map_err(|error| DaemonError::refused(format!("the cut's chain: {error}")))?;
            let size = reader.size();
            (Some(reader), size)
        }
        None => {
            let size = base
                .metadata()
                .map_err(|error| DaemonError::refused(format!("the base: {error}")))?
                .len();
            (None, size)
        }
    };
    let disk = agentrun_image_builder::Ext4Reader::open(CutSource { chain, base, size })
        .map_err(|error| DaemonError::refused(format!("the disk: {error}")))?;
    let layers = plan
        .layers
        .iter()
        .map(|path| {
            agentrun_image_builder::erofs::FileSource::open(path)
                .and_then(agentrun_image_builder::erofs::ErofsImage::open)
        })
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| DaemonError::refused(format!("the version's layers: {error}")))?;
    let mut encode = agentrun_image_builder::SandboxLayer::default();
    if let Some(entries) = plan.max_entries {
        encode.bounds.entries = encode.bounds.entries.min(entries);
    }
    let create = |path: &Path| {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map(|file| std::io::BufWriter::with_capacity(1 << 20, file))
            .map_err(|error| DaemonError::refused(format!("{}: {error}", path.display())))
    };
    let mut layer = create(out)?;
    let mut direct = create(direct_out)?;
    let stats = encode
        .encode(&disk, &layers, &mut layer, &mut direct)
        .map_err(|error| DaemonError::refused(format!("the encode: {error}")))?;
    for (sink, path) in [(&mut layer, out), (&mut direct, direct_out)] {
        std::io::Write::flush(sink)
            .map_err(|error| DaemonError::refused(format!("{}: {error}", path.display())))?;
    }
    Ok(EncodeReport {
        layer_entries: stats.layer_entries,
        whiteouts: stats.whiteouts,
        opaque_dirs: stats.opaque_dirs,
        metacopies: stats.metacopies,
        layer_bytes: stats.layer_bytes,
        direct_entries: stats.direct_entries,
    })
}

#[cfg(test)]
#[path = "children.test.rs"]
mod tests;
