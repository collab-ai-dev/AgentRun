//! The read-only placeholders of a sandbox's NFS mounts (`place_nfs_placeholders`): an empty
//! read-only `tmpfs` at each guest path where a live mount or a template's mount slot will be, so
//! a write there while no export is mounted fails with `EROFS` rather than landing in the root's
//! directory. A path that holds a placeholder, or an export over one, is left as it is, so the
//! same request again answers the same. The storage mounts them ([`crate::storage::Storage`]),
//! where a sentry guest's paths land in the tenant tree.

use crate::mounts::MountLine;
use crate::within::Places;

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
/// nothing mounted at the agent's path `places` gives left out. Answers tenant paths.
pub fn needed(
    paths: &[String],
    mounts: &[MountLine],
    places: &Places,
) -> Result<Vec<String>, String> {
    if paths.len() > MAX_PATHS {
        return Err(format!("a request names at most {MAX_PATHS} paths"));
    }
    let mut out = Vec::new();
    for path in paths {
        let path = checked(path)?;
        let at = places.at(&path);
        if !mounts.iter().any(|mount| mount.point == at) && !out.contains(&path) {
            out.push(path);
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "placeholders.test.rs"]
mod tests;
