//! The staging tree: an image's filesystem held in memory, with its file data in a
//! [`ContentStore`](crate::ContentStore).
//!
//! Every path is resolved inside the tree's root as `openat2` with `RESOLVE_IN_ROOT` resolves
//! it: a symbolic link met on the way is followed with its absolute target taken from the
//! tree's root and its `..` held at the root, so no path leaves the tree. Nothing of the host's
//! filesystem is touched, so an image needs no privilege to stage and cannot reach outside
//! its tree.

use std::collections::{BTreeMap, VecDeque};

use crate::content::Content;
use crate::error::{Result, bad_input, refuse};

/// The longest name of one entry.
pub const MAX_NAME_BYTES: usize = 255;
/// The longest path of an entry.
pub const MAX_PATH_BYTES: usize = 4096;
/// The most symbolic links one resolution follows.
pub const MAX_SYMLINK_FOLLOWS: u32 = 40;
/// The most nodes a tree holds.
pub const MAX_NODES: u64 = 16 << 20;

/// File-type bits of a mode.
pub const S_IFMT: u16 = 0o170_000;
/// A socket.
pub const S_IFSOCK: u16 = 0o140_000;
/// A symbolic link.
pub const S_IFLNK: u16 = 0o120_000;
/// A regular file.
pub const S_IFREG: u16 = 0o100_000;
/// A block device.
pub const S_IFBLK: u16 = 0o060_000;
/// A directory.
pub const S_IFDIR: u16 = 0o040_000;
/// A character device.
pub const S_IFCHR: u16 = 0o020_000;
/// A FIFO.
pub const S_IFIFO: u16 = 0o010_000;

/// A node of a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u32);

impl NodeId {
    /// The node's index in its tree.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What every node carries besides its kind.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Metadata {
    /// The permission bits, set-ID and sticky bits included (`0o7777`).
    pub mode: u16,
    /// The owner.
    pub uid: u32,
    /// The group.
    pub gid: u32,
    /// The modification time, seconds since the epoch.
    pub mtime: i64,
    /// The modification time's nanoseconds.
    pub mtime_nsec: u32,
    /// Extended attributes by full name.
    pub xattrs: BTreeMap<Vec<u8>, Vec<u8>>,
}

impl Metadata {
    /// Metadata with these permission bits, owned by root, at the epoch, with no xattr.
    pub fn with_mode(mode: u16) -> Self {
        Metadata {
            mode: mode & 0o7777,
            ..Metadata::default()
        }
    }
}

/// Where a regular file's bytes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileData {
    /// Held in the content store.
    Stored(Content),
    /// Held, contiguous and block-aligned, by another image: `device` (1 for the first layer)
    /// from block `blkaddr`.
    Mapped {
        device: u16,
        blkaddr: u32,
        size: u64,
    },
}

impl FileData {
    /// The file's size.
    pub fn size(&self) -> u64 {
        match self {
            FileData::Stored(content) => content.size(),
            FileData::Mapped { size, .. } => *size,
        }
    }

    /// Whether two files hold the same bytes: stored files by size and SHA-256, mapped files by
    /// their location.
    pub fn same_bytes(&self, other: &FileData) -> bool {
        match (self, other) {
            (FileData::Stored(a), FileData::Stored(b)) => {
                a.size() == b.size() && a.digest() == b.digest()
            }
            (a @ FileData::Mapped { .. }, b @ FileData::Mapped { .. }) => a == b,
            _ => false,
        }
    }
}

/// What a node is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// A directory and its entries by name, in byte order.
    Directory(BTreeMap<Vec<u8>, NodeId>),
    /// A regular file.
    File(FileData),
    /// A symbolic link and its target.
    Symlink(Vec<u8>),
    /// A character device.
    CharDevice { major: u32, minor: u32 },
    /// A block device.
    BlockDevice { major: u32, minor: u32 },
    /// A FIFO.
    Fifo,
    /// A socket.
    Socket,
}

impl NodeKind {
    /// The file-type bits of the kind.
    pub fn type_bits(&self) -> u16 {
        match self {
            NodeKind::Directory(_) => S_IFDIR,
            NodeKind::File(_) => S_IFREG,
            NodeKind::Symlink(_) => S_IFLNK,
            NodeKind::CharDevice { .. } => S_IFCHR,
            NodeKind::BlockDevice { .. } => S_IFBLK,
            NodeKind::Fifo => S_IFIFO,
            NodeKind::Socket => S_IFSOCK,
        }
    }

    /// Whether the kind is a directory.
    pub fn is_dir(&self) -> bool {
        matches!(self, NodeKind::Directory(_))
    }

    /// Whether the node is an overlay whiteout: a character device 0/0.
    pub fn is_whiteout(&self) -> bool {
        matches!(self, NodeKind::CharDevice { major: 0, minor: 0 })
    }
}

/// A node: its metadata, its kind and how many names it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// The node's metadata.
    pub meta: Metadata,
    /// The node's kind.
    pub kind: NodeKind,
    links: u32,
}

impl Node {
    /// A node with no name yet.
    pub fn new(meta: Metadata, kind: NodeKind) -> Self {
        Node {
            meta,
            kind,
            links: 0,
        }
    }

    /// The number of names a non-directory has (1 for a directory).
    pub fn links(&self) -> u32 {
        self.links
    }

    /// The node's full mode: its file-type bits and permission bits.
    pub fn mode(&self) -> u16 {
        self.kind.type_bits() | (self.meta.mode & 0o7777)
    }

    /// Whether two nodes are the same entry: kind, bytes and metadata. Entries of directories
    /// are not compared.
    pub fn same_entry(&self, other: &Node) -> bool {
        if self.meta != other.meta {
            return false;
        }
        match (&self.kind, &other.kind) {
            (NodeKind::Directory(_), NodeKind::Directory(_)) => true,
            (NodeKind::File(a), NodeKind::File(b)) => a.same_bytes(b),
            (a, b) => a == b,
        }
    }
}

/// An entry's place: its parent directory, its name, and its path from the root as resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The parent directory.
    pub dir: NodeId,
    /// The entry's name.
    pub name: Vec<u8>,
    /// The entry's resolved path from the root, `/`-separated, without a leading `/`.
    pub path: Vec<u8>,
}

/// Splits a path an image names into its components: a leading `/` or `./` and `.`
/// components are dropped; a `..` component, an empty name past its bound or a path past its
/// bound refuses the image. The root is no component.
pub fn split_path(raw: &[u8]) -> Result<Vec<Vec<u8>>> {
    if raw.len() > MAX_PATH_BYTES {
        return refuse("a path", format!("longer than {MAX_PATH_BYTES} bytes"));
    }
    if raw.contains(&0) {
        return refuse("a path", "it holds a NUL byte");
    }
    let mut out = Vec::new();
    for part in raw.split(|&b| b == b'/') {
        match part {
            b"" | b"." => {}
            b".." => {
                return refuse(
                    "a path",
                    format!("`{}` has a `..` component", String::from_utf8_lossy(raw)),
                );
            }
            name if name.len() > MAX_NAME_BYTES => {
                return refuse(
                    "a path",
                    format!("a name longer than {MAX_NAME_BYTES} bytes"),
                );
            }
            name => out.push(name.to_vec()),
        }
    }
    Ok(out)
}

/// The text of a path made of components.
pub fn join_path(components: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, c) in components.iter().enumerate() {
        if i > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(c);
    }
    out
}

/// An image's filesystem in memory.
#[derive(Clone, Debug)]
pub struct StagingTree {
    nodes: Vec<Option<Node>>,
    free: Vec<u32>,
    live: u64,
    root: NodeId,
}

impl StagingTree {
    /// A tree holding only its root directory, with `meta`.
    pub fn new(meta: Metadata) -> Self {
        let mut root = Node::new(meta, NodeKind::Directory(BTreeMap::new()));
        root.links = 1;
        StagingTree {
            nodes: vec![Some(root)],
            free: Vec::new(),
            live: 1,
            root: NodeId(0),
        }
    }

    /// The root directory.
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// The number of live nodes, the root included.
    pub fn node_count(&self) -> u64 {
        self.live
    }

    /// The node `id`.
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.index()).and_then(Option::as_ref)
    }

    /// The node `id`, which the tree must hold.
    pub fn node(&self, id: NodeId) -> Result<&Node> {
        match self.get(id) {
            Some(node) => Ok(node),
            None => bad_input(format!("node {} that the tree does not hold", id.0)),
        }
    }

    fn node_mut(&mut self, id: NodeId) -> Result<&mut Node> {
        match self.nodes.get_mut(id.index()).and_then(Option::as_mut) {
            Some(node) => Ok(node),
            None => bad_input(format!("node {} that the tree does not hold", id.0)),
        }
    }

    /// The node's metadata, to change in place.
    pub fn meta_mut(&mut self, id: NodeId) -> Result<&mut Metadata> {
        Ok(&mut self.node_mut(id)?.meta)
    }

    /// The entries of directory `id`; `None` where it is not a directory.
    pub fn entries_of(&self, id: NodeId) -> Option<&BTreeMap<Vec<u8>, NodeId>> {
        match &self.get(id)?.kind {
            NodeKind::Directory(entries) => Some(entries),
            _ => None,
        }
    }

    /// The entry `name` of directory `dir`.
    pub fn lookup(&self, dir: NodeId, name: &[u8]) -> Option<NodeId> {
        self.entries_of(dir)?.get(name).copied()
    }

    /// Adds a node with no name.
    pub fn add(&mut self, node: Node) -> Result<NodeId> {
        if self.live >= MAX_NODES {
            return refuse("a tree", format!("more than {MAX_NODES} entries"));
        }
        self.live += 1;
        if let Some(slot) = self.free.pop() {
            self.nodes[slot as usize] = Some(node);
            return Ok(NodeId(slot));
        }
        let Ok(index) = u32::try_from(self.nodes.len()) else {
            return refuse("a tree", "more nodes than an index holds");
        };
        self.nodes.push(Some(node));
        Ok(NodeId(index))
    }

    /// Names `id` as `name` in directory `dir`, removing what held the name. A directory gets
    /// one name only.
    pub fn attach(&mut self, dir: NodeId, name: &[u8], id: NodeId) -> Result<()> {
        if name.is_empty() || name.len() > MAX_NAME_BYTES || name == b"." || name == b".." {
            return refuse("an entry", "a name that is empty, `.`, `..` or too long");
        }
        if name.contains(&b'/') || name.contains(&0) {
            return refuse("an entry", "a name holding `/` or NUL");
        }
        if self.lookup(dir, name) == Some(id) {
            return Ok(());
        }
        let node = self.node(id)?;
        if node.kind.is_dir() && node.links > 0 {
            return refuse("an entry", "a second name for a directory");
        }
        self.detach(dir, name)?;
        self.node_mut(id)?.links += 1;
        match &mut self.node_mut(dir)?.kind {
            NodeKind::Directory(entries) => {
                entries.insert(name.to_vec(), id);
                Ok(())
            }
            _ => bad_input("an entry attached to a node that is not a directory"),
        }
    }

    /// Removes the entry `name` of directory `dir`, if any; a node that loses its last name is
    /// freed with everything under it.
    pub fn detach(&mut self, dir: NodeId, name: &[u8]) -> Result<()> {
        let removed = match &mut self.node_mut(dir)?.kind {
            NodeKind::Directory(entries) => entries.remove(name),
            _ => return bad_input("a removal from a node that is not a directory"),
        };
        let Some(first) = removed else {
            return Ok(());
        };
        let mut pending = vec![first];
        while let Some(id) = pending.pop() {
            let node = self.node_mut(id)?;
            node.links = node.links.saturating_sub(1);
            if node.links > 0 {
                continue;
            }
            if let Some(Node {
                kind: NodeKind::Directory(entries),
                ..
            }) = self.nodes[id.index()].take()
            {
                pending.extend(entries.into_values());
            }
            self.free.push(id.0);
            self.live -= 1;
        }
        Ok(())
    }

    /// Places a node at `place`: over a directory, a directory takes the new metadata and keeps
    /// its entries; anything else replaces what held the name.
    pub fn put(&mut self, place: &Place, node: Node) -> Result<NodeId> {
        if let Some(existing) = self.lookup(place.dir, &place.name)
            && node.kind.is_dir()
            && self.node(existing)?.kind.is_dir()
        {
            self.node_mut(existing)?.meta = node.meta;
            return Ok(existing);
        }
        let id = self.add(node)?;
        self.attach(place.dir, &place.name, id)?;
        Ok(id)
    }

    /// Resolves `components` as a directory, following every symbolic link inside the root.
    /// A missing component is made a directory with `create`'s metadata where it is given;
    /// otherwise the answer is `None`. A component that is not a directory refuses the image.
    /// Answers the directory and its resolved path.
    pub fn resolve_dir(
        &mut self,
        components: &[Vec<u8>],
        create: Option<&Metadata>,
    ) -> Result<Option<(NodeId, Vec<Vec<u8>>)>> {
        let mut walker = Walker::new(components, true);
        loop {
            match walker.step(self)? {
                Step::Done => return Ok(Some(walker.finish(self.root))),
                Step::Missing { dir, name } => {
                    let Some(meta) = create else {
                        return Ok(None);
                    };
                    let id = self.add(Node::new(
                        meta.clone(),
                        NodeKind::Directory(BTreeMap::new()),
                    ))?;
                    self.attach(dir, &name, id)?;
                    walker.enter(id, name);
                }
                Step::Found { name, .. } | Step::NotDirectory { name } => {
                    return refuse(
                        "a path",
                        format!(
                            "a parent `{}` that is not a directory",
                            String::from_utf8_lossy(&name)
                        ),
                    );
                }
            }
        }
    }

    /// The place of the entry at `components` (at least one), its parents resolved inside the
    /// root and made where `create` is given.
    pub fn place(
        &mut self,
        components: &[Vec<u8>],
        create: Option<&Metadata>,
    ) -> Result<Option<Place>> {
        let Some((name, parents)) = components.split_last() else {
            return bad_input("the place of the root");
        };
        let Some((dir, mut path)) = self.resolve_dir(parents, create)? else {
            return Ok(None);
        };
        path.push(name.clone());
        Ok(Some(Place {
            dir,
            name: name.clone(),
            path: join_path(&path),
        }))
    }

    /// The node at `path` (a path the builder names; `..` steps up and is held at the root),
    /// resolved inside the root, its last component followed where `follow` is set and it is a
    /// symbolic link. `None` where nothing is there or a parent is not a directory.
    pub fn find(&self, path: &[u8], follow: bool) -> Result<Option<NodeId>> {
        if path.len() > MAX_PATH_BYTES {
            return refuse("a path", format!("longer than {MAX_PATH_BYTES} bytes"));
        }
        let components: Vec<Vec<u8>> = path
            .split(|&b| b == b'/')
            .filter(|part| !part.is_empty())
            .map(<[u8]>::to_vec)
            .collect();
        let mut walker = Walker::new(&components, follow);
        match walker.step(self)? {
            Step::Done => Ok(Some(walker.finish(self.root).0)),
            Step::Found { id, .. } => Ok(Some(id)),
            Step::Missing { .. } | Step::NotDirectory { .. } => Ok(None),
        }
    }

    /// Every entry under the root, depth first with each directory's entries in name order:
    /// the path (without a leading `/`) and the node. A node with several names appears under
    /// each.
    pub fn walk(&self) -> Result<Vec<(Vec<u8>, NodeId)>> {
        let mut out = Vec::new();
        let mut pending: Vec<(Vec<u8>, NodeId)> = Vec::new();
        if let Some(entries) = self.entries_of(self.root) {
            for (name, id) in entries.iter().rev() {
                pending.push((name.clone(), *id));
            }
        }
        while let Some((path, id)) = pending.pop() {
            if let Some(entries) = self.entries_of(id) {
                for (name, child) in entries.iter().rev() {
                    let mut child_path = path.clone();
                    child_path.push(b'/');
                    child_path.extend_from_slice(name);
                    pending.push((child_path, *child));
                }
            }
            out.push((path, id));
        }
        Ok(out)
    }
}

/// Where a walk stopped.
enum Step {
    /// Every component resolved to a directory.
    Done,
    /// The last component is an entry that is not a directory (or a link not followed).
    Found { id: NodeId, name: Vec<u8> },
    /// A component is missing from `dir`.
    Missing { dir: NodeId, name: Vec<u8> },
    /// A component before the last is not a directory.
    NotDirectory { name: Vec<u8> },
}

/// One resolution of a path inside a tree's root: the directories it entered, the components
/// left, and the links it followed.
struct Walker {
    stack: Vec<(NodeId, Vec<u8>)>,
    queue: VecDeque<Vec<u8>>,
    follows: u32,
    follow_last: bool,
}

impl Walker {
    fn new(components: &[Vec<u8>], follow_last: bool) -> Self {
        Walker {
            stack: Vec::new(),
            queue: components.iter().cloned().collect(),
            follows: 0,
            follow_last,
        }
    }

    fn enter(&mut self, id: NodeId, name: Vec<u8>) {
        self.stack.push((id, name));
    }

    fn finish(self, root: NodeId) -> (NodeId, Vec<Vec<u8>>) {
        let dir = self.stack.last().map_or(root, |(id, _)| *id);
        (dir, self.stack.into_iter().map(|(_, name)| name).collect())
    }

    /// Resolves components until the path ends, a component is missing or one is not a
    /// directory.
    fn step(&mut self, tree: &StagingTree) -> Result<Step> {
        while let Some(component) = self.queue.pop_front() {
            if component.is_empty() || component == b"." {
                continue;
            }
            if component == b".." {
                self.stack.pop();
                continue;
            }
            let current = self.stack.last().map_or(tree.root, |(id, _)| *id);
            let last = self.queue.iter().all(|c| c.is_empty() || c == b".");
            let Some(next) = tree.lookup(current, &component) else {
                return Ok(Step::Missing {
                    dir: current,
                    name: component,
                });
            };
            match &tree.node(next)?.kind {
                NodeKind::Directory(_) => self.stack.push((next, component)),
                NodeKind::Symlink(target) if !last || self.follow_last => {
                    self.follows += 1;
                    if self.follows > MAX_SYMLINK_FOLLOWS {
                        return refuse(
                            "a path",
                            format!("more than {MAX_SYMLINK_FOLLOWS} symbolic links"),
                        );
                    }
                    if target.first() == Some(&b'/') {
                        self.stack.clear();
                    }
                    for part in target.rsplit(|&b| b == b'/') {
                        self.queue.push_front(part.to_vec());
                    }
                }
                _ if last => {
                    return Ok(Step::Found {
                        id: next,
                        name: component,
                    });
                }
                _ => return Ok(Step::NotDirectory { name: component }),
            }
        }
        Ok(Step::Done)
    }
}

#[cfg(test)]
#[path = "tree.test.rs"]
mod tests;
