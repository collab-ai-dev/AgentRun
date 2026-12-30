//! Applying OCI image layers, in order, to a staging tree.
//!
//! A layer is a tar stream (plain, gzip or zstd). Each entry lands at its path resolved inside
//! the tree's root; whiteouts (`.wh.<name>`) remove what lower layers hold at `<name>`, and an
//! opaque marker (`.wh..wh..opq`) removes everything lower layers hold under its directory.
//! What the same layer holds is never removed by its own whiteouts. A `..` component, a hard
//! link to a path the tree does not hold, or a parent that is not a directory refuses the image.

use std::collections::{BTreeMap, HashSet};
use std::io::{self, Read};

use base64::Engine as _;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use sha2::{Digest, Sha256};
use snafu::ResultExt;
use tar::EntryType;

use crate::content::ContentStore;
use crate::error::{Result, TarSnafu, refuse};
use crate::pax::{ATTRIBUTES, Attributes, PaxReader, Record};
use crate::tree::{
    FileData, Metadata, Node, NodeId, NodeKind, Place, StagingTree, join_path, split_path,
};

/// The prefix of a whiteout's name.
pub const WHITEOUT_PREFIX: &[u8] = b".wh.";
/// The attribute that makes an overlay directory opaque.
pub const OVERLAY_OPAQUE: &[u8] = b"trusted.overlay.opaque";
/// The name of an opaque marker.
pub const OPAQUE_MARKER: &[u8] = b".wh..wh..opq";
/// The prefix of aufs's own records.
const AUFS_PREFIX: &[u8] = b".wh..wh.";
/// The prefix of an extended attribute overlayfs reads from a lower layer; an image's own are
/// dropped, so no image steers the guest's overlay.
pub const OVERLAY_XATTR_PREFIX: &[u8] = b"trusted.overlay.";

/// How a layer's tar stream is compressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayerCompression {
    /// A plain tar stream.
    None,
    /// gzip, one or more members.
    Gzip,
    /// zstd, one or more frames.
    Zstd,
}

impl LayerCompression {
    /// The compression of a layer of `media_type`, or `None` where it is not a layer media type
    /// this builder applies.
    pub fn from_media_type(media_type: &str) -> Option<Self> {
        match media_type {
            "application/vnd.oci.image.layer.v1.tar"
            | "application/vnd.oci.image.layer.nondistributable.v1.tar"
            | "application/vnd.docker.image.rootfs.diff.tar" => Some(LayerCompression::None),
            "application/vnd.oci.image.layer.v1.tar+gzip"
            | "application/vnd.oci.image.layer.nondistributable.v1.tar+gzip"
            | "application/vnd.docker.image.rootfs.diff.tar.gzip"
            | "application/vnd.docker.image.rootfs.foreign.diff.tar.gzip" => {
                Some(LayerCompression::Gzip)
            }
            "application/vnd.oci.image.layer.v1.tar+zstd"
            | "application/vnd.oci.image.layer.nondistributable.v1.tar+zstd" => {
                Some(LayerCompression::Zstd)
            }
            _ => None,
        }
    }
}

/// What one layer did to the tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayerStats {
    /// Entries applied (whiteouts and markers not counted).
    pub entries: u64,
    /// Whiteouts met.
    pub whiteouts: u64,
    /// Opaque markers met.
    pub opaque_dirs: u64,
    /// Extended attributes left out: overlay attributes and names an EROFS image cannot hold.
    pub dropped_xattrs: u64,
    /// The SHA-256 of the uncompressed tar stream (the layer's diff ID).
    pub diff_id: [u8; 32],
    /// The uncompressed tar stream's length.
    pub tar_bytes: u64,
}

/// A reader that hashes and counts what passes through it.
#[derive(Debug)]
pub struct DigestReader<R> {
    inner: R,
    hasher: Sha256,
    bytes: u64,
}

impl<R: Read> DigestReader<R> {
    /// Wraps `inner`.
    pub fn new(inner: R) -> Self {
        DigestReader {
            inner,
            hasher: Sha256::new(),
            bytes: 0,
        }
    }

    /// The bytes read so far.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Reads what is left, then answers the SHA-256 of everything read and its length.
    pub fn finish(mut self) -> io::Result<([u8; 32], u64)> {
        io::copy(&mut self, &mut io::sink())?;
        Ok((self.hasher.finalize().into(), self.bytes))
    }
}

impl<R: Read> Read for DigestReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.hasher.update(&buf[..n]);
        self.bytes += n as u64;
        Ok(n)
    }
}

/// Applies one layer, read from `reader` with `compression`, to `tree`, storing file data in
/// `store`. The whole stream is read, so the caller's own digest of it covers every byte.
pub fn apply_layer(
    tree: &mut StagingTree,
    store: &mut ContentStore,
    reader: &mut dyn Read,
    compression: LayerCompression,
) -> Result<LayerStats> {
    apply(tree, store, reader, compression, false)
}

/// Applies an overlay layer's own tar stream (a sandbox's change, whose whiteouts are 0/0
/// character devices) to `tree`: as [`apply_layer`], keeping each directory's
/// `trusted.overlay.opaque`, which the layer image carries for the overlay above it.
pub fn apply_overlay_layer(
    tree: &mut StagingTree,
    store: &mut ContentStore,
    reader: &mut dyn Read,
) -> Result<LayerStats> {
    apply(tree, store, reader, LayerCompression::None, true)
}

fn apply(
    tree: &mut StagingTree,
    store: &mut ContentStore,
    reader: &mut dyn Read,
    compression: LayerCompression,
    keep_opaque: bool,
) -> Result<LayerStats> {
    let decoded: Box<dyn Read + '_> = match compression {
        LayerCompression::None => Box::new(reader),
        LayerCompression::Gzip => Box::new(flate2::read::MultiGzDecoder::new(reader)),
        LayerCompression::Zstd => {
            Box::new(zstd::stream::read::Decoder::new(reader).context(TarSnafu)?)
        }
    };
    let attributes = Attributes::default();
    let stream = PaxReader::new(DigestReader::new(decoded), attributes.clone());
    let mut archive = tar::Archive::new(stream);
    let mut layer = Layer {
        tree,
        store,
        touched: HashSet::new(),
        stats: LayerStats::default(),
        keep_opaque,
    };
    for entry in archive.entries().context(TarSnafu)? {
        let mut entry = entry.context(TarSnafu)?;
        layer.apply(&mut entry, attributes.take())?;
    }
    let mut stats = layer.stats;
    let (diff_id, tar_bytes) = archive
        .into_inner()
        .into_inner()
        .finish()
        .context(TarSnafu)?;
    stats.diff_id = diff_id;
    stats.tar_bytes = tar_bytes;
    Ok(stats)
}

/// The metadata of a directory a layer's entry needs and does not name.
fn implied_parent() -> Metadata {
    Metadata::with_mode(0o755)
}

struct Layer<'a> {
    tree: &'a mut StagingTree,
    store: &'a mut ContentStore,
    /// Every path this layer placed, and each of its parents: what its own whiteouts keep.
    touched: HashSet<Vec<u8>>,
    stats: LayerStats,
    /// Whether the stream is an overlay's: a directory keeps `trusted.overlay.opaque`, a whiteout is
    /// a device, and a name that begins as an image's whiteout does is a name.
    keep_opaque: bool,
}

impl Layer<'_> {
    fn touch(&mut self, path: &[u8]) {
        let mut end = path.len();
        loop {
            if !self.touched.insert(path[..end].to_vec()) {
                // Its parents went in with it.
                return;
            }
            match path[..end].iter().rposition(|&b| b == b'/') {
                Some(slash) => end = slash,
                None => return,
            }
        }
    }

    fn apply<R: Read>(
        &mut self,
        entry: &mut tar::Entry<'_, R>,
        attributes: Vec<Record>,
    ) -> Result<()> {
        let kind = entry.header().entry_type();
        if matches!(
            kind,
            EntryType::XGlobalHeader
                | EntryType::XHeader
                | EntryType::GNULongName
                | EntryType::GNULongLink
        ) {
            return Ok(());
        }
        let components = split_path(&entry.path_bytes())?;
        let marks = !self.keep_opaque;
        if marks && components.len() > 1 && components[0].starts_with(AUFS_PREFIX) {
            // An aufs metadata directory (`.wh..wh.plnk`, `.wh..wh.orph`) is no content.
            return Ok(());
        }
        if let Some(last) = components.last()
            && marks
            && last.starts_with(WHITEOUT_PREFIX)
        {
            return self.whiteout(&components);
        }
        let meta = self.metadata(entry, attributes)?;
        if components.is_empty() {
            if kind != EntryType::Directory {
                return refuse("a layer entry", "a root that is not a directory");
            }
            *self.tree.meta_mut(self.tree.root())? = meta;
            self.stats.entries += 1;
            return Ok(());
        }
        let Some(place) = self.tree.place(&components, Some(&implied_parent()))? else {
            return refuse("a layer entry", "a parent that cannot be made");
        };
        let kind = match kind {
            EntryType::Regular | EntryType::Continuous | EntryType::GNUSparse => {
                let size = entry.size();
                let content = self.store.store(entry, size)?;
                NodeKind::File(FileData::Stored(content))
            }
            EntryType::Directory => NodeKind::Directory(BTreeMap::new()),
            EntryType::Symlink => {
                let target = entry.link_name_bytes().map(|t| t.into_owned());
                match target {
                    Some(target) if !target.is_empty() && !target.contains(&0) => {
                        NodeKind::Symlink(target)
                    }
                    _ => return refuse("a symbolic link", "an empty target"),
                }
            }
            EntryType::Link => return self.hard_link(entry, &place),
            EntryType::Char | EntryType::Block => {
                let header = entry.header();
                let major = header.device_major().context(TarSnafu)?.unwrap_or(0);
                let minor = header.device_minor().context(TarSnafu)?.unwrap_or(0);
                if kind == EntryType::Char {
                    NodeKind::CharDevice { major, minor }
                } else {
                    NodeKind::BlockDevice { major, minor }
                }
            }
            EntryType::Fifo => NodeKind::Fifo,
            other => {
                return refuse(
                    "a layer entry",
                    format!("an entry of tar type {:?}", other.as_byte() as char),
                );
            }
        };
        self.tree.put(&place, Node::new(meta, kind))?;
        self.touch(&place.path);
        self.stats.entries += 1;
        Ok(())
    }

    fn hard_link<R: Read>(&mut self, entry: &tar::Entry<'_, R>, place: &Place) -> Result<()> {
        let Some(target) = entry.link_name_bytes() else {
            return refuse("a hard link", "no target");
        };
        let target_components = split_path(&target)?;
        let target_id = self.resolve_existing(&target_components)?;
        let Some(target_id) = target_id else {
            return refuse(
                "a hard link",
                format!(
                    "to `{}`, which the image does not hold",
                    String::from_utf8_lossy(&target)
                ),
            );
        };
        if self.tree.node(target_id)?.kind.is_dir() {
            return refuse("a hard link", "to a directory");
        }
        self.tree.attach(place.dir, &place.name, target_id)?;
        self.touch(&place.path);
        self.stats.entries += 1;
        Ok(())
    }

    /// The entry at `components`, its parents resolved inside the root and its last component
    /// not followed.
    fn resolve_existing(&mut self, components: &[Vec<u8>]) -> Result<Option<NodeId>> {
        if components.is_empty() {
            return Ok(Some(self.tree.root()));
        }
        let Some(place) = self.tree.place(components, None)? else {
            return Ok(None);
        };
        Ok(self.tree.lookup(place.dir, &place.name))
    }

    fn whiteout(&mut self, components: &[Vec<u8>]) -> Result<()> {
        let Some((last, parents)) = components.split_last() else {
            return Ok(());
        };
        let Some((dir, path)) = self.tree.resolve_dir(parents, None)? else {
            // Nothing below holds the parent, so nothing is hidden.
            return Ok(());
        };
        let dir_path = join_path(&path);
        if last.as_slice() == OPAQUE_MARKER {
            self.stats.opaque_dirs += 1;
            self.remove_untouched(dir, &dir_path)?;
            if !dir_path.is_empty() {
                self.touch(&dir_path);
            }
            return Ok(());
        }
        let name = &last[WHITEOUT_PREFIX.len()..];
        if last.starts_with(AUFS_PREFIX) {
            // Another `.wh..wh.` name is an aufs record, not a whiteout.
            return Ok(());
        }
        if name.is_empty() || name == b"." || name == b".." {
            return refuse("a whiteout", "of no name");
        }
        self.stats.whiteouts += 1;
        let mut full = dir_path;
        if !full.is_empty() {
            full.push(b'/');
        }
        full.extend_from_slice(name);
        if self.touched.contains(&full) {
            return Ok(());
        }
        self.tree.detach(dir, name)
    }

    /// Removes everything under `dir` this layer did not place.
    fn remove_untouched(&mut self, dir: NodeId, dir_path: &[u8]) -> Result<()> {
        let mut pending = vec![(dir, dir_path.to_vec())];
        while let Some((dir, dir_path)) = pending.pop() {
            let entries: Vec<(Vec<u8>, NodeId)> = match self.tree.entries_of(dir) {
                Some(entries) => entries.iter().map(|(n, id)| (n.clone(), *id)).collect(),
                None => continue,
            };
            for (name, id) in entries {
                let mut path = dir_path.clone();
                if !path.is_empty() {
                    path.push(b'/');
                }
                path.extend_from_slice(&name);
                if !self.touched.contains(&path) {
                    self.tree.detach(dir, &name)?;
                } else if self.tree.node(id)?.kind.is_dir() {
                    pending.push((id, path));
                }
            }
        }
        Ok(())
    }

    fn metadata<R: Read>(
        &mut self,
        entry: &mut tar::Entry<'_, R>,
        attributes: Vec<Record>,
    ) -> Result<Metadata> {
        let header = entry.header();
        let mode = header.mode().context(TarSnafu)?;
        let uid = header.uid().context(TarSnafu)?;
        let gid = header.gid().context(TarSnafu)?;
        let mut mtime = i64::try_from(header.mtime().context(TarSnafu)?).unwrap_or(i64::MAX);
        let mut mtime_nsec = 0;
        let (Ok(uid), Ok(gid)) = (u32::try_from(uid), u32::try_from(gid)) else {
            return refuse("a layer entry", "an owner past 2^32");
        };
        if let Some(extensions) = entry.pax_extensions().context(TarSnafu)? {
            for extension in extensions {
                let extension = extension.context(TarSnafu)?;
                if extension.key_bytes() == b"mtime"
                    && let Some((s, ns)) = parse_pax_time(extension.value_bytes())
                {
                    mtime = s;
                    mtime_nsec = ns;
                }
            }
        }
        let mut xattrs = BTreeMap::new();
        let [plain, encoded] = ATTRIBUTES;
        for (key, value) in attributes {
            if let Some(name) = key.strip_prefix(plain) {
                self.xattr(&mut xattrs, name.to_vec(), value);
            } else if let Some(name) = key.strip_prefix(encoded) {
                match (percent_decode(name), libarchive_value(&value)) {
                    (Some(name), Some(value)) => self.xattr(&mut xattrs, name, value),
                    _ => self.stats.dropped_xattrs += 1,
                }
            }
        }
        Ok(Metadata {
            mode: (mode & 0o7777) as u16,
            uid,
            gid,
            mtime,
            mtime_nsec,
            xattrs,
        })
    }

    fn xattr(&mut self, xattrs: &mut BTreeMap<Vec<u8>, Vec<u8>>, name: Vec<u8>, value: Vec<u8>) {
        let kept_opaque = self.keep_opaque && name == OVERLAY_OPAQUE;
        if (name.starts_with(OVERLAY_XATTR_PREFIX) && !kept_opaque)
            || !representable_xattr(&name, &value)
        {
            self.stats.dropped_xattrs += 1;
            return;
        }
        xattrs.insert(name, value);
    }
}

/// Whether an EROFS image can hold the extended attribute: a name under `user.`, `trusted.` or
/// `security.` (or a POSIX ACL's name) whose suffix fits a byte, and a value that fits 16 bits. An
/// ACL is one in the form that the kernel's calls show: it answers every permission check of a
/// file whose ACL has another form with an I/O error.
pub fn representable_xattr(name: &[u8], value: &[u8]) -> bool {
    if value.len() > usize::from(u16::MAX) {
        return false;
    }
    if name == b"system.posix_acl_access" || name == b"system.posix_acl_default" {
        return is_shown_acl(value);
    }
    [&b"user."[..], b"trusted.", b"security."]
        .iter()
        .any(|prefix| {
            name.strip_prefix(*prefix)
                .is_some_and(|suffix| !suffix.is_empty() && suffix.len() <= 255)
        })
}

/// Whether `value` is an ACL of version 2: the version, then 8 bytes for each entry.
fn is_shown_acl(value: &[u8]) -> bool {
    value
        .split_first_chunk::<4>()
        .is_some_and(|(version, entries)| {
            u32::from_le_bytes(*version) == 2 && entries.len() % 8 == 0
        })
}

/// Parses a PAX time, `[-]seconds[.fraction]`.
fn parse_pax_time(value: &[u8]) -> Option<(i64, u32)> {
    let text = std::str::from_utf8(value).ok()?.trim();
    let (negative, text) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds: i64 = whole.parse().ok()?;
    let mut nanos: u32 = 0;
    for (i, digit) in fraction.bytes().take(9).enumerate() {
        nanos += u32::from(digit - b'0') * 10u32.pow(8 - i as u32);
    }
    if !negative {
        return Some((seconds, nanos));
    }
    if nanos == 0 {
        Some((-seconds, 0))
    } else {
        Some((-seconds - 1, 1_000_000_000 - nanos))
    }
}

/// Decodes libarchive's percent-encoded attribute name.
fn percent_decode(name: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(name.len());
    let mut i = 0;
    while i < name.len() {
        if name[i] == b'%' {
            let hex = name.get(i + 1..i + 3)?;
            let text = std::str::from_utf8(hex).ok()?;
            out.push(u8::from_str_radix(text, 16).ok()?);
            i += 3;
        } else {
            out.push(name[i]);
            i += 1;
        }
    }
    Some(out)
}

/// Decodes libarchive's base64 attribute value, padded or not.
fn libarchive_value(value: &[u8]) -> Option<Vec<u8>> {
    const ENGINE: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    ENGINE.decode(value).ok()
}

#[cfg(test)]
#[path = "apply.test.rs"]
mod tests;
