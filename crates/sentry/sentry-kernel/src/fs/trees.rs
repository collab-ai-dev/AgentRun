//! The sentry trees as the view sees them: `/dev`, `/proc`, `/sys`, `mqueue`, a devpts instance,
//! a namespace mount, and the empty directory that covers a masked path. The pseudo files fill
//! them through [`Trees`]; until they do, each tree shows its root as a read-only directory and
//! nothing below it.

use std::fmt;
use std::sync::Arc;

use super::fd::OpenFile;
use super::types::{S_IFDIR, Stat, make_dev};
use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};

/// A sentry tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tree {
    Dev,
    Proc,
    Sys,
    Mqueue,
    /// A devpts instance, by its number in the sentry (0 the first, `/dev/pts`).
    Devpts(u32),
    /// A bind of a namespace's file: a file with nothing below it.
    Namespace,
    /// The read-only empty directory that covers a masked directory.
    Empty,
}

impl Tree {
    /// The `statfs` magic of the tree.
    pub fn magic(self) -> i64 {
        match self {
            Tree::Proc => 0x9fa0,
            Tree::Sys => 0x6265_6572,
            Tree::Dev | Tree::Empty => 0x0102_1994,
            Tree::Devpts(_) => 0x1cd1,
            Tree::Mqueue => 0x1980_0202,
            Tree::Namespace => 0x6e73_6673,
        }
    }

    /// The filesystem type `mountinfo` names.
    pub fn fs_type(self) -> &'static [u8] {
        match self {
            Tree::Proc => b"proc",
            Tree::Sys => b"sysfs",
            Tree::Dev | Tree::Empty => b"tmpfs",
            Tree::Devpts(_) => b"devpts",
            Tree::Mqueue => b"mqueue",
            Tree::Namespace => b"nsfs",
        }
    }

    /// The device its nodes show.
    fn dev(self) -> u64 {
        make_dev(
            0,
            match self {
                Tree::Dev => 5,
                Tree::Proc => 22,
                Tree::Sys => 21,
                Tree::Mqueue => 19,
                Tree::Devpts(n) => 0xFFF10 + n % 0xE0,
                Tree::Namespace => 4,
                Tree::Empty => 24,
            },
        )
    }
}

/// What a name of a tree is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// A directory or a file, with its stat.
    Plain(Stat),
    /// A link and its text.
    Link(Vec<u8>),
    /// A magic link (`/proc/<pid>/fd/N`, `cwd`, `root`, `exe`): the view path of its object, or
    /// none for an object with no path.
    Magic(Option<Vec<u8>>),
    /// A magic link to an object no path opens (a pipe, a socket, an anonymous file, a memfd, a
    /// regular file, which opens again through its descriptor): its link text and the object's
    /// stat, which a followed stat answers. A walk ends at it, and its open is the tree's.
    /// `in_tree`: the object is a file of the same tree, so reaching it crosses no mount.
    Object {
        text: Vec<u8>,
        stat: Stat,
        in_tree: bool,
    },
}

/// The pseudo files' part of the view: the nodes of each tree. `inner` is the path inside the
/// tree, absolute (`/` is the tree's root).
pub trait Trees: Send + Sync + fmt::Debug {
    /// The node at `inner`, following no link.
    fn lookup(&self, ctx: &ThreadContext, tree: Tree, inner: &[u8]) -> SysResult<Node>;

    /// Opens the node at `inner`, a link followed by the caller.
    fn open(
        &self,
        ctx: &mut ThreadContext,
        tree: Tree,
        inner: &[u8],
        flags: u32,
        mode: u32,
    ) -> SysResult<Arc<OpenFile>>;
}

/// The tree's root with nothing below it, while no pseudo file fills the trees.
fn bare(tree: Tree, inner: &[u8]) -> SysResult<Node> {
    if inner == b"/" || inner.is_empty() {
        Ok(Node::Plain(Stat {
            dev: tree.dev(),
            ino: 1,
            nlink: 2,
            mode: S_IFDIR | 0o555,
            blksize: 4096,
            ..Stat::default()
        }))
    } else {
        Err(Errno::ENOENT)
    }
}

/// The node of a namespace mount: a file with nothing below it, whose inode is the namespace's
/// ID, read from the link text `<kind>:[<id>]` the mount keeps as its inner path.
pub(crate) fn namespace_node(inner: &[u8]) -> SysResult<Node> {
    let text = inner.strip_prefix(b"/").unwrap_or(inner);
    if text.contains(&b'/') {
        return Err(Errno::ENOTDIR);
    }
    let id = text
        .iter()
        .position(|&b| b == b'[')
        .and_then(|i| std::str::from_utf8(&text[i + 1..text.len().saturating_sub(1)]).ok())
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(0);
    Ok(Node::Plain(Stat {
        dev: Tree::Namespace.dev(),
        ino: id,
        nlink: 1,
        mode: super::types::S_IFREG | 0o444,
        blksize: 4096,
        ..Stat::default()
    }))
}

/// The namespace file a namespace mount of the caller's view at `inner` holds.
fn namespace_file(ctx: &ThreadContext, inner: &[u8]) -> Option<Arc<OpenFile>> {
    let text = inner.strip_prefix(b"/").unwrap_or(inner);
    let view = ctx.thread.fs.context.get().state().view.clone();
    view.mounts().into_iter().find_map(|m| match &m.source {
        super::view::Source::Tree {
            tree: Tree::Namespace,
            inner: i,
        } if **i == *text => m.holds.clone(),
        _ => None,
    })
}

/// The node at `inner` of `tree`.
pub fn lookup(ctx: &ThreadContext, tree: Tree, inner: &[u8]) -> SysResult<Node> {
    if tree == Tree::Empty {
        return bare(tree, inner);
    }
    if tree == Tree::Namespace {
        return namespace_node(inner);
    }
    match ctx.kernel.fs.trees.get() {
        Some(t) => t.lookup(ctx, tree, inner),
        None => bare(tree, inner),
    }
}

/// Opens the node at `inner` of `tree`.
pub fn open(
    ctx: &mut ThreadContext,
    tree: Tree,
    inner: &[u8],
    flags: u32,
    mode: u32,
) -> SysResult<Arc<OpenFile>> {
    if tree == Tree::Namespace {
        namespace_node(inner)?;
        if flags & super::types::O_ACCMODE != super::types::O_RDONLY {
            return Err(Errno::EACCES);
        }
        let held = namespace_file(ctx, inner).ok_or(Errno::ENOENT)?;
        let ns = crate::io::file::object_as::<crate::proc::ns::NsFile>(&held)
            .map(|f| f.ns.clone())
            .ok_or(Errno::ENOENT)?;
        return Ok(crate::proc::ns::ns_file(
            &ctx.kernel,
            ns,
            super::fd::open_status(flags),
        ));
    }
    let trees = ctx.kernel.fs.trees.get().cloned();
    match trees {
        Some(t) if tree != Tree::Empty => t.open(ctx, tree, inner, flags, mode),
        _ => {
            bare(tree, inner)?;
            Err(Errno::EACCES)
        }
    }
}
