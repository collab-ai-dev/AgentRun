//! The confined children the control process starts for work over untrusted bytes:
//! `toolkit-build` (a tenant's source as a toolkit image) and `layer-encode` (a sandbox's disk
//! cut as a layer's tar stream).
//!
//! Each child opens what it needs, confines itself and only then reads a byte that a tenant or a
//! guest wrote: it enters the node's empty network namespace, becomes the account
//! [`BUILD_ACCOUNT`], which owns nothing on the host, and gives up new privileges, new processes
//! and all but a bounded heap and a few descriptors. A step that fails ends the child. It holds no
//! key, no variable of the control process's environment, and dials nothing. It prints one JSON line of what it made on standard output and exits
//! zero, or exits non-zero, which fails the work whatever it wrote.

use std::io::Read;
use std::path::{Path, PathBuf};

use agentrun_identity::Uuid;
use agentrun_image_builder::erofs::FileSource;
use agentrun_image_builder::{ToolkitBounds, ToolkitImage, ToolkitOwner};
use serde::{Deserialize, Serialize};

use crate::command::{Confinement, Held, SourceForm};
use crate::error::{DaemonError, Result};
use crate::toolkit_builds::MAX_SOURCE_BYTES;

/// The account the children run as. No other program of the host runs under it.
pub const BUILD_ACCOUNT: &str = "agentrun-build";

/// The descriptors a child may have open. It opens its inputs before it is confined; a toolkit
/// build makes three files after.
const DESCRIPTORS: u64 = 32;

/// The user and the group of [`BUILD_ACCOUNT`] in an `/etc/passwd` text; refused where the host
/// has no such account.
pub fn build_account(passwd: &str) -> Result<(u32, u32)> {
    passwd
        .lines()
        .map(|line| line.split(':').collect::<Vec<_>>())
        .find(|fields| fields.first() == Some(&BUILD_ACCOUNT))
        .and_then(|fields| Some((fields.get(2)?.parse().ok()?, fields.get(3)?.parse().ok()?)))
        .ok_or_else(|| {
            DaemonError::refused(format!(
                "the host has no account {BUILD_ACCOUNT}: install the sysusers file"
            ))
        })
}

fn bound(what: &str, resource: rustix::process::Resource, limit: u64) -> Result<()> {
    rustix::process::setrlimit(
        resource,
        rustix::process::Rlimit {
            current: Some(limit),
            maximum: Some(limit),
        },
    )
    .map_err(|error| DaemonError::refused(format!("bound the child's {what}: {error}")))
}

/// Confines the calling process as `confinement` names. It must run while the process has one
/// thread: the identity and namespace calls change the calling thread.
pub fn confine(confinement: &Confinement) -> Result<()> {
    use rustix::process::Resource;
    // macOS takes no bound of the heap; only a development node runs there.
    #[cfg(target_os = "linux")]
    bound(
        "heap",
        Resource::Data,
        confinement.heap_mib.saturating_mul(1 << 20),
    )?;
    bound("descriptors", Resource::Nofile, DESCRIPTORS)?;
    bound("core file", Resource::Core, 0)?;
    if let Some(held) = &confinement.held {
        hold(held)?;
    }
    // Last, for a change of the account undoes it: the child of a process that was killed would
    // go on writing where the next one starts.
    #[cfg(target_os = "linux")]
    rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::KILL))
        .map_err(|error| DaemonError::refused(format!("end with the parent: {error}")))?;
    Ok(())
}

/// Enters the namespace and the account of `held` and gives up what would lead out of them.
#[cfg(target_os = "linux")]
fn hold(held: &Held) -> Result<()> {
    use rustix::thread::{
        Gid, LinkNameSpaceType, Uid, move_into_link_name_space, set_no_new_privs,
        set_thread_groups, set_thread_res_gid, set_thread_res_uid,
    };
    let Held { netns, user } = held;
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
    drop(file);
    let (uid, gid) = (Uid::from_raw(user.0), Gid::from_raw(user.1));
    set_thread_groups(&[])
        .and_then(|()| set_thread_res_gid(gid, gid, gid))
        .and_then(|()| set_thread_res_uid(uid, uid, uid))
        .map_err(|error| DaemonError::refused(format!("give up root: {error}")))?;
    set_no_new_privs(true)
        .map_err(|error| DaemonError::refused(format!("give up new privileges: {error}")))?;
    // Nothing of the child outlives it: its caller reads what it made once it has ended.
    bound("processes", rustix::process::Resource::Nproc, 0)
}

#[cfg(not(target_os = "linux"))]
fn hold(held: &Held) -> Result<()> {
    Err(DaemonError::refused(format!(
        "this host cannot hold a child to the network namespace {} and an account",
        held.netns.display()
    )))
}

/// What `toolkit-build` prints.
#[derive(Debug, Serialize)]
pub struct ToolkitReport {
    /// The image's digest.
    pub digest: String,
    /// Its size in bytes.
    pub size_bytes: u64,
}

/// The tar stream of a source of `form`: a tar as it is, a gzipped one or a zip archive unpacked,
/// a file as the one entry of its name, mode 0644. An archive unpacks to at most four times the
/// bytes a source is fetched to.
pub fn tar_of<'a>(mut source: impl Read + 'a, form: &SourceForm) -> Result<Box<dyn Read + 'a>> {
    const UNPACKED: u64 = MAX_SOURCE_BYTES * 4;
    let refused = |error: String| DaemonError::refused(format!("the source: {error}"));
    let mut whole = || {
        let mut bytes = Vec::new();
        let read = source
            .by_ref()
            .take(MAX_SOURCE_BYTES + 1)
            .read_to_end(&mut bytes);
        read.map_err(|error| refused(error.to_string()))?;
        if bytes.len() as u64 > MAX_SOURCE_BYTES {
            return Err(refused(format!("more than {MAX_SOURCE_BYTES} bytes")));
        }
        Ok(bytes)
    };
    match form {
        SourceForm::Tar => Ok(Box::new(source)),
        SourceForm::TarGz => Ok(Box::new(
            // Of every member: some archivers write a stream as many, one after the other.
            flate2::read::MultiGzDecoder::new(source).take(UNPACKED),
        )),
        SourceForm::Zip => {
            let tar = crate::toolkit_zip::tar_of_zip(&whole()?, UNPACKED).map_err(refused)?;
            Ok(Box::new(std::io::Cursor::new(tar)))
        }
        SourceForm::File(name) => {
            let bytes = whole()?;
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_entry_type(tar::EntryType::Regular);
            header.set_cksum();
            let mut builder = tar::Builder::new(Vec::new());
            let tar = builder
                .append_data(&mut header, name, bytes.as_slice())
                .and_then(|()| builder.into_inner())
                .map_err(|error| refused(error.to_string()))?;
            Ok(Box::new(std::io::Cursor::new(tar)))
        }
    }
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

/// What `layer-encode` reads: the disk cut's chain and base, and the version's images.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncodePlan {
    /// The cut: its chain directory, its newest sealed delta, and the base image under the
    /// chain.
    pub disk: CutPlan,
    /// The EROFS image that the guest mounts under its overlay: the image of metadata over the
    /// version's layers, or the only layer.
    pub lower: PathBuf,
    /// The layers under the image of metadata, the base first, as its device table has them.
    pub devices: Vec<PathBuf>,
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
    /// The sockets left out of both streams.
    pub sockets: u64,
}

/// A disk cut read through its chain, at any offset.
#[derive(Debug)]
struct CutSource {
    blocks: CutBlocks,
    size: u64,
}

/// What a cut's blocks are read from.
#[derive(Debug)]
enum CutBlocks {
    Chain(agentrun_chains::ChainReader),
    /// A disk of one file.
    File(std::fs::File),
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
            match &self.blocks {
                CutBlocks::Chain(chain) => chain
                    .read_block(index, &mut block)
                    .map_err(|error| DaemonError::refused(format!("the cut: {error}")))?,
                CutBlocks::File(base) => {
                    std::os::unix::fs::FileExt::read_exact_at(base, &mut block, index * BLOCK)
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

/// The files of an encode, open: the cut under its host-written headers, the version's images and
/// the two streams to write. None of the guest's or an image's bytes has been read.
#[derive(Debug)]
pub struct EncodeFiles {
    cut: CutSource,
    lower: FileSource,
    devices: Vec<FileSource>,
    max_entries: Option<u64>,
    layer: std::fs::File,
    direct: std::fs::File,
}

/// Opens what the plan at `plan` names, and makes `out` and `direct_out`, both new files.
pub fn open_encode(plan: &Path, out: &Path, direct_out: &Path) -> Result<EncodeFiles> {
    let text = std::fs::read(plan)
        .map_err(|error| DaemonError::refused(format!("the plan {}: {error}", plan.display())))?;
    let plan: EncodePlan = serde_json::from_slice(&text)
        .map_err(|error| DaemonError::refused(format!("the plan: {error}")))?;
    let (blocks, size) = match &plan.disk.head {
        Some(head) => {
            let refused = |error: agentrun_chains::ChainError| {
                let why = crate::guest_firmware::with_causes(&error);
                DaemonError::refused(format!("the cut's chain: {why}"))
            };
            let chain =
                agentrun_chains::DiskChain::from_head(&plan.disk.dir, head).map_err(refused)?;
            let reader =
                agentrun_chains::ChainReader::open(&chain, &plan.disk.base).map_err(refused)?;
            let size = reader.size();
            (CutBlocks::Chain(reader), size)
        }
        None => {
            let base = std::fs::File::open(&plan.disk.base).map_err(|error| {
                DaemonError::refused(format!("the base {}: {error}", plan.disk.base.display()))
            })?;
            let size = base
                .metadata()
                .map_err(|error| DaemonError::refused(format!("the base: {error}")))?
                .len();
            (CutBlocks::File(base), size)
        }
    };
    let image = |path: &PathBuf| {
        FileSource::open(path)
            .map_err(|error| DaemonError::refused(format!("the version's images: {error}")))
    };
    let lower = image(&plan.lower)?;
    let devices = plan.devices.iter().map(image).collect::<Result<Vec<_>>>()?;
    let create = |path: &Path| {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| DaemonError::refused(format!("{}: {error}", path.display())))
    };
    Ok(EncodeFiles {
        cut: CutSource { blocks, size },
        lower,
        devices,
        max_entries: plan.max_entries,
        layer: create(out)?,
        direct: create(direct_out)?,
    })
}

/// Encodes the cut as a layer's tar stream and its direct subtrees' stream.
pub fn layer_encode(files: EncodeFiles) -> Result<EncodeReport> {
    let disk = agentrun_image_builder::Ext4Reader::open(files.cut)
        .map_err(|error| DaemonError::refused(format!("the disk: {error}")))?;
    let version = agentrun_image_builder::MountedVersion::open(files.lower, files.devices)
        .map_err(|error| DaemonError::refused(format!("the version's images: {error}")))?;
    let mut encode = agentrun_image_builder::SandboxLayer::default();
    if let Some(entries) = files.max_entries {
        encode.bounds.entries = encode.bounds.entries.min(entries);
    }
    let mut layer = std::io::BufWriter::with_capacity(1 << 20, files.layer);
    let mut direct = std::io::BufWriter::with_capacity(1 << 20, files.direct);
    let stats = encode
        .encode(&disk, &version, &mut layer, &mut direct)
        .map_err(|error| DaemonError::refused(format!("the encode: {error}")))?;
    for sink in [&mut layer, &mut direct] {
        std::io::Write::flush(sink)
            .map_err(|error| DaemonError::refused(format!("write a stream: {error}")))?;
    }
    Ok(EncodeReport {
        layer_entries: stats.layer_entries,
        whiteouts: stats.whiteouts,
        opaque_dirs: stats.opaque_dirs,
        metacopies: stats.metacopies,
        layer_bytes: stats.layer_bytes,
        direct_entries: stats.direct_entries,
        sockets: stats.sockets,
    })
}

#[cfg(test)]
#[path = "children.test.rs"]
mod tests;
