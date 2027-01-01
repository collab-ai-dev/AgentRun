//! A layer from a sandbox: what a sandbox wrote over its overlay root, read in user space from
//! its disk's ext4 and its template version's EROFS images with no mount, as the tar stream the
//! next version's layer is built from, and the tar stream of its direct subtrees, which the
//! next version's writable disk is built from.
//!
//! The disk holds `upper/` (the overlay's upper directory: the guest's changes), `work/` and
//! `direct/`. `upper/` is walked as overlayfs looks a path up: each directory of it has with it the
//! directory of the version that it merges with, which is the one of its name in what its parent
//! merges with, or where its `trusted.overlay.redirect` says, or none where it is opaque.
//!
//! | In `upper/` | In the layer |
//! |---|---|
//! | A character device 0/0 | A whiteout (a 0/0 character device) |
//! | A directory with `trusted.overlay.opaque=y` | An opaque directory |
//! | A file with `trusted.overlay.metacopy` | The file, whole, with its data from the version; refused where its size is not that file's |
//! | A directory with `trusted.overlay.redirect` | The directory, whole and opaque, and each directory under it whole: what it merges with, and the guest's changes |
//! | Any other entry | The entry and its attributes, without `trusted.overlay.*` |
//!
//! Names of one disk inode keep their link: the second name is a hard link to the first. A file of
//! several names in the version stays one file as well. Once the guest changed it under one of
//! them, overlayfs shows the changed file at each: `work/index/` holds it under the handle of the
//! version's file. So each name that the merged view still shows (no upper entry at it, nor an
//! opaque or moved directory above it), and each in a directory that moved, is a hard link to the
//! changed file, or else to the first of them. They come after the walk, each with the parents
//! that the layer does not name yet, in the version's attributes. A socket has no form in a tar
//! stream: it is left out and counted.
//!
//! The guest wrote the disk as it liked, so the walk is bounded by what a sound disk holds: each of
//! its blocks belongs to one inode, a directory has one name, no more inodes are met than it has,
//! and the data of its files, holes included, is no more than its size, for each of the streams. A
//! path is no longer than the kernel takes. What the version adds is bounded by the encode's own
//! bounds.

use std::collections::{BTreeMap, HashMap, HashSet, btree_map};
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use agentrun_layer_codec::ByteSource;
use snafu::ResultExt;
use tar::{EntryType, Header};

use crate::apply::{OVERLAY_OPAQUE, OVERLAY_XATTR_PREFIX};
use crate::erofs::Inode as ErofsInode;
use crate::error::{LimitSnafu, Result, TarSnafu, refuse};
use crate::ext4read::{Ext4DirEntry, Ext4Inode, Ext4Reader, Extent};
use crate::mounted::MountedVersion;
use crate::pax::put_record;
use crate::tree::{
    MAX_PATH_BYTES, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFMT, S_IFREG, S_IFSOCK,
};

/// `trusted.overlay.metacopy`: the upper file holds metadata only.
const METACOPY: &[u8] = b"trusted.overlay.metacopy";
/// `trusted.overlay.redirect`: the upper directory or file stands for another lower path.
const REDIRECT: &[u8] = b"trusted.overlay.redirect";
/// The bytes of a file handle as overlayfs keeps one, before the identifier of the file: its
/// version, a magic number, its length, its flags, the identifier's type and the filesystem's UUID.
const HANDLE_HEADER: usize = 21;
const HANDLE_MAGIC: u8 = 0xfb;
/// The handle is of a file of the upper filesystem.
const HANDLE_OF_UPPER: u8 = 1 << 2;
/// Identifiers of an inode's number (32 bits, or 64 with the high half first) and generation.
const INO32_GEN: u8 = 0x01;
const INO64_GEN: u8 = 0x81;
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
    /// The sockets left out of both streams.
    pub sockets: u64,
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
        self.bytes = self.bytes.saturating_add(bytes);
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

    /// Writes the PAX record of what an entry's header cannot say, where there is any: a time with
    /// nanoseconds or before 1970, and its attributes.
    fn pax(&mut self, attrs: &Attrs) -> Result<()> {
        let mut records = Vec::new();
        if attrs.mtime_nsec != 0 || attrs.mtime < 0 {
            put_record(
                &mut records,
                b"mtime",
                pax_time(attrs.mtime, attrs.mtime_nsec).as_bytes(),
            );
        }
        for (name, value) in &attrs.xattrs {
            let mut key = b"SCHILY.xattr.".to_vec();
            key.extend_from_slice(name);
            put_record(&mut records, &key, value);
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

    /// Another name of the file at `first`, whose attributes it has.
    fn hard_link(&mut self, path: &[u8], first: &[u8]) -> Result<()> {
        let none = Attrs {
            mode: 0,
            uid: 0,
            gid: 0,
            mtime: 0,
            mtime_nsec: 0,
            xattrs: BTreeMap::new(),
        };
        self.put_link(path, &none, EntryType::Link, first)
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

/// The time `nsec` nanoseconds after the second `sec`, as a PAX record has it: one signed decimal
/// number. An inode's nanoseconds count forward also before 1970, a decimal's digits do not.
fn pax_time(sec: i64, nsec: u32) -> String {
    const SECOND: u128 = 1_000_000_000;
    let total = i128::from(sec) * SECOND as i128 + i128::from(nsec);
    let sign = if total < 0 { "-" } else { "" };
    let total = total.unsigned_abs();
    format!("{sign}{}.{:09}", total / SECOND, total % SECOND)
}

/// The path of `name` in the directory at `parent`; refused past what the kernel takes, which
/// also bounds how deep a walk goes.
fn join(parent: &[u8], name: &[u8]) -> Result<Vec<u8>> {
    if parent.len() + 1 + name.len() > MAX_PATH_BYTES {
        return LimitSnafu {
            what: "a sandbox layer's path",
            limit: MAX_PATH_BYTES as u64,
        }
        .fail();
    }
    let mut path = parent.to_vec();
    if !parent.is_empty() {
        path.push(b'/');
    }
    path.extend_from_slice(name);
    Ok(path)
}

/// A sandbox's disk as a walk reads it, held to what a sound disk can hold.
struct Disk<'a, S> {
    reader: &'a Ext4Reader<S>,
    /// The blocks no inode of the walk mapped yet.
    blocks: u64,
    /// The inodes the walk may still meet under a first name.
    inodes: u64,
    /// The bytes of file data the stream may still take from the disk.
    bytes: u64,
    /// The directories met.
    dirs: HashSet<u32>,
}

impl<'a, S: ByteSource> Disk<'a, S> {
    fn new(reader: &'a Ext4Reader<S>) -> Self {
        Disk {
            reader,
            blocks: reader.superblock().blocks,
            inodes: u64::from(reader.superblock().inodes),
            bytes: 0,
            dirs: HashSet::new(),
        }
    }

    /// Lets the next stream take as much file data as the disk is large.
    fn next_stream(&mut self) {
        self.bytes = self.reader.superblock().blocks * self.reader.block_size();
    }

    /// Meets `inode` under its first name.
    fn meet(&mut self) -> Result<()> {
        match self.inodes.checked_sub(1) {
            Some(left) => self.inodes = left,
            None => return refuse("a sandbox's disk", "more entries than it has inodes"),
        }
        Ok(())
    }

    /// The entries of the directory `inode`, once.
    fn entries(&mut self, inode: &Ext4Inode) -> Result<std::vec::IntoIter<Ext4DirEntry>> {
        if !self.dirs.insert(inode.ino) {
            return refuse("a sandbox's disk", "a directory of two names");
        }
        Ok((self.reader.read_dir_within(inode, &mut self.blocks)?).into_iter())
    }

    /// The extents of the regular file `inode`, whose data the stream takes.
    fn file(&mut self, inode: &Ext4Inode) -> Result<Vec<Extent>> {
        match self.bytes.checked_sub(inode.size) {
            Some(left) => self.bytes = left,
            None => {
                return refuse("a sandbox's disk", "files of more bytes than its own");
            }
        }
        self.reader.extents_within(inode, &mut self.blocks)
    }

    /// The target of the symbolic link `inode`.
    fn target(&mut self, inode: &Ext4Inode) -> Result<Vec<u8>> {
        self.reader.read_link_within(inode, &mut self.blocks)
    }
}

/// The node number in the handle that names an entry of `work/index/`, in hexadecimal digits; none
/// for a name of another form, and for a handle of the disk's own file.
fn indexed(name: &[u8]) -> Option<u64> {
    let handle = hex::decode(name).ok()?;
    let [_, HANDLE_MAGIC, length, flags, kind, ..] = handle[..] else {
        return None;
    };
    if usize::from(length) != handle.len() || flags & HANDLE_OF_UPPER != 0 {
        return None;
    }
    let word = |i: usize| -> Option<u64> {
        let at = HANDLE_HEADER + 4 * i;
        let bytes = handle.get(at..at + 4)?.try_into().ok()?;
        Some(u64::from(u32::from_le_bytes(bytes)))
    };
    match kind {
        INO32_GEN => word(0),
        INO64_GEN => Some(word(0)? << 32 | word(1)?),
        _ => None,
    }
}

impl SandboxLayer {
    /// Encodes the change `disk` holds over `version` into `layer`, and the disk's direct subtrees,
    /// with empty `upper/` and `work/` carrying the attributes of the guest's `/`, into `direct`.
    pub fn encode<S: ByteSource, L: ByteSource>(
        &self,
        disk: &Ext4Reader<S>,
        version: &MountedVersion<L>,
        layer: &mut dyn Write,
        direct: &mut dyn Write,
    ) -> Result<SandboxLayerStats> {
        let root = disk.root()?;
        let mut held = Disk::new(disk);
        let top: Vec<Ext4DirEntry> = held.entries(&root)?.collect();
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
        let mut stats = SandboxLayerStats::default();
        {
            let mut stream = Stream {
                out: tar::Builder::new(layer),
                entries: 0,
                bytes: 0,
            };
            held.next_stream();
            let copies = match find(b"work") {
                Some(work) => copies(&mut held, work)?,
                None => BTreeMap::new(),
            };
            let mut walk = Walk {
                disk: &mut held,
                version,
                bounds: &self.bounds,
                stream: &mut stream,
                stats: &mut stats,
                links: HashMap::new(),
                emitted: HashMap::new(),
                names: copies.keys().map(|&nid| (nid, Vec::new())).collect(),
                copies,
            };
            walk.upper_tree(&upper)?;
            walk.linked_names()?;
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
            held.next_stream();
            copy_tree(
                &mut held,
                &self.bounds,
                &mut stream,
                &mut stats.sockets,
                &inode,
                b"direct",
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

/// The version's files of several names that the guest changed, by node: the inode each is on the
/// disk, from `work/index/`.
fn copies<S: ByteSource>(disk: &mut Disk<'_, S>, work: u32) -> Result<BTreeMap<u64, u32>> {
    let mut out = BTreeMap::new();
    let work = disk.reader.inode(work)?;
    if !work.is_dir() {
        return Ok(out);
    }
    let Some(index) = disk.entries(&work)?.find(|entry| entry.name == b"index") else {
        return Ok(out);
    };
    let index = disk.reader.inode(index.ino)?;
    if !index.is_dir() {
        return Ok(out);
    }
    for entry in disk.entries(&index)? {
        let Some(nid) = indexed(&entry.name) else {
            continue;
        };
        let inode = disk.reader.inode(entry.ino)?;
        // A whiteout there says that the file has no name left.
        if !inode.is_dir() && !is_whiteout(&inode) && inode.kind() != S_IFSOCK {
            out.insert(nid, entry.ino);
        }
    }
    Ok(out)
}

fn is_whiteout(inode: &Ext4Inode) -> bool {
    inode.kind() == S_IFCHR && inode.device() == (0, 0)
}

/// A directory of `upper/` as the walk stands in it.
struct Merged {
    path: Vec<u8>,
    /// The directory of the version that it merges with.
    lower: Option<ErofsInode>,
    /// It or one above it moved: the layer has it whole.
    is_moved: bool,
}

/// The walk of `upper/`.
struct Walk<'a, 'd, 'w, S, L> {
    disk: &'a mut Disk<'d, S>,
    version: &'a MountedVersion<L>,
    bounds: &'a SandboxLayerBounds,
    stream: &'a mut Stream<'w>,
    stats: &'a mut SandboxLayerStats,
    /// The first path of each disk inode with more than one name.
    links: HashMap<u32, Vec<u8>>,
    /// Every path the layer names so far, and whether the version still shows under it: at a
    /// directory that is neither opaque nor moved.
    emitted: HashMap<Vec<u8>, bool>,
    /// The version's files of several names that the guest changed, by node.
    copies: BTreeMap<u64, u32>,
    /// The names that are still to be written of these, and of each other such file with a name in a
    /// directory that moved.
    names: BTreeMap<u64, Vec<Vec<u8>>>,
}

impl<S: ByteSource, L: ByteSource> Walk<'_, '_, '_, S, L> {
    /// Every entry under `upper`, depth first. A directory's path bounds its depth, which may
    /// still be more than a thread's stack holds: the directories under way are a list.
    fn upper_tree(&mut self, upper: &Ext4Inode) -> Result<()> {
        let root = Merged {
            path: Vec::new(),
            lower: Some(self.version.root()?),
            is_moved: false,
        };
        let mut open = vec![(root, self.disk.entries(upper)?)];
        while let Some((dir, entries)) = open.last_mut() {
            let Some(entry) = entries.next() else {
                open.pop();
                continue;
            };
            let path = join(&dir.path, &entry.name)?;
            let inode = self.disk.reader.inode(entry.ino)?;
            let xattrs = self.disk.reader.xattrs(&inode)?;
            if inode.is_dir() {
                let under = self.upper_dir(&inode, path, &entry.name, &xattrs, dir)?;
                open.push(under);
                continue;
            }
            self.emitted.insert(path.clone(), false);
            if inode.links > 1 && !is_whiteout(&inode) && inode.kind() != S_IFSOCK {
                if let Some(first) = self.links.get(&inode.ino) {
                    self.stream.count(self.bounds, 0)?;
                    self.stream.hard_link(&path, first)?;
                    continue;
                }
                self.links.insert(inode.ino, path.clone());
            }
            let lower = if xattrs.contains_key(METACOPY) {
                self.lower_of(dir, &entry.name, &xattrs)?
            } else {
                None
            };
            self.upper_leaf(&inode, &path, &xattrs, lower.as_ref())?;
        }
        Ok(())
    }

    /// What the version has for the entry `name` of `dir`: at its redirect, from the version's root
    /// or in the directory `dir` merges with, or else at its own name there.
    fn lower_of(
        &self,
        dir: &Merged,
        name: &[u8],
        xattrs: &BTreeMap<Vec<u8>, Vec<u8>>,
    ) -> Result<Option<ErofsInode>> {
        let redirect = xattrs.get(REDIRECT).map(Vec::as_slice);
        match (redirect, &dir.lower) {
            (Some(path @ [b'/', ..]), _) => self.version.at(path),
            (_, Some(lower)) => self.version.find(lower, redirect.unwrap_or(name)),
            (_, None) => Ok(None),
        }
    }

    /// Writes the directory `inode`, the entry `name` of `dir`; answers it with its own entries.
    fn upper_dir(
        &mut self,
        inode: &Ext4Inode,
        path: Vec<u8>,
        name: &[u8],
        xattrs: &BTreeMap<Vec<u8>, Vec<u8>>,
        dir: &Merged,
    ) -> Result<(Merged, std::vec::IntoIter<Ext4DirEntry>)> {
        self.disk.meet()?;
        let is_opaque = (xattrs.get(OVERLAY_OPAQUE)).is_some_and(|value| value == b"y");
        let lower = if is_opaque {
            None
        } else {
            self.lower_of(dir, name, xattrs)?.filter(ErofsInode::is_dir)
        };
        let hides = is_opaque || xattrs.contains_key(REDIRECT);
        if hides {
            self.stats.opaque_dirs += 1;
        }
        let is_moved = dir.is_moved || hides;
        self.emitted.insert(path.clone(), !is_moved);
        let attrs = Attrs::of(inode, plain_xattrs(xattrs, hides));
        self.stream.count(self.bounds, 0)?;
        self.stream.put(
            &path,
            &attrs,
            EntryType::Directory,
            &mut std::io::empty(),
            0,
        )?;
        let entries = self.disk.entries(inode)?;
        if is_moved && let Some(lower) = &lower {
            // Whole: what it merges with, then the guest's own entries over it.
            let ours: HashSet<&[u8]> = (entries.as_slice().iter())
                .map(|entry| entry.name.as_slice())
                .collect();
            for entry in self.version.names(lower)? {
                if !ours.contains(entry.name.as_slice()) {
                    let inode = self.version.inode(entry.nid)?;
                    self.lower_tree(inode, join(&path, &entry.name)?)?;
                }
            }
        }
        let merged = Merged {
            path,
            lower,
            is_moved,
        };
        Ok((merged, entries))
    }

    /// Writes the disk's `inode`, no directory, at `path`; `lower` is the version's file whose
    /// metadata it is a copy of.
    fn upper_leaf(
        &mut self,
        inode: &Ext4Inode,
        path: &[u8],
        xattrs: &BTreeMap<Vec<u8>, Vec<u8>>,
        lower: Option<&ErofsInode>,
    ) -> Result<()> {
        if is_whiteout(inode) {
            self.stream.count(self.bounds, 0)?;
            self.stats.whiteouts += 1;
            let attrs = Attrs::of(inode, BTreeMap::new());
            return self.stream.put_device(path, &attrs, EntryType::Char, 0, 0);
        }
        self.disk.meet()?;
        let attrs = Attrs::of(inode, plain_xattrs(xattrs, false));
        if inode.kind() != S_IFREG {
            let sockets = &mut self.stats.sockets;
            return other_entry(
                self.disk,
                self.bounds,
                self.stream,
                sockets,
                inode,
                path,
                &attrs,
            );
        }
        if !xattrs.contains_key(METACOPY) {
            return disk_file(self.disk, self.bounds, self.stream, inode, path, &attrs);
        }
        self.stats.metacopies += 1;
        let Some(lower) = lower else {
            return refuse(
                "a sandbox layer",
                format!(
                    "`{}` copies metadata of a file the version does not hold",
                    String::from_utf8_lossy(path)
                ),
            );
        };
        // overlayfs gives a metadata copy the size of the file it copies: another size says that
        // the walk found another file there, whose data would go under this name.
        if lower.size != inode.size {
            return refuse(
                "a sandbox layer",
                format!(
                    "`{}` copies metadata of a file of {} bytes but states {}",
                    String::from_utf8_lossy(path),
                    lower.size,
                    inode.size
                ),
            );
        }
        self.lower_file(lower, path, &attrs)
    }

    /// Writes each name of `names`, and each name that the merged view still shows where the version
    /// has it, as a name of one file.
    fn linked_names(&mut self) -> Result<()> {
        let mut names = std::mem::take(&mut self.names);
        if names.is_empty() {
            return Ok(());
        }
        let mut visited = 0u64;
        let mut pending = vec![(Vec::new(), self.version.root()?)];
        while let Some((dir, inode)) = pending.pop() {
            for entry in self.version.names(&inode)? {
                visited += 1;
                if visited > self.bounds.entries {
                    return LimitSnafu {
                        what: "a sandbox layer's walk of the version",
                        limit: self.bounds.entries,
                    }
                    .fail();
                }
                let path = join(&dir, &entry.name)?;
                match self.emitted.get(&path) {
                    Some(true) if entry.is_dir => {}
                    None => {}
                    Some(_) => continue,
                }
                if entry.is_dir {
                    pending.push((path, self.version.inode(entry.nid)?));
                } else if let btree_map::Entry::Occupied(mut known) = names.entry(entry.nid) {
                    known.get_mut().push(path);
                }
            }
        }
        for (nid, names) in names {
            self.names_of(nid, names)?;
        }
        Ok(())
    }

    /// Writes `names`, those of the version's file `nid`: links to where the walk wrote the guest's
    /// copy of it, or to the first of them.
    fn names_of(&mut self, nid: u64, names: Vec<Vec<u8>>) -> Result<()> {
        let mut names = names.into_iter();
        let copy = self.copies.get(&nid).copied();
        let written = copy.and_then(|ino| self.links.get(&ino).cloned());
        let first = match (written, names.as_slice()) {
            (Some(first), _) => first,
            (None, []) => return Ok(()),
            (None, [first, ..]) => {
                let first = first.clone();
                names.next();
                self.lower_parents(&first)?;
                self.emitted.insert(first.clone(), false);
                let lower = self.version.inode(nid)?;
                match copy {
                    Some(ino) => {
                        let inode = self.disk.reader.inode(ino)?;
                        let xattrs = self.disk.reader.xattrs(&inode)?;
                        self.upper_leaf(&inode, &first, &xattrs, Some(&lower))?;
                    }
                    None => self.lower_leaf(&lower, &first)?,
                }
                first
            }
        };
        for name in names {
            self.lower_parents(&name)?;
            self.stream.count(self.bounds, 0)?;
            self.stream.hard_link(&name, &first)?;
            self.emitted.insert(name, false);
        }
        Ok(())
    }

    /// Writes each parent of `path` the layer does not name yet, with the version's
    /// attributes.
    fn lower_parents(&mut self, path: &[u8]) -> Result<()> {
        for (at, _) in path.iter().enumerate().filter(|&(_, &byte)| byte == b'/') {
            let parent = &path[..at];
            if self.emitted.contains_key(parent) {
                continue;
            }
            let Some(inode) = self.version.at(parent)? else {
                return refuse(
                    "a sandbox layer",
                    "a name of the version under no directory of the version",
                );
            };
            self.lower_dir(&inode, parent)?;
            self.emitted.insert(parent.to_vec(), true);
        }
        Ok(())
    }

    fn lower_attrs(&self, lower: &ErofsInode) -> Result<Attrs> {
        let mut attrs = Attrs::of_lower(lower, self.version.xattrs(lower)?);
        attrs.xattrs = plain_xattrs(&attrs.xattrs, false);
        Ok(attrs)
    }

    fn lower_dir(&mut self, lower: &ErofsInode, path: &[u8]) -> Result<()> {
        let attrs = self.lower_attrs(lower)?;
        self.stream.count(self.bounds, 0)?;
        self.stream
            .put(path, &attrs, EntryType::Directory, &mut std::io::empty(), 0)
    }

    /// A file of the version, whole, under `path` with `attrs`.
    fn lower_file(&mut self, lower: &ErofsInode, path: &[u8], attrs: &Attrs) -> Result<()> {
        if !lower.is_file() {
            return refuse("a sandbox layer", "a metadata copy of no regular file");
        }
        self.stream.count(self.bounds, lower.size)?;
        let mut reader = self.version.file(lower)?;
        let put = self
            .stream
            .put(path, attrs, EntryType::Regular, &mut reader, lower.size);
        match reader.error {
            Some(error) => Err(error),
            None => put,
        }
    }

    /// A tree of the version, whole, under `path`; a file of several names waits for the others.
    fn lower_tree(&mut self, lower: ErofsInode, path: Vec<u8>) -> Result<()> {
        let mut pending = vec![(lower, path)];
        while let Some((lower, path)) = pending.pop() {
            self.emitted.insert(path.clone(), false);
            if lower.is_dir() {
                self.lower_dir(&lower, &path)?;
                for entry in self.version.names(&lower)?.into_iter().rev() {
                    let inode = self.version.inode(entry.nid)?;
                    pending.push((inode, join(&path, &entry.name)?));
                }
            } else if lower.nlink > 1 {
                self.names.entry(lower.nid).or_default().push(path);
            } else {
                self.lower_leaf(&lower, &path)?;
            }
        }
        Ok(())
    }

    /// A file of the version, no directory, under `path`.
    fn lower_leaf(&mut self, lower: &ErofsInode, path: &[u8]) -> Result<()> {
        let attrs = self.lower_attrs(lower)?;
        match lower.mode & S_IFMT {
            S_IFREG => return self.lower_file(lower, path, &attrs),
            S_IFSOCK => {
                self.stats.sockets += 1;
                return Ok(());
            }
            _ => self.stream.count(self.bounds, 0)?,
        }
        match lower.mode & S_IFMT {
            S_IFLNK => {
                let target = self.version.target(lower, MAX_LINK)?;
                self.stream
                    .put_link(path, &attrs, EntryType::Symlink, &target)
            }
            S_IFIFO => self
                .stream
                .put(path, &attrs, EntryType::Fifo, &mut std::io::empty(), 0),
            kind @ (S_IFCHR | S_IFBLK) => {
                let (major, minor) = crate::erofs::decode_rdev(lower.raw);
                let entry = if kind == S_IFCHR {
                    EntryType::Char
                } else {
                    EntryType::Block
                };
                self.stream.put_device(path, &attrs, entry, major, minor)
            }
            _ => refuse("a sandbox layer", "a file of no type in the version"),
        }
    }
}

/// A regular file of the disk with its data.
fn disk_file<S: ByteSource>(
    disk: &mut Disk<'_, S>,
    bounds: &SandboxLayerBounds,
    stream: &mut Stream<'_>,
    inode: &Ext4Inode,
    path: &[u8],
    attrs: &Attrs,
) -> Result<()> {
    let extents = disk.file(inode)?;
    stream.count(bounds, inode.size)?;
    let mut reader = Ext4File {
        disk: disk.reader,
        inode,
        extents: &extents,
        at: 0,
        error: None,
    };
    let put = stream.put(path, attrs, EntryType::Regular, &mut reader, inode.size);
    match reader.error {
        Some(error) => Err(error),
        None => put,
    }
}

/// A symbolic link, a FIFO or a device of the disk; a socket is counted.
fn other_entry<S: ByteSource>(
    disk: &mut Disk<'_, S>,
    bounds: &SandboxLayerBounds,
    stream: &mut Stream<'_>,
    sockets: &mut u64,
    inode: &Ext4Inode,
    path: &[u8],
    attrs: &Attrs,
) -> Result<()> {
    match inode.kind() {
        S_IFLNK => {
            stream.count(bounds, 0)?;
            let target = disk.target(inode)?;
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
        S_IFSOCK => {
            *sockets += 1;
            Ok(())
        }
        _ => refuse("a sandbox's disk", "an entry of an inode of no type"),
    }
}

/// The tree of the disk at `top`, whole, with its attributes, as `name`.
fn copy_tree<S: ByteSource>(
    disk: &mut Disk<'_, S>,
    bounds: &SandboxLayerBounds,
    stream: &mut Stream<'_>,
    sockets: &mut u64,
    top: &Ext4Inode,
    name: &[u8],
) -> Result<()> {
    let mut links: HashMap<u32, Vec<u8>> = HashMap::new();
    let first = Ext4DirEntry {
        name: name.to_vec(),
        ino: top.ino,
    };
    let mut open = vec![(Vec::new(), vec![first].into_iter())];
    while let Some((parent, entries)) = open.last_mut() {
        let Some(entry) = entries.next() else {
            open.pop();
            continue;
        };
        let path = join(parent, &entry.name)?;
        let inode = disk.reader.inode(entry.ino)?;
        if !inode.is_dir() && inode.kind() != S_IFSOCK && inode.links > 1 {
            if let Some(first) = links.get(&inode.ino) {
                stream.count(bounds, 0)?;
                stream.hard_link(&path, first)?;
                continue;
            }
            links.insert(inode.ino, path.clone());
        }
        let attrs = Attrs::of(&inode, disk.reader.xattrs(&inode)?);
        disk.meet()?;
        match inode.kind() {
            S_IFDIR => {
                stream.count(bounds, 0)?;
                stream.put(
                    &path,
                    &attrs,
                    EntryType::Directory,
                    &mut std::io::empty(),
                    0,
                )?;
                let entries = disk.entries(&inode)?;
                open.push((path, entries));
            }
            S_IFREG => disk_file(disk, bounds, stream, &inode, &path, &attrs)?,
            _ => other_entry(disk, bounds, stream, sockets, &inode, &path, &attrs)?,
        }
    }
    Ok(())
}

/// A disk file read in pieces; an error is kept for the caller, the tar writer seeing an I/O
/// error.
struct Ext4File<'a, S> {
    disk: &'a Ext4Reader<S>,
    inode: &'a Ext4Inode,
    extents: &'a [Extent],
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

#[cfg(test)]
#[path = "sandbox.test.rs"]
mod tests;
