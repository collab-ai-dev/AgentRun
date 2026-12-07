//! The view's mounts: the first view from the launcher's binds and the sentry trees, binds of
//! the view with the guest copy of each bind of a directory, and the launcher's read-only and
//! masked paths.

use std::sync::Arc;

use super::fs_state;
use super::path::{self, target_of, walk};
use super::trees::Tree;
use super::types::{MNT_NOEXEC, MNT_RDONLY, MNT_RELATIME, O_DIRECTORY, O_PATH};
use super::view::{
    FIRST_VIEW_ID, GuestFlags, Mount, MountLive, Source, View, below, copy_guest, new_mount_id,
};
use crate::context::ThreadContext;
use crate::platform::{Errno, Host, HostFd, SysResult};

/// The depth of a path: its count of names.
fn depth(path: &[u8]) -> usize {
    path::names(path).count()
}

/// The first view: the launcher's binds plus the `/dev`, `/proc` and `/sys` trees, placed by
/// depth (trees before real mounts at equal depth, so a real `/dev/shm` lands on the `/dev`
/// tree); each entry's parent is the longest placed prefix. A launcher that gave no bind leaves
/// the view empty.
pub fn first_view(host: &Arc<dyn Host>) -> SysResult<View> {
    let binds = host.launcher_binds();
    let view = View::new(FIRST_VIEW_ID, Vec::new());
    if binds.is_empty() {
        return Ok(view);
    }
    let mut entries: Vec<Mount> = Vec::new();
    for (tree, path) in [
        (Tree::Dev, &b"/dev"[..]),
        (Tree::Proc, b"/proc"),
        (Tree::Sys, b"/sys"),
    ] {
        entries.push(Mount {
            id: 0,
            parent: 0,
            path: path.into(),
            root_path: std::sync::Arc::from(&b"/"[..]),
            source: Source::Tree {
                tree,
                inner: b"/".as_slice().into(),
            },
            flags: if tree == Tree::Proc {
                MNT_RELATIME | super::types::MNT_NOSUID | super::types::MNT_NODEV | MNT_NOEXEC
            } else {
                MNT_RELATIME | super::types::MNT_NOSUID
            },
            locked: 0,
            fs_type: tree.fs_type().into(),
            // A tree of the first view has no source: `mounts` shows its type.
            src: b"".as_slice().into(),
            own: None,
            made: None,
            guest: GuestFlags::new(0),
            live: MountLive::new(0),
            held: false,
            holds: None,
            devpts: None,
        });
    }
    for b in binds {
        if !b.path.starts_with(b"/") {
            return Err(Errno::EINVAL);
        }
        entries.push(Mount {
            id: 0,
            parent: 0,
            path: path::lexical(b"/", &b.path).into(),
            root_path: std::sync::Arc::from(&b"/"[..]),
            source: Source::Real {
                root: HostFd::new(b.root, Arc::clone(host)),
                file: b.file.map(Into::into),
            },
            flags: b.flags,
            locked: 0,
            fs_type: b.fs_type.into(),
            src: b.source.into(),
            own: None,
            made: None,
            guest: GuestFlags::new(b.flags),
            live: MountLive::new(b.flags),
            held: false,
            holds: None,
            devpts: None,
        });
    }
    // Stable: trees came first, so they stay before real mounts of equal depth.
    entries.sort_by_key(|m| depth(&m.path));
    for mut m in entries {
        m.id = new_mount_id();
        view.add(m);
    }
    Ok(view)
}

/// A bind of the view's `source` (a target) at `place`, as the read-only paths make it: a
/// directory takes a guest copy of its own where the broker makes one (`ENODEV`: the view's record
/// alone); a file is the view's record alone; a tree's place is a tree mount at that place.
pub(super) fn bind_of(
    ctx: &ThreadContext,
    source: &path::Target,
    place: &[u8],
    is_dir: bool,
    flags: u32,
) -> SysResult<Mount> {
    let m = &source.mount;
    let mut own = None;
    let mut guest = GuestFlags::new(flags);
    let src = match &m.source {
        Source::Tree { tree, .. } => Source::Tree {
            tree: *tree,
            inner: path::tree_path(&source.rel).into(),
        },
        Source::Real { .. } if is_dir => {
            let host = ctx.kernel.host();
            let root = match (source.at_mount_root(), m.root()) {
                (true, Some(root)) => root.clone(),
                _ => path::open_target(ctx, source, O_PATH | O_DIRECTORY, 0)?.0,
            };
            if m.held {
                Source::Real { root, file: None }
            } else {
                let (root, its_own, its_guest) =
                    copy_guest(host, &ctx.kernel.fs.remount_lock, m, &root, flags)?;
                own = its_own;
                guest = its_guest;
                Source::Real { root, file: None }
            }
        }
        Source::Real { root, file } => {
            // A file: the directory's descriptor and the name.
            let (dir, name) = match file {
                Some(name) if source.at_mount_root() || source.rel == **name => {
                    (root.clone(), Arc::clone(name))
                }
                _ => {
                    let (_, name, _) = path::split(&source.path);
                    let parent = path::parent_path(&source.path).to_vec();
                    let view = ctx.thread.fs.context.get().state().view.clone();
                    let pt = target_of(&view, &parent, None)?;
                    let dir = match (pt.at_mount_root(), pt.mount.root()) {
                        (true, Some(root)) => root.clone(),
                        _ => path::open_target(ctx, &pt, O_PATH | O_DIRECTORY, 0)?.0,
                    };
                    (dir, name.into())
                }
            };
            // A bind of one file keeps the source mount's guest mount alive.
            own.clone_from(&m.own);
            Source::Real {
                root: dir,
                file: Some(name),
            }
        }
    };
    // The bind's root in its filesystem: the source mount's root path and the source's path
    // below the source mount.
    let root_path: Arc<[u8]> = match super::view::below(&m.path, &source.path) {
        Some(rest) if !rest.is_empty() => {
            let mut p = m.root_path.to_vec();
            if p.last() != Some(&b'/') {
                p.push(b'/');
            }
            p.extend_from_slice(rest);
            p.into()
        }
        _ => Arc::clone(&m.root_path),
    };
    Ok(Mount {
        id: new_mount_id(),
        parent: 0,
        path: place.into(),
        root_path,
        source: src,
        flags,
        locked: m.locked,
        fs_type: Arc::clone(&m.fs_type),
        src: Arc::clone(&m.src),
        own,
        made: m.made.clone(),
        guest,
        live: MountLive::new(flags),
        held: m.held,
        holds: m.holds.clone(),
        devpts: m.devpts.clone(),
    })
}

/// Makes `path` a recursive bind of itself with `ro`: the bind's guest copy and the view mount
/// take the flag; each visible mount below the place is copied onto the bind with its own flags.
fn read_only(ctx: &mut ThreadContext, view: &View, path: &[u8]) -> SysResult<()> {
    let state = fs_state(ctx);
    let Ok(walked) = walk(ctx, view, b"/", b"/", path, true) else {
        return Ok(());
    };
    if !walked.exists {
        return Ok(());
    }
    let t = target_of(view, &walked.path, None)?;
    if &*t.mount.path == walked.path.as_slice() && t.mount.read_only() {
        return Ok(());
    }
    let is_dir = path::stat_target(ctx, &t, true)?.is_dir();
    let below_place: Vec<Arc<Mount>> = view
        .read()
        .visible()
        .iter()
        .filter(|m| &*m.path != walked.path.as_slice() && below(&walked.path, &m.path).is_some())
        .cloned()
        .collect();
    let flags = (t.mount.flags | MNT_RDONLY) & !super::types::MNT_SB_RDONLY;
    let bind = bind_of(ctx, &t, &walked.path, is_dir, flags)?;
    view.add(bind);
    // The mounts below keep their place: shortest path first, each on its new holder.
    let mut below_place = below_place;
    below_place.sort_by_key(|m| m.path.len());
    for m in below_place {
        let mut copy = m.copied();
        copy.id = new_mount_id();
        copy.parent = 0;
        view.add(copy);
    }
    drop(state);
    ctx.kernel.fs.moved(ctx.thread.id());
    Ok(())
}

/// Covers `path`: a directory by an empty read-only directory, a file by a bind of `/dev/null`.
fn mask(ctx: &mut ThreadContext, view: &View, path: &[u8]) -> SysResult<()> {
    let Ok(walked) = walk(ctx, view, b"/", b"/", path, true) else {
        return Ok(());
    };
    if !walked.exists {
        return Ok(());
    }
    let t = target_of(view, &walked.path, None)?;
    if &*t.mount.path == walked.path.as_slice() && t.mount.tree().is_some() && t.mount.read_only() {
        return Ok(());
    }
    let is_dir = path::stat_target(ctx, &t, true)?.is_dir();
    let (tree, inner): (Tree, &[u8]) = if is_dir {
        (Tree::Empty, b"/")
    } else {
        (Tree::Dev, b"/null")
    };
    view.add(Mount {
        id: new_mount_id(),
        parent: 0,
        path: walked.path.as_slice().into(),
        root_path: std::sync::Arc::from(&b"/"[..]),
        source: Source::Tree {
            tree,
            inner: inner.into(),
        },
        flags: MNT_RDONLY | MNT_RELATIME,
        locked: 0,
        fs_type: tree.fs_type().into(),
        src: tree.fs_type().into(),
        own: None,
        made: None,
        guest: GuestFlags::new(MNT_RDONLY),
        live: MountLive::new(MNT_RDONLY | MNT_RELATIME),
        held: false,
        holds: None,
        devpts: None,
    });
    ctx.kernel.fs.moved(ctx.thread.id());
    Ok(())
}

/// Applies the launcher's read-only and masked paths to the thread's view: each path is walked
/// first, following every link, so the bind or the mask covers the object the path names; a path
/// the view does not hold is left alone.
pub fn prepare_paths(
    ctx: &mut ThreadContext,
    read_only_paths: &[Vec<u8>],
    masked: &[Vec<u8>],
) -> SysResult<()> {
    let view = Arc::clone(&fs_state(ctx).view);
    for p in read_only_paths {
        read_only(ctx, &view, p)?;
    }
    for p in masked {
        mask(ctx, &view, p)?;
    }
    ctx.kernel.host().empty_trash();
    Ok(())
}

#[cfg(test)]
#[path = "mounts.test.rs"]
mod tests;
