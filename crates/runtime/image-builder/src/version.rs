//! The read-only images of a template's next version, published from a sandbox: the version's
//! layers kept, one layer built from the sandbox's change (the tar stream [`crate::SandboxLayer`]
//! wrote), and an image of metadata over all of them, checked against them.
//!
//! A root holds at most [`MAX_LAYERS`] layers. Over a version that holds fewer, the change is a
//! layer of its own above the version's; over one that holds as many, the change folds into the
//! top layer, which a new layer replaces: the top layer's tree with the change placed over it as
//! overlayfs shows an upper over a lower, keeping the change's whiteouts and opaque directories
//! (they still hide what the layers below hold).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};

use agentrun_layer_codec::ByteSource;

use crate::apply::{LayerStats, OVERLAY_OPAQUE, apply_overlay_layer};
use crate::content::ContentStore;
use crate::erofs::{ErofsImage, FileSource, Inode, decode_rdev};
use crate::error::{Result, bad_erofs, refuse};
use crate::overlay::{LayerImage, write_layer, write_metadata};
use crate::recipe::{ImageRole, Recipe};
use crate::tree::{
    FileData, Metadata, Node, NodeId, NodeKind, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK,
    S_IFMT, S_IFREG, S_IFSOCK, StagingTree,
};

/// The most layers a root holds.
pub const MAX_LAYERS: usize = 4;

/// The longest symbolic link target a layer holds.
const MAX_LINK: u64 = 4096;

/// What a next version is built from.
#[derive(Clone, Copy, Debug)]
pub struct NextVersion<'a> {
    /// The publication's identity (the version's artifact ID): every image it builds derives
    /// its UUID from it.
    pub input: &'a str,
    /// The version's layer images, base first.
    pub layers: &'a [PathBuf],
    /// The root's direct subtrees, ascending.
    pub direct: &'a [String],
}

/// A layer of the next version.
#[derive(Clone, Debug)]
pub enum NextLayer {
    /// The version's own layer, kept as it is.
    Kept(PathBuf),
    /// A layer this build wrote.
    Built(LayerImage),
}

impl NextLayer {
    /// The layer's image file.
    pub fn path(&self) -> &Path {
        match self {
            NextLayer::Kept(path) => path,
            NextLayer::Built(image) => &image.path,
        }
    }
}

/// The next version's read-only images.
#[derive(Clone, Debug)]
pub struct NextImages {
    /// Its layers, base first.
    pub layers: Vec<NextLayer>,
    /// The image of metadata over them.
    pub metadata: LayerImage,
    /// What the change held.
    pub change: LayerStats,
    /// Whether the change folded into the version's top layer.
    pub folded: bool,
}

impl NextVersion<'_> {
    /// Builds the next version's images into `out` (an existing, empty directory) from the
    /// change's tar stream, file data held in `store`.
    pub fn build(
        &self,
        change: &mut dyn Read,
        store: &mut ContentStore,
        out: &Path,
    ) -> Result<NextImages> {
        let count = self.layers.len();
        if count == 0 || count > MAX_LAYERS {
            return refuse(
                "a version's layers",
                format!("{count} layers, not 1 to {MAX_LAYERS}"),
            );
        }
        let top = ErofsImage::open(FileSource::open(&self.layers[count - 1])?)?;
        let top_root = top.root()?;
        let mut tree = StagingTree::new(metadata_of(&top, &top_root)?);
        let change = apply_overlay_layer(&mut tree, store, change)?;
        let folded = count == MAX_LAYERS;
        let (kept, index) = if folded {
            let mut lower = read_layer(&top, store)?;
            fold_into(&mut lower, &tree)?;
            tree = lower;
            (count - 1, count)
        } else {
            (count, count + 1)
        };
        let Ok(index) = u8::try_from(index) else {
            return refuse("a version's layers", "too many layers");
        };
        let recipe = Recipe::new(self.input, ImageRole::Layer(index), self.direct);
        let built = write_layer(&tree, store, &recipe, 0, Vec::new(), out)?;
        drop(tree);
        let mut layers: Vec<NextLayer> = self.layers[..kept]
            .iter()
            .cloned()
            .map(NextLayer::Kept)
            .collect();
        layers.push(NextLayer::Built(built));
        let paths: Vec<PathBuf> = layers.iter().map(|l| l.path().to_path_buf()).collect();
        let metadata = write_metadata(self.input, self.direct, &paths, store, out)?;
        Ok(NextImages {
            layers,
            metadata,
            change,
            folded,
        })
    }
}

fn metadata_of<S: ByteSource>(image: &ErofsImage<S>, inode: &Inode) -> Result<Metadata> {
    Ok(Metadata {
        mode: inode.mode & 0o7777,
        uid: inode.uid,
        gid: inode.gid,
        mtime: inode.mtime,
        mtime_nsec: inode.mtime_nsec,
        xattrs: image.xattrs(inode)?.into_iter().collect::<BTreeMap<_, _>>(),
    })
}

/// A reader of one inode's data.
struct InodeReader<'a, S: ByteSource> {
    image: &'a ErofsImage<S>,
    inode: &'a Inode,
    at: u64,
}

impl<S: ByteSource> Read for InodeReader<'_, S> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.inode.size.saturating_sub(self.at);
        let n = (buf.len() as u64).min(left).min(1 << 20) as usize;
        if n == 0 {
            return Ok(0);
        }
        self.image
            .read_data(self.inode, self.at, &mut buf[..n])
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        self.at += n as u64;
        Ok(n)
    }
}

/// Reads a layer image whole into a tree, its file data copied into `store`; names of one
/// node stay links of one node.
pub(crate) fn read_layer<S: ByteSource>(
    image: &ErofsImage<S>,
    store: &mut ContentStore,
) -> Result<StagingTree> {
    let root = image.root()?;
    let mut tree = StagingTree::new(metadata_of(image, &root)?);
    let mut nodes: HashMap<u64, NodeId> = HashMap::from([(root.nid, tree.root())]);
    let mut queue = VecDeque::from([(root, tree.root())]);
    while let Some((dir, dir_id)) = queue.pop_front() {
        for entry in image.read_dir(&dir)? {
            if entry.name == b"." || entry.name == b".." {
                continue;
            }
            if let Some(existing) = nodes.get(&entry.nid).copied() {
                if tree.node(existing)?.kind.is_dir() {
                    return bad_erofs(format!("directory node {} reached twice", entry.nid));
                }
                tree.attach(dir_id, &entry.name, existing)?;
                continue;
            }
            let inode = image.inode(entry.nid)?;
            let kind = match inode.mode & S_IFMT {
                S_IFDIR => NodeKind::Directory(BTreeMap::new()),
                S_IFREG => {
                    let mut reader = InodeReader {
                        image,
                        inode: &inode,
                        at: 0,
                    };
                    NodeKind::File(FileData::Stored(store.store(&mut reader, inode.size)?))
                }
                S_IFLNK => NodeKind::Symlink(image.read_all(&inode, MAX_LINK)?),
                S_IFCHR | S_IFBLK => {
                    let (major, minor) = decode_rdev(inode.raw);
                    if inode.mode & S_IFMT == S_IFCHR {
                        NodeKind::CharDevice { major, minor }
                    } else {
                        NodeKind::BlockDevice { major, minor }
                    }
                }
                S_IFIFO => NodeKind::Fifo,
                S_IFSOCK => NodeKind::Socket,
                other => return bad_erofs(format!("node {} has file type {other:#o}", inode.nid)),
            };
            let is_dir = kind.is_dir();
            let id = tree.add(Node::new(metadata_of(image, &inode)?, kind))?;
            tree.attach(dir_id, &entry.name, id)?;
            nodes.insert(entry.nid, id);
            if is_dir {
                queue.push_back((inode, id));
            }
        }
    }
    Ok(tree)
}

fn is_opaque(meta: &Metadata) -> bool {
    meta.xattrs.get(OVERLAY_OPAQUE).map(Vec::as_slice) == Some(b"y")
}

/// Places the change `src` over the layer `dst` as overlayfs shows an upper over a lower,
/// keeping what still hides the layers below: a whiteout replaces what `dst` holds at its name
/// and stays a whiteout; an opaque directory replaces `dst`'s entry whole and stays opaque; a
/// directory over a directory merges into it, takes its metadata, and stays opaque where
/// `dst`'s was; anything else replaces what `dst` holds. The root keeps `dst`'s metadata.
pub(crate) fn fold_into(dst: &mut StagingTree, src: &StagingTree) -> Result<()> {
    let mut links: HashMap<NodeId, NodeId> = HashMap::new();
    let mut pending = vec![(dst.root(), src.root())];
    while let Some((ddir, sdir)) = pending.pop() {
        let entries: Vec<(Vec<u8>, NodeId)> = match src.entries_of(sdir) {
            Some(entries) => entries.iter().map(|(n, id)| (n.clone(), *id)).collect(),
            None => continue,
        };
        for (name, sid) in entries {
            let snode = src.node(sid)?;
            if !snode.kind.is_dir() {
                copy_node(dst, ddir, &name, src, sid, &mut links)?;
                continue;
            }
            match dst.lookup(ddir, &name) {
                Some(existing) if !is_opaque(&snode.meta) && dst.node(existing)?.kind.is_dir() => {
                    let was_opaque = is_opaque(&dst.node(existing)?.meta);
                    let mut meta = snode.meta.clone();
                    if was_opaque {
                        meta.xattrs
                            .insert(OVERLAY_OPAQUE.to_vec(), b"y".to_vec());
                    }
                    *dst.meta_mut(existing)? = meta;
                    pending.push((existing, sid));
                }
                _ => {
                    let id = dst.add(Node::new(
                        snode.meta.clone(),
                        NodeKind::Directory(BTreeMap::new()),
                    ))?;
                    dst.attach(ddir, &name, id)?;
                    pending.push((id, sid));
                }
            }
        }
    }
    Ok(())
}

/// Names `src`'s leaf `sid` as `name` in `ddir`, replacing what held it; a second name of one
/// source node names the node copied first.
fn copy_node(
    dst: &mut StagingTree,
    ddir: NodeId,
    name: &[u8],
    src: &StagingTree,
    sid: NodeId,
    links: &mut HashMap<NodeId, NodeId>,
) -> Result<()> {
    if let Some(existing) = links.get(&sid).copied() {
        return dst.attach(ddir, name, existing);
    }
    let snode = src.node(sid)?;
    let id = dst.add(Node::new(snode.meta.clone(), snode.kind.clone()))?;
    dst.attach(ddir, name, id)?;
    links.insert(sid, id);
    Ok(())
}

#[cfg(test)]
#[path = "version.test.rs"]
mod tests;
