//! A layer from a sandbox: what a sandbox wrote over its overlay root, read in user space from
//! its disk's ext4 and its template version's EROFS layers with no mount, as the tar stream the
//! next version's layer is built from, and the tar stream of its direct subtrees, which the
//! next version's writable disk is built from.
//!
//! The disk holds `upper/` (the overlay's upper directory: the guest's changes), `work/` and
//! `direct/`. Each path of `upper/` is resolved as overlayfs resolves it:
//!
//! | In `upper/` | In the layer |
//! |---|---|
//! | A character device 0/0 | A whiteout (a 0/0 character device) |
//! | A directory with `trusted.overlay.opaque=y` | An opaque directory |
//! | A file with `trusted.overlay.metacopy` | The file, whole, with its data from the version |
//! | A directory with `trusted.overlay.redirect` | The directory, whole and opaque, from the version |
//! | A copied-up file whose lower inode has other names | Each name the guest still sees, linked to the copy |
//! | Any other entry | The entry and its attributes, without `trusted.overlay.*` |
//!
//! Names of one disk inode keep their link: the second name is a hard link to the first. A file
//! copied up (it carries `trusted.overlay.origin`, or is a metadata copy) from a version's file of
//! several names takes each other name the merged view still shows (no upper entry at it, no upper
//! ancestor of it opaque, redirected or no directory) as a hard link to the copy, after the walk,
//! each parent the layer does not name yet written with the version's attributes. The encode is
//! bounded by the disk's inode count and size and by its own bounds.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use agentrun_layer_codec::ByteSource;
use snafu::ResultExt;
use tar::{EntryType, Header};

use crate::apply::{OVERLAY_OPAQUE, OVERLAY_XATTR_PREFIX};
use crate::erofs::{ErofsImage, Inode as ErofsInode};
use crate::error::{LimitSnafu, Result, TarSnafu, refuse};
use crate::ext4read::{Ext4Inode, Ext4Reader};
use crate::tree::{S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFMT, S_IFREG};

/// `trusted.overlay.metacopy`: the upper file holds metadata only.
const METACOPY: &[u8] = b"trusted.overlay.metacopy";
/// `trusted.overlay.redirect`: the upper directory or file stands for another lower path.
const REDIRECT: &[u8] = b"trusted.overlay.redirect";
/// `trusted.overlay.origin`: the upper file was copied up from a lower one.
const ORIGIN: &[u8] = b"trusted.overlay.origin";
/// The most bytes of one file the encode reads at once.
const PIECE: usize = 1 << 20;
/// The longest symbolic link target.
const MAX_LINK: u64 = 4096;

/// The bounds of an encode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxLayerBounds {
    /// The most entries of both streams.
    pub entries: u64,
    /// The most bytes of file data of both streams.
    pub bytes: u64,
}

impl Default for SandboxLayerBounds {
    fn default() -> Self {
        SandboxLayerBounds {
            entries: 4 << 20,
            bytes: 1 << 40,
        }
    }
}

/// What an encode wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SandboxLayerStats {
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

/// The encode of a sandbox's disk cut as a layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SandboxLayer {
    /// The bounds.
    pub bounds: SandboxLayerBounds,
}

/// The attributes an entry carries into a stream.
struct Attrs {
    mode: u16,
    uid: u32,
    gid: u32,
    mtime: i64,
    mtime_nsec: u32,
    xattrs: BTreeMap<Vec<u8>, Vec<u8>>,
}

impl Attrs {
    fn of(inode: &Ext4Inode, xattrs: BTreeMap<Vec<u8>, Vec<u8>>) -> Self {
        Attrs {
            mode: inode.mode,
            uid: inode.uid,
            gid: inode.gid,
            mtime: inode.mtime,
            mtime_nsec: inode.mtime_nsec,
            xattrs,
        }
    }

    fn of_lower(inode: &ErofsInode, xattrs: Vec<(Vec<u8>, Vec<u8>)>) -> Self {
        Attrs {
            mode: inode.mode,
            uid: inode.uid,
            gid: inode.gid,
            mtime: inode.mtime,
            mtime_nsec: inode.mtime_nsec,
            xattrs: xattrs.into_iter().collect(),
        }
    }
}

/// The attributes a layer keeps: none of `trusted.overlay.*` but, where asked, the opaque
/// marker.
fn plain_xattrs(xattrs: &BTreeMap<Vec<u8>, Vec<u8>>, opaque: bool) -> BTreeMap<Vec<u8>, Vec<u8>> {
    let mut kept: BTreeMap<Vec<u8>, Vec<u8>> = xattrs
        .iter()
        .filter(|(name, _)| !name.starts_with(OVERLAY_XATTR_PREFIX))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    if opaque {
        kept.insert(OVERLAY_OPAQUE.to_vec(), b"y".to_vec());
    }
    kept
}

/// A tar writer that counts against the encode's bounds.
struct Stream<'a> {
    out: tar::Builder<&'a mut dyn Write>,
    entries: u64,
    bytes: u64,
}

impl Stream<'_> {
    fn count(&mut self, bounds: &SandboxLayerBounds, bytes: u64) -> Result<()> {
        self.entries += 1;
        self.bytes += bytes;
        if self.entries > bounds.entries {
            return LimitSnafu {
                what: "a sandbox layer's entries",
                limit: bounds.entries,
            }
            .fail();
        }
        if self.bytes > bounds.bytes {
            return LimitSnafu {
                what: "a sandbox layer's bytes",
                limit: bounds.bytes,
            }
            .fail();
        }
        Ok(())
    }

    /// Writes the PAX record of an entry's nanoseconds and attributes, where it has any.
    fn pax(&mut self, attrs: &Attrs) -> Result<()> {
        let mut records = Vec::new();
        if attrs.mtime_nsec != 0 {
            pax_record(
                &mut records,
                b"mtime",
                format!("{}.{:09}", attrs.mtime, attrs.mtime_nsec).as_bytes(),
            );
        }
        for (name, value) in &attrs.xattrs {
            let mut key = b"SCHILY.xattr.".to_vec();
            key.extend_from_slice(name);
            pax_record(&mut records, &key, value);
        }
        if records.is_empty() {
            return Ok(());
        }
        let mut header = Header::new_ustar();
        header.set_entry_type(EntryType::XHeader);
        header.set_size(records.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        self.out.append(&header, &records[..]).context(TarSnafu)
    }

    fn header(attrs: &Attrs, kind: EntryType, size: u64) -> Header {
        let mut header = Header::new_gnu();
        header.set_entry_type(kind);
        header.set_mode(u32::from(attrs.mode & 0o7777));
        header.set_uid(u64::from(attrs.uid));
        header.set_gid(u64::from(attrs.gid));
        header.set_mtime(u64::try_from(attrs.mtime).unwrap_or(0));
        header.set_size(size);
        header
    }

    fn put(
        &mut self,
        path: &[u8],
        attrs: &Attrs,
        kind: EntryType,
        data: &mut dyn Read,
        size: u64,
    ) -> Result<()> {
        self.pax(attrs)?;
        let mut header = Self::header(attrs, kind, size);
        let name = if kind == EntryType::Directory {
            let mut name = path.to_vec();
            name.push(b'/');
            name
        } else {
            path.to_vec()
        };
        self.out
            .append_data(&mut header, Path::new(OsStr::from_bytes(&name)), data)
            .context(TarSnafu)
    }

    fn put_link(
        &mut self,
        path: &[u8],
        attrs: &Attrs,
        kind: EntryType,
        target: &[u8],
    ) -> Result<()> {
        self.pax(attrs)?;
        let mut header = Self::header(attrs, kind, 0);
        self.out
            .append_link(
                &mut header,
                Path::new(OsStr::from_bytes(path)),
                Path::new(OsStr::from_bytes(target)),
            )
            .context(TarSnafu)
    }

    fn put_device(
        &mut self,
        path: &[u8],
        attrs: &Attrs,
        kind: EntryType,
        major: u32,
        minor: u32,
    ) -> Result<()> {
        self.pax(attrs)?;
        let mut header = Self::header(attrs, kind, 0);
        header.set_device_major(major).context(TarSnafu)?;
        header.set_device_minor(minor).context(TarSnafu)?;
        self.out
            .append_data(
                &mut header,
                Path::new(OsStr::from_bytes(path)),
                std::io::empty(),
            )
            .context(TarSnafu)
    }
}

/// Appends one PAX record, `<length> <key>=<value>\n`, its length counting itself.
fn pax_record(out: &mut Vec<u8>, key: &[u8], value: &[u8]) {
    let body = key.len() + value.len() + 3;
    let mut length = body + 1;
    while length != body + length.to_string().len() {
        length = body + length.to_string().len();
    }
    out.extend_from_slice(length.to_string().as_bytes());
    out.push(b' ');
    out.extend_from_slice(key);
    out.push(b'=');
    out.extend_from_slice(value);
    out.push(b'\n');
}

fn join(parent: &[u8], name: &[u8]) -> Vec<u8> {
    if parent.is_empty() {
        name.to_vec()
    } else {
        let mut path = parent.to_vec();
        path.push(b'/');
        path.extend_from_slice(name);
        path
    }
}

/// The version's layers, top first, looked up as overlayfs merges them.
struct Lowers<'a, L> {
    layers: &'a [ErofsImage<L>],
}

impl<L: ByteSource> Lowers<'_, L> {
    /// The inode the merged view shows at `path` (components), and its layer; none where no
    /// layer holds it or a whiteout hides it.
    fn lookup(&self, path: &[Vec<u8>]) -> Result<Option<(usize, ErofsInode)>> {
        'layers: for (index, layer) in self.layers.iter().enumerate() {
            let mut inode = layer.root()?;
            for (depth, name) in path.iter().enumerate() {
                if !inode.is_dir() {
                    continue 'layers;
                }
                let found = layer
                    .read_dir(&inode)?
                    .into_iter()
                    .find(|e| &e.name == name);
                let Some(entry) = found else {
                    if self.opaque(layer, &inode)? {
                        return Ok(None);
                    }
                    continue 'layers;
                };
                inode = layer.inode(entry.nid)?;
                if is_whiteout(&inode) {
                    return Ok(None);
                }
                if depth + 1 < path.len() && inode.is_dir() && self.opaque(layer, &inode)? {
                    // Nothing below this layer shows under an opaque directory.
                    let rest = &path[depth + 1..];
                    return Ok(lookup_in(layer, inode, rest)?.map(|found| (index, found)));
                }
            }
            return Ok(Some((index, inode)));
        }
        Ok(None)
    }

    fn opaque(&self, layer: &ErofsImage<L>, inode: &ErofsInode) -> Result<bool> {
        Ok(layer
            .xattrs(inode)?
            .iter()
            .any(|(name, value)| name == OVERLAY_OPAQUE && value == b"y"))
    }

    /// The names the merged view shows in the directory at `path`, each with its layer and
    /// inode.
    fn list(&self, path: &[Vec<u8>]) -> Result<BTreeMap<Vec<u8>, (usize, ErofsInode)>> {
        let mut out: BTreeMap<Vec<u8>, (usize, ErofsInode)> = BTreeMap::new();
        let mut hidden: std::collections::BTreeSet<Vec<u8>> = std::collections::BTreeSet::new();
        for (index, layer) in self.layers.iter().enumerate() {
            let Some(dir) = lookup_in(layer, layer.root()?, path)? else {
                continue;
            };
            if !dir.is_dir() {
                break;
            }
            for entry in layer.read_dir(&dir)? {
                if entry.name == b"." || entry.name == b".." {
                    continue;
                }
                if out.contains_key(&entry.name) || hidden.contains(&entry.name) {
                    continue;
                }
                let inode = layer.inode(entry.nid)?;
                if is_whiteout(&inode) {
                    hidden.insert(entry.name);
                } else {
                    out.insert(entry.name, (index, inode));
                }
            }
            if self.opaque(layer, &dir)? {
                break;
            }
        }
        Ok(out)
    }
}

fn lookup_in<L: ByteSource>(
    layer: &ErofsImage<L>,
    mut inode: ErofsInode,
    path: &[Vec<u8>],
) -> Result<Option<ErofsInode>> {
    for name in path {
        if !inode.is_dir() {
            return Ok(None);
        }
        let Some(entry) = layer
            .read_dir(&inode)?
            .into_iter()
            .find(|e| &e.name == name)
        else {
            return Ok(None);
        };
        inode = layer.inode(entry.nid)?;
        if is_whiteout(&inode) {
            return Ok(None);
        }
    }
    Ok(Some(inode))
}

fn is_whiteout(inode: &ErofsInode) -> bool {
    inode.mode & S_IFMT == S_IFCHR && inode.raw == 0
}

fn components(path: &[u8]) -> Vec<Vec<u8>> {
    path.split(|&b| b == b'/')
        .filter(|part| !part.is_empty() && *part != b".")
        .map(<[u8]>::to_vec)
        .collect()
}

impl SandboxLayer {
    /// Encodes the change `disk` holds over `lowers` (the version's layers, top first) into
    /// `layer`, and the disk's direct subtrees, with empty `upper/` and `work/` carrying the
    /// attributes of the guest's `/`, into `direct`.
    pub fn encode<S: ByteSource, L: ByteSource>(
        &self,
        disk: &Ext4Reader<S>,
        lowers: &[ErofsImage<L>],
        layer: &mut dyn Write,
        direct: &mut dyn Write,
    ) -> Result<SandboxLayerStats> {
        let root = disk.root()?;
        let top = disk.read_dir(&root)?;
        let find = |name: &[u8]| top.iter().find(|e| e.name == name).map(|e| e.ino);
        let Some(upper_ino) = find(b"upper") else {
            return refuse(
                "a sandbox's disk",
                "no `upper/` directory: not an overlay root",
            );
        };
        let upper = disk.inode(upper_ino)?;
        if !upper.is_dir() {
            return refuse("a sandbox's disk", "an `upper` that is no directory");
        }
        let lowers = Lowers { layers: lowers };
        let mut stats = SandboxLayerStats::default();
        {
            let mut stream = Stream {
                out: tar::Builder::new(layer),
                entries: 0,
                bytes: 0,
            };
            let mut walk = Walk {
                disk,
                lowers: &lowers,
                bounds: &self.bounds,
                stream: &mut stream,
                stats: &mut stats,
                links: HashMap::new(),
                upper: upper.clone(),
                emitted: HashSet::new(),
                copied: Vec::new(),
            };
            walk.upper_dir(&upper, &[])?;
            walk.link_lower_names()?;
            stats.layer_entries = stream.entries;
            stats.layer_bytes = stream.bytes;
            stream.out.finish().context(TarSnafu)?;
        }
        let mut stream = Stream {
            out: tar::Builder::new(direct),
            entries: 0,
            bytes: 0,
        };
        let root_attrs = Attrs::of(&upper, plain_xattrs(&disk.xattrs(&upper)?, false));
        stream.count(&self.bounds, 0)?;
        stream.put(
            b"upper",
            &root_attrs,
            EntryType::Directory,
            &mut std::io::empty(),
            0,
        )?;
        let plain = Attrs {
            mode: S_IFDIR | 0o755,
            uid: 0,
            gid: 0,
            mtime: 0,
            mtime_nsec: 0,
            xattrs: BTreeMap::new(),
        };
        stream.count(&self.bounds, 0)?;
        stream.put(
            b"work",
            &plain,
            EntryType::Directory,
            &mut std::io::empty(),
            0,
        )?;
        if let Some(direct_ino) = find(b"direct") {
            let inode = disk.inode(direct_ino)?;
            let mut links = HashMap::new();
            copy_tree(
                disk,
                &self.bounds,
                &mut stream,
                &inode,
                b"direct",
                &mut links,
            )?;
        } else {
            stream.count(&self.bounds, 0)?;
            stream.put(
                b"direct",
                &plain,
                EntryType::Directory,
                &mut std::io::empty(),
                0,
            )?;
        }
        stats.direct_entries = stream.entries;
        stream.out.finish().context(TarSnafu)?;
        Ok(stats)
    }
}

/// The walk of `upper/`.
struct Walk<'a, 'w, S, L> {
    disk: &'a Ext4Reader<S>,
    lowers: &'a Lowers<'a, L>,
    bounds: &'a SandboxLayerBounds,
    stream: &'a mut Stream<'w>,
    stats: &'a mut SandboxLayerStats,
    /// The first path of each disk inode with more than one name.
    links: HashMap<u32, Vec<u8>>,
    /// `upper/`.
    upper: Ext4Inode,
    /// Every path the layer names so far.
    emitted: HashSet<Vec<u8>>,
    /// Each copy of a version's file of several names: the copy's path and the version's
    /// file (its layer and node).
    copied: Vec<(Vec<u8>, (usize, u64))>,
}

impl<S: ByteSource, L: ByteSource> Walk<'_, '_, S, L> {
    /// Each entry of the upper directory `dir` at `path`.
    fn upper_dir(&mut self, dir: &Ext4Inode, path: &[u8]) -> Result<()> {
        for entry in self.disk.read_dir(dir)? {
            let child = join(path, &entry.name);
            let inode = self.disk.inode(entry.ino)?;
            self.upper_entry(&inode, &child)?;
        }
        Ok(())
    }

    fn upper_entry(&mut self, inode: &Ext4Inode, path: &[u8]) -> Result<()> {
        self.emitted.insert(path.to_vec());
        let xattrs = self.disk.xattrs(inode)?;
        match inode.kind() {
            S_IFCHR if inode.device() == (0, 0) => {
                self.stream.count(self.bounds, 0)?;
                self.stats.whiteouts += 1;
                let attrs = Attrs::of(inode, BTreeMap::new());
                self.stream.put_device(path, &attrs, EntryType::Char, 0, 0)
            }
            S_IFDIR => {
                let redirect = xattrs.get(REDIRECT).cloned();
                let opaque = redirect.is_some()
                    || xattrs
                        .get(OVERLAY_OPAQUE)
                        .is_some_and(|value| value == b"y");
                if opaque {
                    self.stats.opaque_dirs += 1;
                }
                let attrs = Attrs::of(inode, plain_xattrs(&xattrs, opaque));
                self.stream.count(self.bounds, 0)?;
                self.stream
                    .put(path, &attrs, EntryType::Directory, &mut std::io::empty(), 0)?;
                if let Some(target) = redirect {
                    // The directory whole: what the version shows at its old path, then the
                    // upper's own entries over it.
                    let from = redirect_path(&target, path);
                    let ours: std::collections::BTreeSet<Vec<u8>> = self
                        .disk
                        .read_dir(inode)?
                        .into_iter()
                        .map(|e| e.name)
                        .collect();
                    for (name, (layer, lower)) in self.lowers.list(&from)? {
                        if ours.contains(&name) {
                            continue;
                        }
                        let mut lower_path = from.clone();
                        lower_path.push(name.clone());
                        self.lower_tree(layer, &lower, &join(path, &name), &lower_path)?;
                    }
                }
                self.upper_dir(inode, path)
            }
            S_IFREG => {
                if inode.links > 1 {
                    if let Some(first) = self.links.get(&inode.ino).cloned() {
                        self.stream.count(self.bounds, 0)?;
                        let attrs = Attrs::of(inode, BTreeMap::new());
                        return self.stream.put_link(path, &attrs, EntryType::Link, &first);
                    }
                    self.links.insert(inode.ino, path.to_vec());
                }
                let attrs = Attrs::of(inode, plain_xattrs(&xattrs, false));
                if xattrs.contains_key(METACOPY) {
                    self.stats.metacopies += 1;
                    let from = match xattrs.get(REDIRECT) {
                        Some(target) => redirect_path(target, path),
                        None => components(path),
                    };
                    let Some((layer, lower)) = self.lowers.lookup(&from)? else {
                        return refuse(
                            "a sandbox layer",
                            format!(
                                "`{}` copies metadata of a file the version does not hold",
                                String::from_utf8_lossy(path)
                            ),
                        );
                    };
                    if lower.nlink > 1 {
                        self.copied.push((path.to_vec(), (layer, lower.nid)));
                    }
                    return self.lower_file(layer, &lower, path, &attrs);
                }
                if xattrs.contains_key(ORIGIN) {
                    let from = match xattrs.get(REDIRECT) {
                        Some(target) => redirect_path(target, path),
                        None => components(path),
                    };
                    if let Some((layer, lower)) = self.lowers.lookup(&from)?
                        && lower.mode & S_IFMT == S_IFREG
                        && lower.nlink > 1
                    {
                        self.copied.push((path.to_vec(), (layer, lower.nid)));
                    }
                }
                self.stream.count(self.bounds, inode.size)?;
                let extents = self.disk.extents(inode)?;
                let mut reader = Ext4File {
                    disk: self.disk,
                    inode,
                    extents: &extents,
                    at: 0,
                    error: None,
                };
                let put =
                    self.stream
                        .put(path, &attrs, EntryType::Regular, &mut reader, inode.size);
                match reader.error {
                    Some(error) => Err(error),
                    None => put,
                }
            }
            _ => {
                let attrs = Attrs::of(inode, plain_xattrs(&xattrs, false));
                other_entry(self.disk, self.bounds, self.stream, inode, path, &attrs)
            }
        }
    }

    /// Links each other name of a copied-up file's version inode that the merged view still
    /// shows to the copy.
    fn link_lower_names(&mut self) -> Result<()> {
        if self.copied.is_empty() {
            return Ok(());
        }
        let wanted: HashSet<(usize, u64)> = self.copied.iter().map(|(_, key)| *key).collect();
        let mut names: HashMap<(usize, u64), Vec<Vec<Vec<u8>>>> = HashMap::new();
        let mut visited = 0u64;
        let mut pending: Vec<Vec<Vec<u8>>> = vec![Vec::new()];
        while let Some(dir) = pending.pop() {
            for (name, (layer, inode)) in self.lowers.list(&dir)? {
                visited += 1;
                if visited > self.bounds.entries {
                    return LimitSnafu {
                        what: "a sandbox layer's walk of the version",
                        limit: self.bounds.entries,
                    }
                    .fail();
                }
                let mut path = dir.clone();
                path.push(name);
                if inode.is_dir() {
                    pending.push(path);
                } else if wanted.contains(&(layer, inode.nid)) {
                    names.entry((layer, inode.nid)).or_default().push(path);
                }
            }
        }
        let copied = std::mem::take(&mut self.copied);
        for (copy, key) in copied {
            let Some(others) = names.get(&key) else {
                continue;
            };
            for other in others {
                let joined = other.join(&b'/');
                if joined == copy || self.emitted.contains(&joined) || !self.lower_shows(other)? {
                    continue;
                }
                self.lower_parents(other)?;
                let (layer, nid) = key;
                let lower = self.lowers.layers[layer].inode(nid)?;
                let attrs = Attrs::of_lower(&lower, Vec::new());
                self.stream.count(self.bounds, 0)?;
                self.stream
                    .put_link(&joined, &attrs, EntryType::Link, &copy)?;
                self.emitted.insert(joined);
            }
        }
        Ok(())
    }

    /// Whether the merged view still shows the version's name `path`: no upper entry at it,
    /// and every upper ancestor of it a plain directory (not opaque, not redirected).
    fn lower_shows(&self, path: &[Vec<u8>]) -> Result<bool> {
        let mut dir = self.upper.clone();
        for (depth, name) in path.iter().enumerate() {
            let Some(entry) = self
                .disk
                .read_dir(&dir)?
                .into_iter()
                .find(|entry| &entry.name == name)
            else {
                return Ok(true);
            };
            if depth + 1 == path.len() {
                return Ok(false);
            }
            let inode = self.disk.inode(entry.ino)?;
            if !inode.is_dir() {
                return Ok(false);
            }
            let xattrs = self.disk.xattrs(&inode)?;
            if xattrs.contains_key(REDIRECT)
                || xattrs
                    .get(OVERLAY_OPAQUE)
                    .is_some_and(|value| value == b"y")
            {
                return Ok(false);
            }
            dir = inode;
        }
        Ok(true)
    }

    /// Writes each parent of `path` the layer does not name yet, with the version's
    /// attributes.
    fn lower_parents(&mut self, path: &[Vec<u8>]) -> Result<()> {
        for depth in 1..path.len() {
            let parent = &path[..depth];
            let joined = parent.join(&b'/');
            if self.emitted.contains(&joined) {
                continue;
            }
            let Some((layer, inode)) = self.lowers.lookup(parent)? else {
                return refuse(
                    "a sandbox layer",
                    "a name of the version under no directory of the version",
                );
            };
            let image = &self.lowers.layers[layer];
            let attrs = Attrs::of_lower(&inode, image.xattrs(&inode)?);
            let attrs = Attrs {
                xattrs: plain_xattrs(&attrs.xattrs, false),
                ..attrs
            };
            self.stream.count(self.bounds, 0)?;
            self.stream.put(
                &joined,
                &attrs,
                EntryType::Directory,
                &mut std::io::empty(),
                0,
            )?;
            self.emitted.insert(joined);
        }
        Ok(())
    }

    /// A file of the version, whole, under `path` with `attrs`.
    fn lower_file(
        &mut self,
        layer: usize,
        lower: &ErofsInode,
        path: &[u8],
        attrs: &Attrs,
    ) -> Result<()> {
        if lower.mode & S_IFMT != S_IFREG {
            return refuse("a sandbox layer", "a metadata copy of no regular file");
        }
        self.stream.count(self.bounds, lower.size)?;
        let image = &self.lowers.layers[layer];
        let mut reader = ErofsFile {
            image,
            inode: lower,
            at: 0,
            error: None,
        };
        let put = self
            .stream
            .put(path, attrs, EntryType::Regular, &mut reader, lower.size);
        match reader.error {
            Some(error) => Err(error),
            None => put,
        }
    }

    /// A tree of the version, whole, under `path`.
    fn lower_tree(
        &mut self,
        layer: usize,
        lower: &ErofsInode,
        path: &[u8],
        lower_path: &[Vec<u8>],
    ) -> Result<()> {
        self.emitted.insert(path.to_vec());
        let image = &self.lowers.layers[layer];
        let attrs = Attrs::of_lower(lower, image.xattrs(lower)?);
        let attrs = Attrs {
            xattrs: plain_xattrs(&attrs.xattrs, false),
            ..attrs
        };
        match lower.mode & S_IFMT {
            S_IFREG => self.lower_file(layer, lower, path, &attrs),
            S_IFDIR => {
                self.stream.count(self.bounds, 0)?;
                self.stream
                    .put(path, &attrs, EntryType::Directory, &mut std::io::empty(), 0)?;
                for (name, (child_layer, child)) in self.lowers.list(lower_path)? {
                    let mut child_path = lower_path.to_vec();
                    child_path.push(name.clone());
                    self.lower_tree(child_layer, &child, &join(path, &name), &child_path)?;
                }
                Ok(())
            }
            S_IFLNK => {
                self.stream.count(self.bounds, 0)?;
                let target = image.read_all(lower, MAX_LINK)?;
                self.stream
                    .put_link(path, &attrs, EntryType::Symlink, &target)
            }
            S_IFIFO => {
                self.stream.count(self.bounds, 0)?;
                self.stream
                    .put(path, &attrs, EntryType::Fifo, &mut std::io::empty(), 0)
            }
            kind @ (S_IFCHR | S_IFBLK) => {
                self.stream.count(self.bounds, 0)?;
                let (major, minor) = crate::erofs::decode_rdev(lower.raw);
                let entry = if kind == S_IFCHR {
                    EntryType::Char
                } else {
                    EntryType::Block
                };
                self.stream.put_device(path, &attrs, entry, major, minor)
            }
            // A socket has no tar form.
            _ => Ok(()),
        }
    }
}

/// The lower path a redirect names: absolute from the root, or relative to the entry's parent.
fn redirect_path(target: &[u8], path: &[u8]) -> Vec<Vec<u8>> {
    if target.first() == Some(&b'/') {
        return components(target);
    }
    let mut parent = components(path);
    parent.pop();
    parent.extend(components(target));
    parent
}

/// A symbolic link, a FIFO or a device of the disk.
fn other_entry<S: ByteSource>(
    disk: &Ext4Reader<S>,
    bounds: &SandboxLayerBounds,
    stream: &mut Stream<'_>,
    inode: &Ext4Inode,
    path: &[u8],
    attrs: &Attrs,
) -> Result<()> {
    match inode.kind() {
        S_IFLNK => {
            stream.count(bounds, 0)?;
            let target = disk.read_link(inode)?;
            stream.put_link(path, attrs, EntryType::Symlink, &target)
        }
        S_IFIFO => {
            stream.count(bounds, 0)?;
            stream.put(path, attrs, EntryType::Fifo, &mut std::io::empty(), 0)
        }
        kind @ (S_IFCHR | S_IFBLK) => {
            stream.count(bounds, 0)?;
            let (major, minor) = inode.device();
            let entry = if kind == S_IFCHR {
                EntryType::Char
            } else {
                EntryType::Block
            };
            stream.put_device(path, attrs, entry, major, minor)
        }
        // A socket has no tar form.
        _ => Ok(()),
    }
}

/// A tree of the disk, whole, with its attributes.
fn copy_tree<S: ByteSource>(
    disk: &Ext4Reader<S>,
    bounds: &SandboxLayerBounds,
    stream: &mut Stream<'_>,
    inode: &Ext4Inode,
    path: &[u8],
    links: &mut HashMap<u32, Vec<u8>>,
) -> Result<()> {
    let attrs = Attrs::of(inode, disk.xattrs(inode)?);
    match inode.kind() {
        S_IFDIR => {
            stream.count(bounds, 0)?;
            stream.put(path, &attrs, EntryType::Directory, &mut std::io::empty(), 0)?;
            for entry in disk.read_dir(inode)? {
                let child = disk.inode(entry.ino)?;
                copy_tree(
                    disk,
                    bounds,
                    stream,
                    &child,
                    &join(path, &entry.name),
                    links,
                )?;
            }
            Ok(())
        }
        S_IFREG => {
            if inode.links > 1 {
                if let Some(first) = links.get(&inode.ino).cloned() {
                    stream.count(bounds, 0)?;
                    return stream.put_link(path, &attrs, EntryType::Link, &first);
                }
                links.insert(inode.ino, path.to_vec());
            }
            stream.count(bounds, inode.size)?;
            let extents = disk.extents(inode)?;
            let mut reader = Ext4File {
                disk,
                inode,
                extents: &extents,
                at: 0,
                error: None,
            };
            let put = stream.put(path, &attrs, EntryType::Regular, &mut reader, inode.size);
            match reader.error {
                Some(error) => Err(error),
                None => put,
            }
        }
        _ => other_entry(disk, bounds, stream, inode, path, &attrs),
    }
}

/// A disk file read in pieces; an error is kept for the caller, the tar writer seeing an I/O
/// error.
struct Ext4File<'a, S> {
    disk: &'a Ext4Reader<S>,
    inode: &'a Ext4Inode,
    extents: &'a [crate::ext4read::Extent],
    at: u64,
    error: Option<crate::error::BuildError>,
}

impl<S: ByteSource> Read for Ext4File<'_, S> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.inode.size.saturating_sub(self.at);
        let want = buf
            .len()
            .min(PIECE)
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        if want == 0 {
            return Ok(0);
        }
        if let Err(error) = self
            .disk
            .read_at(self.inode, self.extents, self.at, &mut buf[..want])
        {
            self.error = Some(error);
            return Err(std::io::Error::other("the disk cannot be read"));
        }
        self.at += want as u64;
        Ok(want)
    }
}

/// A file of the version read in pieces.
struct ErofsFile<'a, L> {
    image: &'a ErofsImage<L>,
    inode: &'a ErofsInode,
    at: u64,
    error: Option<crate::error::BuildError>,
}

impl<L: ByteSource> Read for ErofsFile<'_, L> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.inode.size.saturating_sub(self.at);
        let want = buf
            .len()
            .min(PIECE)
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        if want == 0 {
            return Ok(0);
        }
        if let Err(error) = self.image.read_data(self.inode, self.at, &mut buf[..want]) {
            self.error = Some(error);
            return Err(std::io::Error::other("the version cannot be read"));
        }
        self.at += want as u64;
        Ok(want)
    }
}

#[cfg(test)]
#[path = "sandbox.test.rs"]
mod tests;
