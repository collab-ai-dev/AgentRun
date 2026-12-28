//! The export server's tables and names: the images it holds by digest, each admission's
//! export table, and the file handles, file IDs, `fsid`s and listing cookies of its trees.
//!
//! A file handle is 29 bytes: a file's is `0x01`, the entry's index (u32 big-endian), the first
//! 16 bytes of the image's SHA-256 and the inode number (u64 big-endian); a tree root's is
//! `0x02`, the tree (u32 big-endian: 0 `/mounts`, 1 `/exports`) and 24 zero bytes. A handle whose
//! index is missing or whose digest prefix differs is stale. A file's ID is
//! `((entry index + 1) << 32) | inode number`, a tree root's is 1. A tree root lists `.`, `..`
//! and its entries with cookies 1, 2 and each entry's index plus 3. So file IDs, attributes and
//! cookies are functions of the image: two nodes with the same image answer the same handles.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::{Arc, OnceLock};

use agentrun_node_channel::net::v1 as wire;
use parking_lot::Mutex;

use crate::admission::AdmissionKey;
use crate::erofs::{Erofs, FileBytes, ImageBytes};
use crate::metrics::METRICS;

/// The length of every handle.
pub const HANDLE_BYTES: usize = 29;

/// The most entries of an admission's export table.
pub const MAX_TABLE_ENTRIES: usize = 24;

/// The port the guest reaches the export server at on its gateway.
pub const EXPORT_PORT: u16 = 2048;

/// The `fsid` of `/mounts`.
pub const MOUNTS_FSID: u64 = 0x7362_786d_6e74_0001;

/// The `fsid` of `/exports`.
pub const EXPORTS_FSID: u64 = 0x7362_7865_7870_0002;

/// A tree of the export server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tree {
    /// The toolkit mounts, named by their indexes.
    Mounts,
    /// The exports, named as the export calls named them.
    Exports,
}

impl Tree {
    /// The tree's number in a root handle.
    pub const fn number(self) -> u32 {
        match self {
            Tree::Mounts => 0,
            Tree::Exports => 1,
        }
    }

    /// The tree of a root handle's number.
    pub const fn of_number(number: u32) -> Option<Tree> {
        match number {
            0 => Some(Tree::Mounts),
            1 => Some(Tree::Exports),
            _ => None,
        }
    }

    /// The tree's `fsid`.
    pub const fn fsid(self) -> u64 {
        match self {
            Tree::Mounts => MOUNTS_FSID,
            Tree::Exports => EXPORTS_FSID,
        }
    }

    /// The tree's path in the MOUNT protocol.
    pub const fn path(self) -> &'static str {
        match self {
            Tree::Mounts => "/mounts",
            Tree::Exports => "/exports",
        }
    }

    /// The tree a MOUNT path names.
    pub fn of_path(path: &str) -> Option<Tree> {
        match path.trim_end_matches('/') {
            "/mounts" => Some(Tree::Mounts),
            "/exports" => Some(Tree::Exports),
            _ => None,
        }
    }

    fn of_wire(tree: i32) -> Option<Tree> {
        match wire::ExportTree::try_from(tree).ok()? {
            wire::ExportTree::Mounts => Some(Tree::Mounts),
            wire::ExportTree::Exports => Some(Tree::Exports),
            wire::ExportTree::Unspecified => None,
        }
    }
}

/// A decoded handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    /// A tree's root.
    Root(Tree),
    /// A file of an entry's image.
    File {
        /// The entry's index.
        index: u32,
        /// The first 16 bytes of the image's SHA-256.
        digest_prefix: [u8; 16],
        /// The inode number in the image.
        inode: u64,
    },
}

impl Handle {
    /// The handle's 29 bytes.
    pub fn encode(&self) -> [u8; HANDLE_BYTES] {
        let mut bytes = [0u8; HANDLE_BYTES];
        match self {
            Handle::Root(tree) => {
                bytes[0] = 0x02;
                bytes[1..5].copy_from_slice(&tree.number().to_be_bytes());
            }
            Handle::File {
                index,
                digest_prefix,
                inode,
            } => {
                bytes[0] = 0x01;
                bytes[1..5].copy_from_slice(&index.to_be_bytes());
                bytes[5..21].copy_from_slice(digest_prefix);
                bytes[21..29].copy_from_slice(&inode.to_be_bytes());
            }
        }
        bytes
    }

    /// The handle of 29 bytes; anything else is stale.
    pub fn decode(bytes: &[u8]) -> Option<Handle> {
        let bytes: &[u8; HANDLE_BYTES] = bytes.try_into().ok()?;
        let word = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
        match bytes[0] {
            0x02 if bytes[5..].iter().all(|byte| *byte == 0) => {
                Tree::of_number(word).map(Handle::Root)
            }
            0x01 => Some(Handle::File {
                index: word,
                digest_prefix: bytes[5..21].try_into().ok()?,
                inode: u64::from_be_bytes(bytes[21..29].try_into().ok()?),
            }),
            _ => None,
        }
    }

    /// The file ID: `((index + 1) << 32) | inode` for a file, 1 for a root.
    pub fn file_id(&self) -> u64 {
        match self {
            Handle::Root(_) => 1,
            Handle::File { index, inode, .. } => ((u64::from(*index) + 1) << 32) | inode,
        }
    }
}

/// The listing cookie of a root's entry of `index`; `.` and `..` are 1 and 2.
pub fn root_cookie(index: u32) -> u64 {
    u64::from(index) + 3
}

/// One entry of an export table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportEntry {
    /// The entry's index: its place in its handles.
    pub index: u32,
    /// The tree it is listed in.
    pub tree: Tree,
    /// Its name in the tree.
    pub name: String,
    /// The image's SHA-256.
    pub digest: [u8; 32],
    /// The toolkit's artifact ID, for logs.
    pub toolkit: String,
}

impl ExportEntry {
    fn of(entry: &wire::ExportEntry) -> Result<ExportEntry, String> {
        let tree = Tree::of_wire(entry.tree).ok_or("an entry names no tree")?;
        let digest: [u8; 32] = entry
            .digest
            .as_slice()
            .try_into()
            .map_err(|_| "an entry's digest is not 32 bytes".to_owned())?;
        let is_component = !matches!(entry.name.as_str(), "" | "." | "..");
        if !is_component || entry.name.len() > 255 || entry.name.contains(['/', '\0']) {
            return Err("an entry's name is not one component".into());
        }
        Ok(ExportEntry {
            index: entry.index,
            tree,
            name: entry.name.clone(),
            digest,
            toolkit: entry.toolkit.clone(),
        })
    }

    /// The first 16 bytes of the image's digest.
    pub fn digest_prefix(&self) -> [u8; 16] {
        let mut prefix = [0u8; 16];
        prefix.copy_from_slice(&self.digest[..16]);
        prefix
    }
}

/// The bytes an image is read from: its file, or memory in a test.
pub type Bytes = Box<dyn ImageBytes>;

impl ImageBytes for Bytes {
    fn len(&self) -> u64 {
        self.as_ref().len()
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.as_ref().read_exact_at(offset, buf)
    }

    fn read_held_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.as_ref().read_held_at(offset, buf)
    }
}

/// An image the export server reads, by digest. Its first read opens it, on a thread that may
/// wait for the disk; an entry whose image does not open answers I/O errors.
#[derive(Debug)]
pub struct ExportImage {
    digest: [u8; 32],
    source: Mutex<Option<Result<Bytes, String>>>,
    opened: OnceLock<Result<Erofs<Bytes>, String>>,
}

impl ExportImage {
    fn new(digest: [u8; 32], source: Result<Bytes, String>) -> Arc<Self> {
        Arc::new(ExportImage {
            digest,
            source: Mutex::new(Some(source)),
            opened: OnceLock::new(),
        })
    }

    /// The image's reader, or why there is none.
    pub fn reader(&self) -> Result<&Erofs<Bytes>, &str> {
        let opened = self.opened.get_or_init(|| {
            let source = self.source.lock().take();
            let reader = source
                .unwrap_or_else(|| Err("the image was opened already".to_owned()))
                .and_then(|bytes| Erofs::open(bytes).map_err(|error| error.to_string()));
            if let Err(reason) = &reader {
                tracing::warn!(digest = %hex::encode(self.digest), %reason, "an export image cannot be read");
            }
            reader
        });
        opened.as_ref().map_err(String::as_str)
    }

    /// The image's reader where a read opened it before.
    pub fn opened(&self) -> Option<Result<&Erofs<Bytes>, &str>> {
        let opened = self.opened.get()?;
        Some(opened.as_ref().map_err(String::as_str))
    }

    /// Whether it is known that it cannot be read.
    fn is_refused(&self) -> bool {
        self.opened.get().is_some_and(Result::is_err)
            || matches!(&*self.source.lock(), Some(Err(_)))
    }
}

impl std::fmt::Debug for dyn ImageBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageBytes")
            .field("len", &self.len())
            .finish()
    }
}

/// One admission's export table with the images its entries name. A call reads the table that
/// was served when it came: a change makes another one.
#[derive(Clone, Debug, Default)]
pub struct ExportTable {
    entries: Vec<ExportEntry>,
    images: HashMap<[u8; 32], Arc<ExportImage>>,
}

/// One entry of a tree root's listing.
#[derive(Clone, Copy, Debug)]
pub struct RootListed<'a> {
    /// Its name.
    pub name: &'a str,
    /// The handle of its directory; that of `.` and `..` is the root's own.
    pub handle: Handle,
    /// Its cookie.
    pub cookie: u64,
    /// The entry; none for `.` and `..`.
    pub entry: Option<&'a ExportEntry>,
}

impl ExportTable {
    /// The entries.
    pub fn entries(&self) -> &[ExportEntry] {
        &self.entries
    }

    /// The image of `entry`.
    pub fn image(&self, entry: &ExportEntry) -> Option<&ExportImage> {
        self.images.get(&entry.digest).map(Arc::as_ref)
    }

    /// The entries of `tree`. No entry leaves a table, so a tree whose listing changed has
    /// another number of them.
    pub fn count(&self, tree: Tree) -> u32 {
        self.entries
            .iter()
            .filter(|entry| entry.tree == tree)
            .count() as u32
    }

    /// The entry `name` of `tree`.
    pub fn named(&self, tree: Tree, name: &str) -> Option<&ExportEntry> {
        self.entries
            .iter()
            .find(|entry| entry.tree == tree && entry.name == name)
    }

    /// The entry a file handle names, or `None` for a stale handle: its index missing or its
    /// digest prefix another.
    pub fn resolve(&self, handle: &Handle) -> Option<&ExportEntry> {
        let Handle::File {
            index,
            digest_prefix,
            ..
        } = handle
        else {
            return None;
        };
        self.entries
            .iter()
            .find(|entry| entry.index == *index && entry.digest_prefix() == *digest_prefix)
    }

    /// A tree root's listing after `cookie`: `.`, `..` and each entry of the tree, whose
    /// directory is its image's root inode (`root_inode`).
    pub fn list_root(
        &self,
        tree: Tree,
        cookie: u64,
        root_inode: impl Fn(&ExportEntry) -> u64,
    ) -> Vec<RootListed<'_>> {
        let own = |name, cookie| RootListed {
            name,
            handle: Handle::Root(tree),
            cookie,
            entry: None,
        };
        let mut listing = vec![own(".", 1), own("..", 2)];
        let entries = self.entries.iter().filter(|entry| entry.tree == tree);
        listing.extend(entries.map(|entry| RootListed {
            name: &entry.name,
            handle: Handle::File {
                index: entry.index,
                digest_prefix: entry.digest_prefix(),
                inode: root_inode(entry),
            },
            cookie: root_cookie(entry.index),
            entry: Some(entry),
        }));
        listing.sort_by_key(|listed| listed.cookie);
        listing.retain(|listed| listed.cookie > cookie);
        listing
    }
}

/// Whether `entries` make a table.
fn check(entries: &[ExportEntry]) -> Result<(), String> {
    if entries.len() > MAX_TABLE_ENTRIES {
        return Err(format!("more than {MAX_TABLE_ENTRIES} entries"));
    }
    for (at, entry) in entries.iter().enumerate() {
        for other in &entries[..at] {
            if other.index == entry.index {
                return Err(format!("two entries take index {}", entry.index));
            }
            if other.tree == entry.tree && other.name == entry.name {
                return Err(format!("two entries take the name {}", entry.name));
            }
        }
    }
    Ok(())
}

/// The images and every admission's export table. Whoever holds these for a change reads no
/// image: the worker's flows wait for it.
#[derive(Debug, Default)]
pub struct ExportTables {
    images: HashMap<[u8; 32], Arc<ExportImage>>,
    tables: HashMap<AdmissionKey, Arc<ExportTable>>,
    /// The key a live update re-keyed each table from, to the key it serves under now.
    aliases: HashMap<AdmissionKey, AdmissionKey>,
}

impl ExportTables {
    /// Keeps an image the control process handed over: its descriptor, read-only, of the
    /// length the message states. An image held already keeps the reader it has, unless it is
    /// known that it cannot be read.
    pub fn add_image(&mut self, image: &wire::ExportImage, file: Option<OwnedFd>) {
        let Ok(digest) = <[u8; 32]>::try_from(image.digest.as_slice()) else {
            tracing::warn!("an export image's digest is not 32 bytes");
            return;
        };
        if self
            .images
            .get(&digest)
            .is_some_and(|held| !held.is_refused())
        {
            return;
        }
        let source = match file {
            None => Err("the image came without its descriptor".to_owned()),
            Some(file) => FileBytes::new(file, image.length)
                .map(|bytes| Box::new(bytes) as Bytes)
                .map_err(|error| error.to_string()),
        };
        self.keep_image(digest, source);
    }

    /// Keeps an image read from `bytes`.
    pub fn add_image_bytes(&mut self, digest: [u8; 32], bytes: Bytes) {
        self.keep_image(digest, Ok(bytes));
    }

    fn keep_image(&mut self, digest: [u8; 32], source: Result<Bytes, String>) {
        let image = ExportImage::new(digest, source);
        for table in self.tables.values_mut() {
            if table.images.contains_key(&digest) {
                Arc::make_mut(table)
                    .images
                    .insert(digest, Arc::clone(&image));
            }
        }
        self.images.insert(digest, image);
    }

    /// The key `key`'s table serves under: itself, or the replacement a live update re-keyed
    /// it to.
    fn current<'k>(&'k self, key: &'k AdmissionKey) -> &'k AdmissionKey {
        self.aliases.get(key).unwrap_or(key)
    }

    /// Moves `previous`'s table to `next`, a live update's replacement; `previous` names it
    /// still, so a connection opened before the update keeps its table.
    pub fn rekey(&mut self, previous: &AdmissionKey, next: &AdmissionKey) {
        let previous = self.current(previous).clone();
        if previous == *next {
            return;
        }
        if let Some(table) = self.tables.remove(&previous) {
            self.tables.insert(next.clone(), table);
        }
        for target in self.aliases.values_mut() {
            if *target == previous {
                *target = next.clone();
            }
        }
        self.aliases.remove(next);
        self.aliases.insert(previous, next.clone());
    }

    /// Replaces an admission's table: indexes distinct, names distinct within a tree, at most 24
    /// entries.
    pub fn set_table(
        &mut self,
        key: &AdmissionKey,
        entries: &[wire::ExportEntry],
    ) -> Result<(), String> {
        let entries = entries
            .iter()
            .map(ExportEntry::of)
            .collect::<Result<Vec<_>, _>>()?;
        self.serve(key, entries)
    }

    /// Takes the table of an admission stated again: each entry the served table lacks is
    /// added. A statement that lacks an entry of it is refused and changes nothing, since a
    /// guest may hold that entry mounted; entries leave with their admission.
    pub fn restate_table(
        &mut self,
        key: &AdmissionKey,
        entries: &[wire::ExportEntry],
    ) -> Result<(), String> {
        let stated = entries
            .iter()
            .map(ExportEntry::of)
            .collect::<Result<Vec<_>, _>>()?;
        let served = self.table(key);
        if let Some(served) = served.entries.iter().find(|held| !stated.contains(held)) {
            return Err(format!(
                "the statement lacks the export entry {} (`{}`), which the admission serves",
                served.index, served.name
            ));
        }
        self.serve(key, stated)
    }

    /// Adds entries to a served admission's table, each with its image held.
    pub fn add_entries(
        &mut self,
        key: &AdmissionKey,
        entries: &[wire::ExportEntry],
    ) -> Result<(), String> {
        let added = entries
            .iter()
            .map(ExportEntry::of)
            .collect::<Result<Vec<_>, _>>()?;
        // A caller waits for these: it is told of an image that cannot be read, and may bring it.
        for entry in &added {
            let image = self.images.get(&entry.digest);
            if image.is_none_or(|image| image.is_refused()) {
                return Err(format!("the image of entry {} is not held", entry.index));
            }
        }
        let mut table = self.table(key).entries.clone();
        for entry in added {
            // The same entry again changes nothing.
            if !table.contains(&entry) {
                table.push(entry);
            }
        }
        self.serve(key, table)
    }

    /// Serves `entries` to `key` where they make a table. An image that nobody handed over is
    /// lost: the files of its entry answer I/O errors until it comes, and everything else of the
    /// admission is served, since a guest's network does not hang on one toolkit.
    fn serve(&mut self, key: &AdmissionKey, entries: Vec<ExportEntry>) -> Result<(), String> {
        check(&entries)?;
        for entry in &entries {
            if self.images.contains_key(&entry.digest) {
                continue;
            }
            METRICS.export_images_lost_total.inc();
            tracing::error!(
                index = entry.index,
                name = %entry.name,
                digest = %hex::encode(entry.digest),
                "the image of an export entry was not handed over: its files cannot be read"
            );
            let lost = Err("the node did not hand it over".to_owned());
            self.images
                .insert(entry.digest, ExportImage::new(entry.digest, lost));
        }
        let images = entries
            .iter()
            .filter_map(|entry| self.images.get_key_value(&entry.digest))
            .map(|(digest, image)| (*digest, Arc::clone(image)))
            .collect();
        let key = self.current(key).clone();
        self.tables
            .insert(key, Arc::new(ExportTable { entries, images }));
        Ok(())
    }

    /// Forgets an admission's table.
    pub fn remove_table(&mut self, key: &AdmissionKey) {
        let key = self.current(key).clone();
        self.aliases
            .retain(|alias, target| *alias != key && *target != key);
        self.tables.remove(&key);
    }

    /// Forgets every image that no table names. A call that reads one still ends its read.
    pub fn forget_unnamed(&mut self) {
        let tables = &self.tables;
        self.images.retain(|digest, _| {
            tables
                .values()
                .any(|table| table.images.contains_key(digest))
        });
    }

    /// The images held.
    pub fn images(&self) -> usize {
        self.images.len()
    }

    /// An admission's table as it is now; an empty one where it has none.
    pub fn table(&self, key: &AdmissionKey) -> Arc<ExportTable> {
        self.tables
            .get(self.current(key))
            .cloned()
            .unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "export.test.rs"]
mod tests;
