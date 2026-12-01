//! The plan of each spec mount: what it is (one of the sentry's own trees, a tmpfs or a bind), the
//! flags the view shows, its mapping of IDs and its tmpfs data; the clean form of a path; the
//! submounts of `/proc/self/mountinfo`; and the holder of a working directory.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{Error, refused};
use crate::idmap::{self, IdMap};

/// A spec mount as `config.json` gives it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mount {
    pub destination: String,
    pub source: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub options: Option<Vec<String>>,
    pub uid_mappings: Option<Vec<IdMap>>,
    pub gid_mappings: Option<Vec<IdMap>>,
}

/// The flags the view shows of a bind: read-only, nosuid, nodev, noexec.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub read_only: bool,
    pub nosuid: bool,
    pub nodev: bool,
    pub noexec: bool,
}

impl Flags {
    /// The letters of `--bind-flags`: `r`, `s`, `d`, `x`, or `-` for none.
    pub fn letters(self) -> String {
        let mut out = String::with_capacity(4);
        for (on, letter) in [
            (self.read_only, 'r'),
            (self.nosuid, 's'),
            (self.nodev, 'd'),
            (self.noexec, 'x'),
        ] {
            if on {
                out.push(letter);
            }
        }
        if out.is_empty() {
            out.push('-');
        }
        out
    }

    /// Whether any flag is on.
    pub fn any(self) -> bool {
        self.read_only || self.nosuid || self.nodev || self.noexec
    }
}

/// The mapping of IDs a bind carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mapping {
    None,
    /// `idmap` or `ridmap` with no maps: the container's.
    Container,
    /// The mount's own maps.
    Own {
        uid: Vec<IdMap>,
        gid: Vec<IdMap>,
    },
}

/// What a spec mount becomes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MountKind {
    /// One of the sentry's own trees: the runtime makes nothing and the sentry serves it.
    SentryTree,
    /// A tmpfs with its data.
    Tmpfs { data: String },
    /// A bind of `source`; recursive with `rbind`.
    Bind {
        source: PathBuf,
        recursive: bool,
        mapping: Mapping,
        /// `ridmap`: each mount of the copy takes the mapping.
        recursive_mapping: bool,
    },
}

/// A planned spec mount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountPlan {
    /// The mount's index in the spec.
    pub index: usize,
    /// The destination, absolute and clean.
    pub destination: String,
    pub kind: MountKind,
    pub flags: Flags,
}

impl MountPlan {
    /// Whether the mount has a directory in the mount area (a tmpfs or a bind).
    pub fn is_real(&self) -> bool {
        !matches!(self.kind, MountKind::SentryTree)
    }

    /// The name of its directory in the mount area.
    pub fn area_name(&self) -> String {
        format!("m{}", self.index)
    }
}

/// The trees the sentry serves itself; a place below one is not resolved and takes no point.
pub const SENTRY_TREES: [&str; 3] = ["/proc", "/sys", "/dev"];

/// Whether an absolute clean path is one of the sentry's trees or below one.
pub fn below_sentry_tree(path: &str) -> bool {
    SENTRY_TREES.iter().any(|t| is_at_or_below(path, t))
}

/// Whether `path` is `base` or below it (both absolute and clean).
pub fn is_at_or_below(path: &str, base: &str) -> bool {
    if base == "/" {
        return path.starts_with('/');
    }
    path == base
        || path
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// A path made absolute and clean: no `.`, no `..` (which stops at the root), no repeated `/`.
pub fn clean(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    let mut out = String::with_capacity(path.len() + 1);
    for p in &parts {
        out.push('/');
        out.push_str(p);
    }
    if out.is_empty() {
        out.push('/');
    }
    out
}

/// Whether `(type, destination)` is one of the sentry's own trees.
fn is_sentry_tree(kind: &str, destination: &str) -> bool {
    matches!(
        (kind, destination),
        ("proc", "/proc")
            | ("sysfs", "/sys")
            | ("tmpfs", "/dev")
            | ("devpts", "/dev/pts")
            | ("mqueue", "/dev/mqueue")
            | ("cgroup" | "cgroup2", "/sys/fs/cgroup")
    )
}

/// The keys of tmpfs data an option may carry.
const DATA_KEYS: [&str; 7] = [
    "mode",
    "size",
    "nr_inodes",
    "nr_blocks",
    "uid",
    "gid",
    "ptmxmode",
];

/// What the options of a mount ask.
#[derive(Debug, Default)]
struct Options {
    flags: Flags,
    bind: bool,
    recursive: bool,
    idmap: bool,
    ridmap: bool,
    data: Vec<String>,
}

fn parse_options(destination: &str, options: &[String]) -> Result<Options, Error> {
    let mut out = Options::default();
    for option in options {
        let o = option.as_str();
        match o {
            "ro" | "rro" => out.flags.read_only = true,
            "rw" | "rrw" => out.flags.read_only = false,
            "nosuid" | "rnosuid" => out.flags.nosuid = true,
            "suid" | "rsuid" => out.flags.nosuid = false,
            "nodev" | "rnodev" => out.flags.nodev = true,
            "dev" | "rdev" => out.flags.nodev = false,
            "noexec" | "rnoexec" => out.flags.noexec = true,
            "exec" | "rexec" => out.flags.noexec = false,
            "bind" => out.bind = true,
            "rbind" => {
                out.bind = true;
                out.recursive = true;
            }
            "private" | "rprivate" | "slave" | "rslave" | "unbindable" | "runbindable"
            | "relatime" | "norelatime" | "noatime" | "atime" | "strictatime" | "nostrictatime"
            | "nodiratime" | "diratime" | "async" | "rrelatime" | "rnoatime" | "newinstance"
            | "nocopyup" => {}
            "idmap" => out.idmap = true,
            "ridmap" => {
                out.idmap = true;
                out.ridmap = true;
            }
            _ => {
                let key = o.split_once('=').map(|(k, _)| k);
                match key {
                    Some(k) if DATA_KEYS.contains(&k) => {
                        if o.contains(',') {
                            return Err(refused(format!(
                                "mount {destination}: option {o} holds a comma"
                            )));
                        }
                        out.data.push(o.to_owned());
                    }
                    _ => {
                        return Err(refused(format!(
                            "mount {destination}: option {o} is not supported by the sentry"
                        )));
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Plans one spec mount. `bundle` is where a relative source is joined; `has_userns` says
/// whether the container has a user namespace.
pub fn plan(
    index: usize,
    mount: &Mount,
    bundle: &Path,
    has_userns: bool,
) -> Result<MountPlan, Error> {
    let destination = clean(&mount.destination);
    let kind = mount.kind.as_deref().unwrap_or("");
    let options = parse_options(&destination, mount.options.as_deref().unwrap_or(&[]))?;
    let maps = match (&mount.uid_mappings, &mount.gid_mappings) {
        (None, None) => None,
        (Some(u), Some(g)) if !u.is_empty() || !g.is_empty() => {
            idmap::check_form(u, &format!("mount {destination}: uidMappings"))?;
            idmap::check_form(g, &format!("mount {destination}: gidMappings"))?;
            Some((u.clone(), g.clone()))
        }
        (Some(u), Some(g)) if u.is_empty() && g.is_empty() => None,
        _ => {
            return Err(refused(format!(
                "mount {destination}: a mapping of IDs needs both uidMappings and gidMappings"
            )));
        }
    };
    let mapped = maps.is_some() || options.idmap;
    let is_bind = kind == "bind" || options.bind;
    let plan_kind = if is_bind {
        let source = mount
            .source
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| refused(format!("mount {destination}: a bind needs a source")))?;
        let source = if Path::new(source).is_absolute() {
            PathBuf::from(source)
        } else {
            bundle.join(source)
        };
        let mapping = match maps {
            Some((uid, gid)) => Mapping::Own { uid, gid },
            None if options.idmap => {
                if !has_userns {
                    return Err(refused(format!(
                        "mount {destination}: idmap with no maps needs the container's user namespace"
                    )));
                }
                Mapping::Container
            }
            None => Mapping::None,
        };
        MountKind::Bind {
            source,
            recursive: options.recursive,
            mapping,
            recursive_mapping: options.ridmap,
        }
    } else if is_sentry_tree(kind, &destination) {
        if mapped {
            return Err(refused(format!(
                "mount {destination}: a mapping of IDs is taken by a bind alone"
            )));
        }
        MountKind::SentryTree
    } else if kind == "tmpfs" {
        if mapped {
            return Err(refused(format!(
                "mount {destination}: a mapping of IDs is taken by a bind alone"
            )));
        }
        MountKind::Tmpfs {
            data: options.data.join(","),
        }
    } else {
        return Err(refused(format!(
            "mount {destination}: a mount of type \"{kind}\" there is not supported by the sentry"
        )));
    };
    Ok(MountPlan {
        index,
        destination,
        kind: plan_kind,
        flags: options.flags,
    })
}

/// One line of `/proc/self/mountinfo`, as far as the runtime reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountInfo {
    pub id: u32,
    pub parent: u32,
    /// The mount point, its octal escapes decoded.
    pub mount_point: PathBuf,
}

/// Parses `/proc/self/mountinfo`; a line that does not parse is passed over.
pub fn parse_mountinfo(text: &[u8]) -> Vec<MountInfo> {
    let mut out = Vec::new();
    for line in text.split(|b| *b == b'\n') {
        let mut fields = line.split(|b| *b == b' ');
        let (Some(id), Some(parent), Some(_dev), Some(_root), Some(point)) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            continue;
        };
        let (Some(id), Some(parent)) = (number(id), number(parent)) else {
            continue;
        };
        out.push(MountInfo {
            id,
            parent,
            mount_point: path_of(unescape(point)),
        });
    }
    out
}

fn number(field: &[u8]) -> Option<u32> {
    std::str::from_utf8(field).ok()?.parse().ok()
}

#[cfg(unix)]
fn path_of(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(std::ffi::OsString::from_vec(bytes))
}

#[cfg(not(unix))]
fn path_of(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
}

/// Decodes the octal escapes (`\040` and the like) of a mountinfo field.
pub fn unescape(field: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(field.len());
    let mut at = 0;
    while at < field.len() {
        if field[at] == b'\\'
            && at + 3 < field.len()
            && field[at + 1..at + 4]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            let value = field[at + 1..at + 4]
                .iter()
                .fold(0u32, |v, b| v * 8 + u32::from(b - b'0'));
            if let Ok(byte) = u8::try_from(value) {
                out.push(byte);
                at += 4;
                continue;
            }
        }
        out.push(field[at]);
        at += 1;
    }
    out
}

/// The mount points strictly below `base`, in mountinfo order.
pub fn submounts(infos: &[MountInfo], base: &Path) -> Vec<PathBuf> {
    infos
        .iter()
        .filter(|m| m.mount_point != base && m.mount_point.starts_with(base))
        .map(|m| m.mount_point.clone())
        .collect()
}

/// The holder of a working directory: the longest of `places` that is the path or a directory
/// above it, or `/`. Each place is absolute and clean.
pub fn holder<'a>(cwd: &str, places: impl IntoIterator<Item = &'a str>) -> &'a str {
    let mut best: &'a str = "/";
    for place in places {
        if is_at_or_below(cwd, place) && place.len() > best.len() {
            best = place;
        }
    }
    best
}

#[cfg(test)]
#[path = "mounts.test.rs"]
mod tests;
