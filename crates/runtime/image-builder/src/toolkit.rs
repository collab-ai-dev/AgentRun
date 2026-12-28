//! Toolkit images: a tenant's tree of files, from a source's tar stream, as one read-only EROFS
//! image.
//!
//! [`filter_toolkit`] turns a source's tar stream into the stream an image is built from. It
//! refuses an absolute path, a `..` component, a device node, a hard link to a name not written
//! before it, a path two entries name, and an entry below a name that is no directory; it makes
//! each unnamed parent 0755, clears setuid and setgid, writes the publication's owner on every
//! entry, and stops at the bounds (the source's bytes and its entries).
//!
//! [`ToolkitImage::build`] builds the filtered stream into an EROFS image whose UUID is the
//! UUIDv5 of the build operation's UUID bytes in the OID namespace, so a build again makes the
//! same bytes; the label names the recipe. The image's profile is then checked (4,096-byte
//! blocks, no inline data, no extra devices: the plain layout the export server's reader
//! handles), and an image past its bound is refused.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use snafu::ResultExt;
use tar::{EntryType, Header};

use crate::apply::{LayerCompression, apply_layer};
use crate::content::ContentStore;
use crate::erofs::{
    BLOCK_BITS, BLOCK_SIZE, ErofsImage, ErofsOptions, FileSource, INCOMPAT_ZERO_PADDING,
    write_image,
};
use crate::error::{IoSnafu, LimitSnafu, Result, TarSnafu, refuse};
use crate::pax::{Attributes, PaxReader};
use crate::recipe::LABEL_NOINLINE;
use crate::tree::{Metadata, StagingTree, join_path, split_path};

/// The most bytes a toolkit's source holds.
pub const TOOLKIT_SOURCE_BYTES: u64 = 64 << 20;
/// The most entries a toolkit's source holds.
pub const TOOLKIT_ENTRIES: u64 = 65_536;
/// The largest toolkit image.
pub const TOOLKIT_IMAGE_BYTES: u64 = 20 << 20;

/// The owner every entry of a toolkit is written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolkitOwner {
    /// The owning user.
    pub uid: u32,
    /// The owning group.
    pub gid: u32,
}

/// The bounds of a toolkit build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolkitBounds {
    /// The most bytes of the source's stream.
    pub source_bytes: u64,
    /// The most entries of the source.
    pub entries: u64,
    /// The largest image.
    pub image_bytes: u64,
}

impl Default for ToolkitBounds {
    fn default() -> Self {
        ToolkitBounds {
            source_bytes: TOOLKIT_SOURCE_BYTES,
            entries: TOOLKIT_ENTRIES,
            image_bytes: TOOLKIT_IMAGE_BYTES,
        }
    }
}

/// What a filter wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FilterStats {
    /// The source's entries written.
    pub entries: u64,
    /// The parents made because no entry named them.
    pub parents_made: u64,
    /// The bytes of file data written.
    pub file_bytes: u64,
}

/// A reader that refuses to read past its bound.
struct Bounded<R> {
    inner: R,
    left: u64,
    limit: u64,
}

impl<R: Read> Read for Bounded<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            // One byte more says whether the source ends at its bound.
            let mut probe = [0u8; 1];
            return match self.inner.read(&mut probe)? {
                0 => Ok(0),
                _ => Err(std::io::Error::other(format!(
                    "the source passes its limit of {} bytes",
                    self.limit
                ))),
            };
        }
        let want = buf
            .len()
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let read = self.inner.read(&mut buf[..want])?;
        self.left -= read as u64;
        Ok(read)
    }
}

/// What a filtered entry is, as the filter remembers its path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    /// A directory that an entry names.
    Directory,
    /// A directory that the filter made for an entry below it. A later entry may name it.
    Made,
    Other,
}

/// The longest path, in bytes, and the most of a name that an error shows.
const PATH_BYTES: usize = 4_095;
const SHOWN_BYTES: usize = 256;

/// A name as an error shows it: a tenant writes it, and it may be of any length.
fn shown(name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    let short = agentrun_error::bounded(&name, SHOWN_BYTES);
    if short.len() < name.len() {
        format!("`{short}`...")
    } else {
        format!("`{short}`")
    }
}

/// Refuses a name that no guest could open: the image would hold it under another one.
fn check_text(name: &[u8]) -> Result<()> {
    let is_long = |part: &[u8]| part.len() > crate::tree::MAX_NAME_BYTES;
    if name.len() > PATH_BYTES || name.split(|&byte| byte == b'/').any(is_long) {
        return refuse(
            "a toolkit entry",
            format!("{}, a name too long", shown(name)),
        );
    }
    if std::str::from_utf8(name).is_err() {
        return refuse(
            "a toolkit entry",
            format!("{}, a name that is not UTF-8", shown(name)),
        );
    }
    Ok(())
}

/// Filters a toolkit source's tar stream from `source` into `sink`, under `bounds`, with every
/// entry owned by `owner`.
pub fn filter_toolkit(
    source: &mut dyn Read,
    sink: &mut dyn Write,
    owner: ToolkitOwner,
    bounds: &ToolkitBounds,
) -> Result<FilterStats> {
    let bounded = Bounded {
        inner: source,
        left: bounds.source_bytes,
        limit: bounds.source_bytes,
    };
    // A toolkit keeps no extended attribute.
    let stream = PaxReader::new(bounded, Attributes::default());
    let mut archive = tar::Archive::new(stream);
    let mut out = tar::Builder::new(sink);
    out.mode(tar::HeaderMode::Deterministic);
    let mut seen: BTreeMap<Vec<u8>, Seen> = BTreeMap::new();
    let mut stats = FilterStats::default();
    for entry in archive.entries().context(TarSnafu)? {
        let mut entry = entry.context(TarSnafu)?;
        let kind = entry.header().entry_type();
        if matches!(
            kind,
            EntryType::XGlobalHeader
                | EntryType::XHeader
                | EntryType::GNULongName
                | EntryType::GNULongLink
        ) {
            continue;
        }
        stats.entries += 1;
        if stats.entries > bounds.entries {
            return LimitSnafu {
                what: "a toolkit's entries",
                limit: bounds.entries,
            }
            .fail();
        }
        let raw = entry.path_bytes().into_owned();
        check_text(&raw)?;
        if raw.first() == Some(&b'/') {
            return refuse("a toolkit entry", "an absolute path");
        }
        if raw.split(|&byte| byte == b'/').any(|part| part == b"..") {
            return refuse("a toolkit entry", "a `..` component");
        }
        let components = split_path(&raw)?;
        // Of a parent too: the entry this filter would make for it reads as a whiteout.
        if components
            .iter()
            .any(|name| name.starts_with(crate::apply::WHITEOUT_PREFIX))
        {
            return refuse("a toolkit entry", "a whiteout's name");
        }
        if components.is_empty() {
            // The root itself: the image's root is the toolkit's.
            continue;
        }
        let path = join_path(&components);
        let named = seen.get(&path).copied();
        // An archive may name a directory after what is in it.
        if named.is_some() && !(named == Some(Seen::Made) && kind == EntryType::Directory) {
            return refuse(
                "a toolkit entry",
                format!("{}, which two entries name", shown(&path)),
            );
        }
        // Each parent: a directory written before, or one this filter makes.
        for depth in 1..components.len() {
            let parent = join_path(&components[..depth]);
            match seen.get(&parent) {
                Some(Seen::Directory | Seen::Made) => {}
                Some(Seen::Other) => {
                    return refuse(
                        "a toolkit entry",
                        format!("{}, below a name that is no directory", shown(&path)),
                    );
                }
                None => {
                    let mut header = Header::new_gnu();
                    header.set_entry_type(EntryType::Directory);
                    header.set_mode(0o755);
                    header.set_uid(u64::from(owner.uid));
                    header.set_gid(u64::from(owner.gid));
                    header.set_mtime(0);
                    header.set_size(0);
                    out.append_data(&mut header, directory_name(&parent), std::io::empty())
                        .context(TarSnafu)?;
                    seen.insert(parent, Seen::Made);
                    stats.parents_made += 1;
                }
            }
        }
        let header = entry.header();
        let mode = header.mode().context(TarSnafu)? & 0o1777;
        let mtime = header.mtime().context(TarSnafu)?;
        let mut written = Header::new_gnu();
        written.set_mode(mode);
        written.set_uid(u64::from(owner.uid));
        written.set_gid(u64::from(owner.gid));
        written.set_mtime(mtime);
        match kind {
            EntryType::Regular | EntryType::Continuous => {
                let size = entry.size();
                written.set_entry_type(EntryType::Regular);
                written.set_size(size);
                out.append_data(&mut written, bytes_path(&path), &mut entry)
                    .context(TarSnafu)?;
                stats.file_bytes += size;
                seen.insert(path, Seen::Other);
            }
            EntryType::Directory => {
                written.set_entry_type(EntryType::Directory);
                written.set_size(0);
                out.append_data(&mut written, directory_name(&path), std::io::empty())
                    .context(TarSnafu)?;
                if named == Some(Seen::Made) {
                    stats.parents_made -= 1;
                }
                seen.insert(path, Seen::Directory);
            }
            EntryType::Symlink => {
                let Some(target) = entry.link_name_bytes().map(|t| t.into_owned()) else {
                    return refuse("a symbolic link", "no target");
                };
                check_text(&target)?;
                written.set_entry_type(EntryType::Symlink);
                written.set_size(0);
                out.append_link(&mut written, bytes_path(&path), bytes_path(&target))
                    .context(TarSnafu)?;
                seen.insert(path, Seen::Other);
            }
            EntryType::Link => {
                let Some(target) = entry.link_name_bytes().map(|t| t.into_owned()) else {
                    return refuse("a hard link", "no target");
                };
                let target = join_path(&split_path(&target)?);
                if seen.get(&target) != Some(&Seen::Other) {
                    return refuse(
                        "a hard link",
                        format!("to {}, a name not written before it", shown(&target)),
                    );
                }
                written.set_entry_type(EntryType::Link);
                written.set_size(0);
                out.append_link(&mut written, bytes_path(&path), bytes_path(&target))
                    .context(TarSnafu)?;
                seen.insert(path, Seen::Other);
            }
            EntryType::Char | EntryType::Block => {
                return refuse("a toolkit entry", "a device node");
            }
            EntryType::Fifo => return refuse("a toolkit entry", "a FIFO"),
            other => {
                return refuse(
                    "a toolkit entry",
                    format!("an entry of tar type {:?}", other.as_byte() as char),
                );
            }
        }
    }
    if !archive.into_inner().met_its_end() {
        return refuse("a toolkit's source", "cut: the archive has no end");
    }
    out.finish().context(TarSnafu)?;
    Ok(stats)
}

/// A path as the tar writer takes it.
fn bytes_path(path: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(path).into_owned())
}

/// A directory's name in a tar stream: its path with a trailing slash.
fn directory_name(path: &[u8]) -> PathBuf {
    let mut name = String::from_utf8_lossy(path).into_owned();
    name.push('/');
    PathBuf::from(name)
}

/// A built toolkit image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolkitBuilt {
    /// The image's path.
    pub path: PathBuf,
    /// The SHA-256 of its bytes, `sha256:<hex>`.
    pub digest: String,
    /// Its size in bytes.
    pub size_bytes: u64,
    /// Its UUID.
    pub uuid: [u8; 16],
}

/// The build of one toolkit image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolkitImage {
    /// The build operation's UUID bytes.
    pub operation: [u8; 16],
    /// The owner of every entry.
    pub owner: ToolkitOwner,
    /// The bounds.
    pub bounds: ToolkitBounds,
}

impl ToolkitImage {
    /// The image's UUID: the UUIDv5 of the operation's UUID bytes in the OID namespace.
    pub fn uuid(&self) -> [u8; 16] {
        *uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, &self.operation).as_bytes()
    }

    /// Filters the source's tar stream from `source` and builds the image at `out`, which must
    /// not exist, with `work` a directory for the build's spill files.
    pub fn build(&self, source: &mut dyn Read, work: &Path, out: &Path) -> Result<ToolkitBuilt> {
        let filtered = work.join("toolkit.tar");
        {
            let file = create_new(&filtered, "create the filtered stream")?;
            let mut sink = BufWriter::with_capacity(1 << 20, file);
            filter_toolkit(source, &mut sink, self.owner, &self.bounds)?;
            sink.flush().context(IoSnafu {
                action: "write the filtered stream",
                path: &filtered,
            })?;
        }
        let mut tree = StagingTree::new(Metadata {
            uid: self.owner.uid,
            gid: self.owner.gid,
            ..Metadata::with_mode(0o755)
        });
        let mut store = ContentStore::create(&work.join("toolkit.content"))?;
        let mut stream = std::fs::File::open(&filtered).context(IoSnafu {
            action: "open the filtered stream",
            path: &filtered,
        })?;
        apply_layer(&mut tree, &mut store, &mut stream, LayerCompression::None)?;
        let options = ErofsOptions {
            uuid: self.uuid(),
            label: LABEL_NOINLINE.as_bytes().to_vec(),
            build_time: 0,
            build_time_nsec: 0,
            devices: Vec::new(),
            pad_to: BLOCK_SIZE,
        };
        {
            let file = create_new(out, "create the toolkit image")?;
            let mut sink = BufWriter::with_capacity(1 << 20, file);
            write_image(&tree, &store, &options, &mut sink, out)?;
            sink.flush().context(IoSnafu {
                action: "write the toolkit image",
                path: out,
            })?;
        }
        let size_bytes = std::fs::metadata(out)
            .context(IoSnafu {
                action: "stat the toolkit image",
                path: out,
            })?
            .len();
        if size_bytes > self.bounds.image_bytes {
            let _ = std::fs::remove_file(out);
            return LimitSnafu {
                what: "a toolkit image",
                limit: self.bounds.image_bytes,
            }
            .fail();
        }
        check_profile(out, &options.uuid)?;
        Ok(ToolkitBuilt {
            path: out.to_path_buf(),
            digest: file_digest(out)?,
            size_bytes,
            uuid: options.uuid,
        })
    }
}

/// Checks a toolkit image's profile: 4,096-byte blocks, no inline data, no extra devices, and
/// its UUID.
fn check_profile(path: &Path, uuid: &[u8; 16]) -> Result<()> {
    let image = ErofsImage::open(FileSource::open(path)?)?;
    let sb = image.superblock();
    let mut wrong = Vec::new();
    if sb.blkszbits != BLOCK_BITS {
        wrong.push("block size");
    }
    if sb.label() != LABEL_NOINLINE.as_bytes() {
        wrong.push("inline data");
    }
    if sb.extra_devices != 0 {
        wrong.push("extra devices");
    }
    // The export server reads a plain layout alone.
    if sb.feature_incompat & !INCOMPAT_ZERO_PADDING != 0 || sb.dirblkbits != 0 {
        wrong.push("layout");
    }
    if &sb.uuid != uuid {
        wrong.push("UUID");
    }
    if wrong.is_empty() {
        Ok(())
    } else {
        refuse("a toolkit image", format!("its {}", wrong.join(", ")))
    }
}

fn create_new(path: &Path, action: &'static str) -> Result<std::fs::File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .context(IoSnafu { action, path })
}

/// The SHA-256 of a file, `sha256:<hex>`.
fn file_digest(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).context(IoSnafu {
        action: "open the toolkit image",
        path,
    })?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let read = file.read(&mut buf).context(IoSnafu {
            action: "read the toolkit image",
            path,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(format!("sha256:{}", hex::encode(hasher.finalize())))
}

/// The names of a filtered stream, for a check that no two entries name one path.
#[cfg(test)]
fn names(stream: &[u8]) -> Vec<String> {
    let mut archive = tar::Archive::new(stream);
    let mut out = Vec::new();
    let mut unique = std::collections::HashSet::new();
    for entry in archive.entries().into_iter().flatten().flatten() {
        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        assert!(unique.insert(name.clone()), "{name} twice");
        out.push(name);
    }
    out
}

#[cfg(test)]
#[path = "toolkit.test.rs"]
mod tests;
