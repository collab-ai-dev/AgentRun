//! Linux: the container's mount area, a private tmpfs at `<dir>/mnt` that holds a bind of the root
//! and a mount for each tmpfs and bind of the spec; the mount points and the working directory in
//! the root; and the descriptors of the view the sentry takes.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};

use rustix::fs::Mode;
use rustix::mount::{
    MountFlags, MountPropagationFlags, MoveMountFlags, OpenTreeFlags, UnmountFlags,
};

use crate::error::{Error, IoContext, errno_text, io, refused};
use crate::host::{DirBind, FileBind, UserNs, View, ViewRequest};
use crate::idmap::{self, IdMap};
use crate::mounts::{self, Flags, Mapping, MountKind, MountPlan, below_sentry_tree};
use crate::place::{self, Last, Made};
use crate::state::AREA;

/// The mount flags of a bind's or a tmpfs's letters.
fn mount_flags(flags: Flags) -> MountFlags {
    let mut out = MountFlags::empty();
    if flags.read_only {
        out |= MountFlags::RDONLY;
    }
    if flags.nosuid {
        out |= MountFlags::NOSUID;
    }
    if flags.nodev {
        out |= MountFlags::NODEV;
    }
    if flags.noexec {
        out |= MountFlags::NOEXEC;
    }
    out
}

/// One real mount and where the view shows it.
struct Planned<'a> {
    mount: &'a MountPlan,
    place: String,
    /// A bind of one file.
    file: bool,
}

/// Detaches the mount area; one that is not mounted, or missing, is fine.
pub fn detach(area: &Path) -> Result<(), Error> {
    match rustix::mount::unmount(area, UnmountFlags::DETACH) {
        Ok(()) | Err(rustix::io::Errno::INVAL | rustix::io::Errno::NOENT) => Ok(()),
        Err(e) => Err(io(format!("detach {}", area.display()), e.into())),
    }
}

/// Prepares the view in the order of the area's preparation.
pub fn prepare(request: &ViewRequest<'_>) -> Result<View, Error> {
    let view = request.view;
    let area = request.dir.join(AREA);
    make_dir(&area)?;

    // 1. The area's tmpfs, private, and the root's bind in it, private.
    rustix::mount::mount(
        "tmpfs",
        &area,
        "tmpfs",
        MountFlags::NOSUID | MountFlags::NODEV | MountFlags::NOEXEC,
        Some(c"mode=0700,size=64k"),
    )
    .io_context(|| format!("mount a tmpfs at {}", area.display()))?;
    rustix::mount::mount_change(&area, MountPropagationFlags::PRIVATE)
        .io_context(|| format!("make {} private", area.display()))?;
    let root_dir = area.join("root");
    make_dir(&root_dir)?;
    rustix::mount::mount_bind(&view.root, &root_dir)
        .io_context(|| format!("bind {}", view.root.display()))?;
    rustix::mount::mount_change(&root_dir, MountPropagationFlags::PRIVATE)
        .io_context(|| format!("make {} private", root_dir.display()))?;
    let root = place::open_root(&root_dir)?;

    // 2. Each mount's place and point, in the spec's order.
    let mut planned: Vec<Planned<'_>> = Vec::new();
    for m in view.mounts.iter().filter(|m| m.is_real()) {
        let place = if below_sentry_tree(&m.destination) {
            m.destination.clone()
        } else {
            place::resolve(root.as_fd(), &m.destination)?.0
        };
        let file = match &m.kind {
            MountKind::Bind {
                source, mapping, ..
            } => {
                let meta = std::fs::metadata(source)
                    .io_context(|| format!("stat {}", source.display()))?;
                if !meta.is_dir() && *mapping != Mapping::None {
                    return Err(refused(format!(
                        "mount {}: a mapping of the IDs of one file is not supported by the sentry",
                        m.destination
                    )));
                }
                !meta.is_dir()
            }
            _ => false,
        };
        if place != "/" && !below_sentry_tree(&place) {
            let parts: Vec<&str> = place.split('/').filter(|p| !p.is_empty()).collect();
            let last = if file { Last::File } else { Last::Directory };
            place::make(root.as_fd(), &parts, last, None)
                .map_err(|e| io(format!("make the mount point {place}"), e.into()))?;
        }
        planned.push(Planned {
            mount: m,
            place,
            file,
        });
    }
    for f in planned.iter().filter(|p| p.file) {
        if let Some(outer) = planned.iter().find(|p| {
            !p.file
                && matches!(
                    p.mount.kind,
                    MountKind::Bind {
                        recursive: true,
                        ..
                    }
                )
                && mounts::is_at_or_below(&f.place, &p.place)
                && f.place != p.place
        }) {
            return Err(refused(format!(
                "mount {}: a file inside the recursive bind {} is not supported by the sentry",
                f.mount.destination, outer.place
            )));
        }
    }

    // 3. The working directory and its holder; made in the root when the root holds it.
    let cwd_text = &view.process.cwd;
    let cwd = if below_sentry_tree(cwd_text) {
        mounts::clean(cwd_text)
    } else {
        place::resolve(root.as_fd(), cwd_text)?.0
    };
    let holder = mounts::holder(&cwd, planned.iter().map(|p| p.place.as_str()));
    let enter = |text: String| refused(format!("enter the working directory {cwd_text}: {text}"));
    let held_by = planned.iter().find(|p| p.place == holder);
    if held_by.is_some_and(|p| p.file) {
        return Err(enter("no directory of the view holds it".to_owned()));
    }
    let owner = request.userns.and_then(root_owner);
    if held_by.is_none() && !below_sentry_tree(&cwd) {
        let parts: Vec<&str> = cwd.split('/').filter(|p| !p.is_empty()).collect();
        match place::make(root.as_fd(), &parts, Last::Directory, owner) {
            Ok(Made::Ready) => {}
            Ok(Made::ReadOnly) => return Err(enter(errno_text(30))),
            Err(e) => return Err(enter(errno_text(e.raw_os_error()))),
        }
    }

    // 4. A read-only root.
    if view.readonly {
        rustix::mount::mount_remount(&root_dir, MountFlags::BIND | MountFlags::RDONLY, "")
            .io_context(|| format!("remount {} read-only", root_dir.display()))?;
    }

    // 5. Each mount at `mnt/m<n>`.
    let mut namespaces: BTreeMap<(Vec<IdMap>, Vec<IdMap>), OwnedFd> = BTreeMap::new();
    let mut binds = vec![DirBind {
        letters: Flags {
            read_only: view.readonly,
            ..Flags::default()
        }
        .letters(),
        fd: root,
        place: "/".to_owned(),
    }];
    let mut files = Vec::new();
    let mut mount_dirs: Vec<(String, PathBuf)> = Vec::new();
    for p in &planned {
        let m = p.mount;
        let target = area.join(m.area_name());
        let letters = m.flags.letters();
        match &m.kind {
            MountKind::SentryTree => {}
            MountKind::Tmpfs { data } => {
                make_dir(&target)?;
                let data = CString::new(data.as_str()).map_err(|_| {
                    refused(format!("mount {}: tmpfs data holds a NUL", m.destination))
                })?;
                rustix::mount::mount(
                    "tmpfs",
                    &target,
                    "tmpfs",
                    mount_flags(m.flags),
                    Some(data.as_c_str()),
                )
                .io_context(|| format!("mount a tmpfs for {}", m.destination))?;
                binds.push(DirBind {
                    letters,
                    fd: place::open_root(&target)?,
                    place: p.place.clone(),
                });
                mount_dirs.push((p.place.clone(), target));
            }
            MountKind::Bind { source, .. } if p.file => {
                let canonical = std::fs::canonicalize(source)
                    .io_context(|| format!("canonicalize {}", source.display()))?;
                let (Some(parent), Some(name)) = (canonical.parent(), canonical.file_name()) else {
                    return Err(refused(format!(
                        "mount {}: the source names no file",
                        m.destination
                    )));
                };
                let name = name.to_string_lossy().into_owned();
                if name.contains(':') {
                    return Err(refused(format!(
                        "mount {}: a file whose name holds : is not supported by the sentry",
                        m.destination
                    )));
                }
                files.push(FileBind {
                    letters,
                    dir: place::open_root(parent)?,
                    name,
                    place: p.place.clone(),
                });
            }
            MountKind::Bind {
                source,
                recursive,
                mapping,
                recursive_mapping,
            } => {
                make_dir(&target)?;
                match mapping {
                    Mapping::None => {
                        let bound = if *recursive {
                            rustix::mount::mount_bind_recursive(source, &target)
                        } else {
                            rustix::mount::mount_bind(source, &target)
                        };
                        bound.io_context(|| format!("bind {}", source.display()))?;
                    }
                    mapping => {
                        let userns = mapping_namespace(mapping, request.userns, &mut namespaces)?;
                        let mut flags =
                            OpenTreeFlags::OPEN_TREE_CLONE | OpenTreeFlags::OPEN_TREE_CLOEXEC;
                        if *recursive {
                            flags |= OpenTreeFlags::AT_RECURSIVE;
                        }
                        let tree = rustix::mount::open_tree(rustix::fs::CWD, source, flags)
                            .io_context(|| format!("copy the tree of {}", source.display()))?;
                        crate::sys::mount_setattr_idmap(tree.as_fd(), userns, *recursive_mapping)
                            .io_context(|| format!("map the IDs of {}", source.display()))?;
                        rustix::mount::move_mount(
                            tree.as_fd(),
                            "",
                            rustix::fs::CWD,
                            &target,
                            MoveMountFlags::MOVE_MOUNT_F_EMPTY_PATH,
                        )
                        .io_context(|| format!("move the copy of {}", source.display()))?;
                    }
                }
                rustix::mount::mount_change(
                    &target,
                    MountPropagationFlags::PRIVATE | MountPropagationFlags::REC,
                )
                .io_context(|| format!("make {} private", target.display()))?;
                let subs = if *recursive {
                    let info = std::fs::read("/proc/self/mountinfo")
                        .io_context(|| "read /proc/self/mountinfo".to_owned())?;
                    mounts::submounts(&mounts::parse_mountinfo(&info), &target)
                } else {
                    Vec::new()
                };
                if m.flags.any() {
                    let flags = MountFlags::BIND | mount_flags(m.flags);
                    for t in std::iter::once(&target).chain(subs.iter()) {
                        rustix::mount::mount_remount(t, flags, "")
                            .io_context(|| format!("remount {}", t.display()))?;
                    }
                }
                binds.push(DirBind {
                    letters: letters.clone(),
                    fd: place::open_root(&target)?,
                    place: p.place.clone(),
                });
                for sub in &subs {
                    let Ok(rel) = sub.strip_prefix(&target) else {
                        continue;
                    };
                    let rel = rel.to_string_lossy();
                    let sub_place = if p.place == "/" {
                        format!("/{rel}")
                    } else {
                        format!("{}/{rel}", p.place)
                    };
                    binds.push(DirBind {
                        letters: letters.clone(),
                        fd: place::open_root(sub)?,
                        place: sub_place,
                    });
                }
                mount_dirs.push((p.place.clone(), target));
            }
        }
    }

    // 6. The working directory when a mount holds it.
    if let Some((holder_place, dir)) = mount_dirs.iter().find(|(pl, _)| pl == holder) {
        let below = cwd.strip_prefix(holder_place.as_str()).unwrap_or("");
        let parts: Vec<&str> = below.split('/').filter(|p| !p.is_empty()).collect();
        let base = place::open_root(dir)?;
        match place::make(base.as_fd(), &parts, Last::Directory, owner) {
            Ok(Made::Ready) => {}
            Ok(Made::ReadOnly) => return Err(enter(errno_text(30))),
            Err(e) => return Err(enter(errno_text(e.raw_os_error()))),
        }
    }
    Ok(View { binds, files, cwd })
}

/// The guest's IDs of the container's ID 0, when the namespace maps it to another.
fn root_owner(userns: &UserNs) -> Option<(u32, u32)> {
    let uid = idmap::outside(&userns.uid, 0)?;
    let gid = idmap::outside(&userns.gid, 0)?;
    ((uid, gid) != (0, 0)).then_some((uid, gid))
}

/// The namespace of a mapping: the container's serves `idmap` with no maps and any mount whose
/// sorted maps equal the container's; each other distinct pair of maps gets one namespace.
fn mapping_namespace<'a>(
    mapping: &Mapping,
    container: Option<&'a UserNs>,
    made: &'a mut BTreeMap<(Vec<IdMap>, Vec<IdMap>), OwnedFd>,
) -> Result<BorrowedFd<'a>, Error> {
    match mapping {
        Mapping::None | Mapping::Container => container
            .map(|u| u.fd.as_fd())
            .ok_or_else(|| refused("idmap with no maps needs the container's user namespace")),
        Mapping::Own { uid, gid } => {
            let key = (idmap::sorted(uid), idmap::sorted(gid));
            if let Some(c) = container
                && idmap::sorted(&c.uid) == key.0
                && idmap::sorted(&c.gid) == key.1
            {
                return Ok(c.fd.as_fd());
            }
            if !made.contains_key(&key) {
                let fd = crate::userns::make(uid, gid)?;
                made.insert(key.clone(), fd);
            }
            made.get(&key)
                .map(|fd| fd.as_fd())
                .ok_or_else(|| refused("a mapping's namespace is missing"))
        }
    }
}

fn make_dir(path: &Path) -> Result<(), Error> {
    match rustix::fs::mkdir(path, Mode::from_raw_mode(0o700)) {
        Ok(()) | Err(rustix::io::Errno::EXIST) => Ok(()),
        Err(e) => Err(io(format!("mkdir {}", path.display()), e.into())),
    }
}
