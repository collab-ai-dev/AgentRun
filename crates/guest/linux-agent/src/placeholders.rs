//! The read-only placeholders of a sandbox's NFS mounts (`place_nfs_placeholders`): an empty
//! read-only `tmpfs` at each guest path where a live mount or a template's mount slot will be, so
//! a write there while no export is mounted fails with `EROFS` rather than landing in the root's
//! directory. A path that holds a placeholder, or an export over one, is left as it is, so the
//! same request again answers the same.

use agentrun_guest_wire::operations::{PlaceNfsPlaceholdersRequest, PlaceNfsPlaceholdersResponse};

use crate::mounts::MountLine;

/// The most paths one request names.
pub const MAX_PATHS: usize = 16;

/// The source a placeholder's `tmpfs` names, which tells it apart in `mountinfo`.
pub const PLACEHOLDER_SOURCE: &str = "agentrun-placeholder";

/// The trees no placeholder may cover: the kernel's and the agent's own.
const RESERVED: [&str; 5] = [
    "/dev",
    "/proc",
    "/sys",
    "/run/agentrun",
    "/run/agentrun-storage",
];

/// The path `path` names, without a trailing slash; refused unless absolute and plain (no empty,
/// `.` or `..` component) and outside the reserved trees.
pub(crate) fn checked(path: &str) -> Result<String, String> {
    let trimmed = path.strip_suffix('/').unwrap_or(path);
    let Some(rest) = trimmed.strip_prefix('/') else {
        return Err(format!("{path:?} is not absolute"));
    };
    if rest.is_empty()
        || rest
            .split('/')
            .any(|component| component.is_empty() || component == "." || component == "..")
    {
        return Err(format!("{path:?} is not a plain path below the root"));
    }
    // Every path above or below a reserved tree, the tree itself included.
    let reserved = RESERVED.iter().any(|tree| {
        trimmed == *tree
            || trimmed.starts_with(&format!("{tree}/"))
            || trimmed.starts_with(&format!("{tree}-"))
            || tree.starts_with(&format!("{trimmed}/"))
    });
    if reserved {
        return Err(format!("{path:?} is under a reserved tree"));
    }
    Ok(trimmed.to_owned())
}

/// The paths of `paths` that need a placeholder: each checked, and those where `mounts` shows
/// nothing mounted left out.
pub fn needed(paths: &[String], mounts: &[MountLine]) -> Result<Vec<String>, String> {
    if paths.len() > MAX_PATHS {
        return Err(format!("a request names at most {MAX_PATHS} paths"));
    }
    let mut out = Vec::new();
    for path in paths {
        let path = checked(path)?;
        if !mounts.iter().any(|mount| mount.point == path) && !out.contains(&path) {
            out.push(path);
        }
    }
    Ok(out)
}

/// Places an empty read-only `tmpfs` at `path`, its directory made first.
#[cfg(target_os = "linux")]
fn place(path: &str) -> std::io::Result<()> {
    use rustix::mount::{MountFlags, mount};
    std::fs::create_dir_all(path)?;
    mount(
        PLACEHOLDER_SOURCE,
        path,
        "tmpfs",
        MountFlags::RDONLY | MountFlags::NODEV | MountFlags::NOSUID | MountFlags::NOEXEC,
        c"size=4k,mode=0755",
    )
    .map_err(std::io::Error::from)
}

/// Places nothing: no mount is made off Linux.
#[cfg(not(target_os = "linux"))]
fn place(_path: &str) -> std::io::Result<()> {
    Err(std::io::Error::other(
        "placeholders are mounted on Linux alone",
    ))
}

/// Answers a `place_nfs_placeholders` request over the mounts `mountinfo` reads: every path the
/// request names, each holding a placeholder (or an export over one) when it answers.
pub fn place_placeholders(
    request: &PlaceNfsPlaceholdersRequest,
    mountinfo: &str,
) -> Result<PlaceNfsPlaceholdersResponse, String> {
    let mounts = crate::mounts::parse_mountinfo(mountinfo);
    for path in needed(&request.guest_paths, &mounts)? {
        place(&path).map_err(|error| format!("a placeholder at {path}: {error}"))?;
    }
    let guest_paths = request
        .guest_paths
        .iter()
        .map(|path| checked(path))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PlaceNfsPlaceholdersResponse { guest_paths })
}

#[cfg(test)]
#[path = "placeholders.test.rs"]
mod tests;
