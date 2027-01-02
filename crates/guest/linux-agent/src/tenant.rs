//! `agentrun-agent --tenant-init`: a sentry guest's preparation of the tenant's tree, run by the
//! init after the switch and before the network init.
//!
//! The guest's own root is an empty read-only tmpfs; the template's root is the tree at
//! `/run/agentrun-tenant`. With the tenant's user namespace (`agentrun_sentry_userns=on`) the init
//! leaves the overlay to this step, which mounts it over copies of the lower and the disk that
//! carry the layers' namespace (the tenant's range, and the guest's root as the disk's 65536). Then,
//! in the tree: `/proc`, `/sys`, `/dev`, `/run` and `/tmp` (mode 1777); a tmpfs at `/run` and at
//! `/dev/shm`, owned by the range's first ID where there is a range; the tools, the agent's own
//! directory and the environment file's bound read-only; the
//! resolver file and the machine ID link. Every path is taken within the tree: a component that is
//! a symbolic link refuses the step.

use agentrun_guest_wire::BootArguments;
use agentrun_guest_wire::boot::{AGENT_RUN_DIR, ENVIRONMENT_DIR, TOOLS_MOUNT};

/// The tenant's tree.
pub const TENANT_TREE: &str = "/run/agentrun-tenant";
/// The guest ID of the tenant's root: the first of its range.
pub const RANGE_FIRST: u32 = 100_000;
/// The IDs of the tenant's range.
pub const RANGE_SIZE: u32 = 65_536;
/// The layers' ID of the guest's root, which is no ID of the tenant.
pub const MOUNTER_ID: u32 = 65_536;
/// Where the copies of the lower and the disk that carry the layers' namespace are mounted.
pub const IDMAP_DIR: &str = "/run/agentrun-storage/idmap";

/// The map of the layers' namespace, for users and for groups alike: the tenant's range, and the
/// guest's root as `MOUNTER_ID`.
pub fn layer_map() -> String {
    format!("0 {RANGE_FIRST} {RANGE_SIZE}\n{MOUNTER_ID} 0 1\n")
}

/// The map of a sentry's namespace, for users and for groups alike: the tenant's range only.
pub fn tenant_map() -> String {
    format!("0 {RANGE_FIRST} {RANGE_SIZE}\n")
}

#[cfg(target_os = "linux")]
pub(crate) use linux::make_user_namespace;

/// One step of the tree's preparation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Copies of the lower and the disk under `IDMAP_DIR`, carrying the layers' namespace.
    IdmapCopies,
    /// The template's overlay at the tree, `noatime` or `relatime` as the boot says (a flag of
    /// the call, not an option the filesystem reads).
    Overlay { data: String, noatime: bool },
    /// A direct subtree bound from the disk; its target must already exist as a directory.
    Direct { source: String, target: String },
    /// The tree must hold a mount.
    NameTree,
    /// Directories of the tree, made where missing.
    MakeDirs(Vec<String>),
    /// A mode set on a directory of the tree.
    Chmod { path: String, mode: u32 },
    /// A tmpfs mounted `nosuid,nodev`.
    Tmpfs { target: String, data: String },
    /// A directory of the guest's own, made with mode 0700, which the tenant's root owns: `owner`
    /// of a tenant with a range, else the guest's.
    MakePrivate { path: String, owner: Option<u32> },
    /// A bind remounted `ro,nosuid,nodev`.
    BindReadOnly { source: String, target: String },
    /// The resolver file and the machine ID link, best effort.
    EtcFixes,
}

fn tree(path: &str) -> String {
    format!("{TENANT_TREE}{path}")
}

/// The size option of `/dev/shm`: the boot's MiB, else a quarter of memory.
pub fn shm_size(boot: &BootArguments) -> String {
    match boot.dev_shm_mib {
        Some(mib) => format!("{mib}m"),
        None => "25%".to_string(),
    }
}

/// The steps for `boot`; refuses a guest that is not a sentry guest.
pub fn plan(boot: &BootArguments) -> Result<Vec<Step>, String> {
    let Some(sentry) = boot.sentry else {
        return Err("the command line holds no aspace=on: not a sentry guest".to_string());
    };
    let mut steps = Vec::new();
    let owner = if sentry.user_namespace {
        steps.push(Step::IdmapCopies);
        steps.push(Step::Overlay {
            data: format!(
                "lowerdir={IDMAP_DIR}/lower,upperdir={IDMAP_DIR}/root/upper,\
                 workdir={IDMAP_DIR}/root/work,{}",
                agentrun_guest_wire::boot::overlay_tail(boot.root_syncs)
            ),
            noatime: boot.disk_atime == agentrun_guest_wire::boot::DiskAtime::Noatime,
        });
        for path in &boot.direct {
            steps.push(Step::Direct {
                source: format!("{IDMAP_DIR}/root/direct{path}"),
                target: tree(path),
            });
        }
        format!(",uid={RANGE_FIRST},gid={RANGE_FIRST}")
    } else {
        String::new()
    };
    steps.push(Step::NameTree);
    steps.push(Step::MakeDirs(
        ["/proc", "/sys", "/dev", "/run", "/tmp", "/dev/shm"]
            .map(tree)
            .to_vec(),
    ));
    steps.push(Step::Chmod {
        path: tree("/tmp"),
        mode: 0o1777,
    });
    steps.push(Step::Tmpfs {
        target: tree("/run"),
        data: format!("mode=0755,size=64m{owner}"),
    });
    steps.push(Step::Tmpfs {
        target: tree("/dev/shm"),
        data: format!("mode=1777,size={}{owner}", shm_size(boot)),
    });
    steps.push(Step::BindReadOnly {
        source: TOOLS_MOUNT.to_string(),
        target: tree(TOOLS_MOUNT),
    });
    steps.push(Step::BindReadOnly {
        source: AGENT_RUN_DIR.to_string(),
        target: tree(AGENT_RUN_DIR),
    });
    // The agent replaces the file by a rename, so the tenant's tree has the directory.
    steps.push(Step::MakePrivate {
        path: ENVIRONMENT_DIR.to_string(),
        owner: sentry.user_namespace.then_some(RANGE_FIRST),
    });
    steps.push(Step::BindReadOnly {
        source: ENVIRONMENT_DIR.to_string(),
        target: tree(ENVIRONMENT_DIR),
    });
    steps.push(Step::EtcFixes);
    Ok(steps)
}

/// Whether some component of `path` below `root` is a symbolic link, by `is_link`.
pub fn passes_link(root: &str, path: &str, is_link: impl Fn(&str) -> bool) -> bool {
    let Some(rest) = path.strip_prefix(root) else {
        return true;
    };
    let mut prefix = root.to_string();
    for component in rest.split('/').filter(|c| !c.is_empty()) {
        if component == "." || component == ".." {
            return true;
        }
        prefix.push('/');
        prefix.push_str(component);
        if is_link(&prefix) {
            return true;
        }
    }
    false
}

/// Runs the tenant init from the kernel command line.
#[cfg(target_os = "linux")]
pub fn run() -> Result<(), crate::error::Error> {
    let boot = crate::boot_arguments()?;
    let steps = plan(&boot).map_err(|reason| refused(&reason))?;
    let mut userns = None;
    for step in &steps {
        linux::execute(step, &mut userns)?;
    }
    Ok(())
}

/// Runs the tenant init: this system is no Linux guest.
#[cfg(not(target_os = "linux"))]
pub fn run() -> Result<(), crate::error::Error> {
    crate::error::UnsupportedSnafu {
        action: "prepare the tenant's tree",
    }
    .fail()
}

#[cfg(target_os = "linux")]
fn refused(reason: &str) -> crate::error::Error {
    crate::error::system(format!("prepare the tenant's tree: {reason}"))(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        reason.to_string(),
    ))
}

/// The `--userns-child` mode: a process that enters a new user namespace, says so with one byte on
/// standard output, and holds it until its standard input closes, so its parent can write the
/// namespace's maps and open it.
#[cfg(target_os = "linux")]
pub fn hold_user_namespace() -> u8 {
    use std::io::{Read as _, Write as _};

    let entered = enter_user_namespace();
    let mut out = std::io::stdout().lock();
    if out.write_all(if entered { b"1" } else { b"0" }).is_err() || out.flush().is_err() {
        return 1;
    }
    let mut rest = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut rest);
    u8::from(!entered)
}

/// Enters a new user namespace; the `--userns-child` process has one thread.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn enter_user_namespace() -> bool {
    // SAFETY: only the user namespace is unshared, never the descriptor table, so no thread can
    // observe descriptors of another table; this process runs no other thread.
    unsafe { rustix::thread::unshare_unsafe(rustix::thread::UnshareFlags::NEWUSER) }.is_ok()
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io::{Read as _, Write as _};
    use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
    use std::path::Path;

    use rustix::fs::CWD;
    use rustix::mount::{
        MountFlags, MountPropagationFlags, MoveMountFlags, OpenTreeFlags, mount, mount_bind,
        mount_change, mount_remount, move_mount, open_tree,
    };

    use agentrun_guest_wire::boot::{MACHINE_ID_PATH, STORAGE_LOWER, STORAGE_ROOT};

    use super::{IDMAP_DIR, Step, TENANT_TREE};
    use super::{layer_map, passes_link, refused};
    use crate::error::{Error, errno, system};

    fn options(data: &str) -> Result<std::ffi::CString, Error> {
        std::ffi::CString::new(data).map_err(|_| refused("mount options hold a NUL"))
    }

    fn is_link(path: &str) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
    }

    fn within(path: &str) -> Result<(), Error> {
        if passes_link(TENANT_TREE, path, is_link) {
            return Err(refused(&format!("{path} passes through a symbolic link")));
        }
        Ok(())
    }

    pub(super) fn execute(step: &Step, userns: &mut Option<OwnedFd>) -> Result<(), Error> {
        match step {
            Step::IdmapCopies => {
                let ns = make_user_namespace(&layer_map())?;
                for (source, name) in [(STORAGE_LOWER, "lower"), (STORAGE_ROOT, "root")] {
                    let target = format!("{IDMAP_DIR}/{name}");
                    std::fs::create_dir_all(&target).map_err(system(format!("make {target}")))?;
                    idmapped_copy(source, &target, ns.as_fd())?;
                }
                *userns = Some(ns);
            }
            Step::Overlay { data, noatime } => {
                let atime = if *noatime {
                    MountFlags::NOATIME
                } else {
                    MountFlags::RELATIME
                };
                mount(
                    "overlay",
                    TENANT_TREE,
                    "overlay",
                    atime,
                    options(data)?.as_c_str(),
                )
                .map_err(errno("mount the tenant's overlay"))?;
            }
            Step::Direct { source, target } => {
                if !Path::new(source).is_dir() {
                    return Err(refused(&format!(
                        "the direct source {source} is not a directory"
                    )));
                }
                within(target)?;
                if !Path::new(target).is_dir() {
                    return Err(refused(&format!(
                        "the direct mount point {target} is not a directory"
                    )));
                }
                mount_bind(source.as_str(), target.as_str())
                    .map_err(errno(format!("bind the direct subtree at {target}")))?;
            }
            Step::NameTree => {
                let mounts = std::fs::read_to_string("/proc/self/mountinfo")
                    .map_err(system("read the mount table"))?;
                let named = crate::mounts::parse_mountinfo(&mounts)
                    .iter()
                    .any(|line| line.point == TENANT_TREE);
                if !named {
                    return Err(refused("no tree is mounted at /run/agentrun-tenant"));
                }
            }
            Step::MakeDirs(paths) => {
                for path in paths {
                    within(path)?;
                    match std::fs::create_dir(path) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                            if !Path::new(path).is_dir() {
                                return Err(refused(&format!("{path} is not a directory")));
                            }
                        }
                        Err(error) => return Err(system(format!("make {path}"))(error)),
                    }
                }
            }
            Step::Chmod { path, mode } => {
                within(path)?;
                rustix::fs::chmod(path.as_str(), rustix::fs::Mode::from_raw_mode(*mode))
                    .map_err(errno(format!("set the mode of {path}")))?;
            }
            Step::Tmpfs { target, data } => {
                within(target)?;
                mount(
                    "tmpfs",
                    target.as_str(),
                    "tmpfs",
                    MountFlags::NOSUID | MountFlags::NODEV,
                    options(data)?.as_c_str(),
                )
                .map_err(errno(format!("mount a tmpfs at {target}")))?;
            }
            Step::MakePrivate { path, owner } => {
                use std::os::unix::fs::DirBuilderExt as _;
                std::fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(path)
                    .map_err(system(format!("make {path}")))?;
                if let Some(owner) = owner {
                    std::os::unix::fs::chown(path, Some(*owner), Some(*owner))
                        .map_err(system(format!("give {path} to the tenant's root")))?;
                }
            }
            Step::BindReadOnly { source, target } => {
                within(target)?;
                std::fs::create_dir_all(target).map_err(system(format!("make {target}")))?;
                mount_bind(source.as_str(), target.as_str())
                    .map_err(errno(format!("bind {source} at {target}")))?;
                mount_remount(
                    target.as_str(),
                    MountFlags::BIND | MountFlags::RDONLY | MountFlags::NOSUID | MountFlags::NODEV,
                    "",
                )
                .map_err(errno(format!("make {target} read-only")))?;
            }
            Step::EtcFixes => etc_fixes(),
        }
        Ok(())
    }

    /// The resolver file and the machine ID link; a read-only `/etc` keeps what the image shipped.
    fn etc_fixes() {
        let etc = format!("{TENANT_TREE}/etc");
        if passes_link(TENANT_TREE, &etc, is_link) || !Path::new(&etc).is_dir() {
            return;
        }
        let resolver = format!("{etc}/resolv.conf");
        if is_link(&resolver) && std::fs::remove_file(&resolver).is_ok() {
            let _ = std::fs::File::create(&resolver);
        }
        let machine_id = format!("{etc}/machine-id");
        let _ = std::fs::remove_file(&machine_id);
        let _ = std::os::unix::fs::symlink(MACHINE_ID_PATH, &machine_id);
    }

    /// One make at a time: the child holds a copy of every descriptor open at its fork until
    /// it executes, so two makes at once would keep each other's children waiting.
    static MAKING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

    /// A user namespace carrying `map` for users and groups: a child enters it, the guest's root
    /// writes its maps (each in one write, as the kernel takes no second), and the namespace is
    /// opened before the child ends.
    pub(crate) fn make_user_namespace(map: &str) -> Result<OwnedFd, Error> {
        let _making = MAKING.lock();
        let exe =
            std::fs::read_link("/proc/self/exe").map_err(system("name the agent's binary"))?;
        let mut child = std::process::Command::new(exe)
            .arg("--userns-child")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .map_err(system("start the namespace's child"))?;
        let result = (|| {
            let mut entered = [0u8; 1];
            child
                .stdout
                .as_mut()
                .ok_or_else(|| refused("the child has no output"))?
                .read_exact(&mut entered)
                .map_err(system("hear from the namespace's child"))?;
            if entered[0] != b'1' {
                return Err(refused("the child could not enter a user namespace"));
            }
            for file in ["uid_map", "gid_map"] {
                let path = format!("/proc/{}/{file}", child.id());
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(&path)
                    .and_then(|mut out| out.write_all(map.as_bytes()))
                    .map_err(system(format!("write {path}")))?;
            }
            let ns = std::fs::File::open(format!("/proc/{}/ns/user", child.id()))
                .map_err(system("open the user namespace"))?;
            Ok(OwnedFd::from(ns))
        })();
        drop(child.stdin.take());
        let _ = child.wait();
        result
    }

    /// Mounts at `target` a copy of the mount at `source` that carries the namespace `userns`.
    fn idmapped_copy(source: &str, target: &str, userns: BorrowedFd<'_>) -> Result<(), Error> {
        let copy = open_tree(
            CWD,
            source,
            OpenTreeFlags::OPEN_TREE_CLONE | OpenTreeFlags::OPEN_TREE_CLOEXEC,
        )
        .map_err(errno(format!("copy the mount at {source}")))?;
        set_idmap(copy.as_fd(), userns).map_err(system(format!("map the copy of {source}")))?;
        move_mount(
            copy.as_fd(),
            "",
            CWD,
            target,
            MoveMountFlags::MOVE_MOUNT_F_EMPTY_PATH,
        )
        .map_err(errno(format!("mount the copy of {source} at {target}")))?;
        mount_change(target, MountPropagationFlags::PRIVATE)
            .map_err(errno(format!("make {target} private")))?;
        Ok(())
    }

    /// `mount_setattr(MOUNT_ATTR_IDMAP)` on a detached mount; rustix does not wrap the call.
    #[allow(unsafe_code)]
    fn set_idmap(tree: BorrowedFd<'_>, userns: BorrowedFd<'_>) -> std::io::Result<()> {
        let attr = libc::mount_attr {
            attr_set: libc::MOUNT_ATTR_IDMAP,
            attr_clr: 0,
            propagation: 0,
            userns_fd: u64::try_from(userns.as_raw_fd()).unwrap_or(u64::MAX),
        };
        // SAFETY: the descriptors are open for the call; the path is a NUL-terminated empty
        // string; `attr` is a live `mount_attr` whose size is passed with it, and the kernel only
        // reads it.
        let result = unsafe {
            libc::syscall(
                libc::SYS_mount_setattr,
                tree.as_raw_fd(),
                c"".as_ptr(),
                libc::AT_EMPTY_PATH,
                std::ptr::from_ref(&attr),
                std::mem::size_of::<libc::mount_attr>(),
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
}

#[cfg(test)]
#[path = "tenant.test.rs"]
mod tests;
