//! The sentry's view of the mounts: what of the agent's mount table the sentry sees, and what a
//! synchronization changes.
//!
//! - **The view**: the agent's mounts below the tenant tree, keyed by the tenant path, without
//!   the kernel's pseudo filesystems, which the sentry serves itself, and what is below one. The
//!   last line for a path wins (a mount over a mount), and a mount whose parent is covered is
//!   left out: no path reaches it. The tree's own mount is the view's `/`, which reaches the
//!   sentry as a descriptor at its start and never through a bind.
//! - **A bind's flags**: `nodev,nosuid`, plus `ro`, `noexec`, `noatime`, `nodiratime` and
//!   `relatime` as the mount's line has them; `strictatime` where it has neither `noatime` nor
//!   `relatime`, since a remount sets every flag anew.
//! - **What entered**: the sentry's view stacks a bind over the one before at a path, and
//!   `RemoveBind` takes the top one; so the agent keeps, for each path, the binds that entered
//!   there from the bottom up, mirroring its own mount over a mount.
//! - **A synchronization**: binds leave from the top of their path, the deepest paths first: each
//!   bind of a path that is gone, and the top bind of a path whose mount is gone from the table
//!   (not merely covered). Then a new path, or one whose top bind is not its mount, enters, the
//!   shallowest first, so a mount enters after the one it sits on.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::mounts::{MountLine, parse_mountinfo};
use crate::within::tenant_path;

/// The kernel's pseudo filesystems, which the sentry serves itself.
pub const PSEUDO: [&str; 14] = [
    "proc",
    "sysfs",
    "devtmpfs",
    "devpts",
    "cgroup",
    "cgroup2",
    "mqueue",
    "debugfs",
    "tracefs",
    "securityfs",
    "bpf",
    "pstore",
    "configfs",
    "hugetlbfs",
];

/// The flags a bind takes beside `nodev,nosuid`, from its mount's line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BindFlags {
    /// `ro`.
    pub read_only: bool,
    /// `noexec`.
    pub noexec: bool,
    /// `noatime`.
    pub noatime: bool,
    /// `nodiratime`.
    pub nodiratime: bool,
    /// `relatime`.
    pub relatime: bool,
}

impl BindFlags {
    /// The flags of a line's per-mount options.
    pub fn of(options: &[String]) -> BindFlags {
        let has = |name: &str| options.iter().any(|option| option == name);
        BindFlags {
            read_only: has("ro"),
            noexec: has("noexec"),
            noatime: has("noatime"),
            nodiratime: has("nodiratime"),
            relatime: has("relatime"),
        }
    }

    /// `strictatime`: neither `noatime` nor `relatime`.
    pub fn strictatime(&self) -> bool {
        !self.noatime && !self.relatime
    }
}

/// A mount of the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewed {
    /// Its mount ID.
    pub id: u64,
    /// Its bind's flags.
    pub flags: BindFlags,
}

/// The view of `mountinfo` below `tree`, by tenant path.
pub fn view(mountinfo: &str, tree: &str) -> BTreeMap<String, Viewed> {
    let lines = parse_mountinfo(mountinfo);
    let by_id: HashMap<u64, &MountLine> = lines.iter().map(|line| (line.id, line)).collect();
    let mut top: HashMap<&str, u64> = HashMap::new();
    for line in &lines {
        top.insert(line.point.as_str(), line.id);
    }
    let mut seen: HashMap<u64, bool> = HashMap::new();
    let mut out = BTreeMap::new();
    for line in &lines {
        let Some(path) = tenant_path(&line.point, tree) else {
            continue;
        };
        if path != "/" && reaches(line.id, tree, &by_id, &top, &mut seen) {
            out.insert(
                path,
                Viewed {
                    id: line.id,
                    flags: BindFlags::of(&line.options),
                },
            );
        }
    }
    out
}

/// Whether a path reaches the mount `id`: it is on top at its point, and is the tree's mount or
/// sits on one that a path reaches, with no pseudo filesystem on the way. A mount over a mount
/// sits on the one it covers, at the same point: the walk steps through that one to what it sits
/// on.
fn reaches(
    id: u64,
    tree: &str,
    by_id: &HashMap<u64, &MountLine>,
    top: &HashMap<&str, u64>,
    seen: &mut HashMap<u64, bool>,
) -> bool {
    let mut chain = Vec::new();
    let mut at = id;
    let mut above: Option<&str> = None;
    let mut steps = 0;
    let answer = loop {
        let Some(line) = by_id.get(&at) else {
            break false;
        };
        steps += 1;
        // A mount table holds no cycle; a walk longer than it is one.
        if steps > by_id.len() {
            break false;
        }
        if above == Some(line.point.as_str()) {
            // Covered by the mount the walk came from.
            at = line.parent;
            continue;
        }
        if let Some(known) = seen.get(&at) {
            break *known;
        }
        if top.get(line.point.as_str()) != Some(&at) {
            break false;
        }
        chain.push(at);
        match tenant_path(&line.point, tree).as_deref() {
            Some("/") => break true,
            Some(_) if !PSEUDO.contains(&line.filesystem.as_str()) => {
                above = Some(line.point.as_str());
                at = line.parent;
            }
            _ => break false,
        }
    };
    for link in chain {
        seen.insert(link, answer);
    }
    answer
}

/// The mount IDs of `mountinfo`, covered ones included.
pub fn ids(mountinfo: &str) -> HashSet<u64> {
    parse_mountinfo(mountinfo)
        .iter()
        .map(|line| line.id)
        .collect()
}

/// A bind the sentry holds at a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bound {
    /// Its mount's ID.
    pub id: u64,
    /// Its name below the bind point, `m<N>`.
    pub name: String,
    /// The agent's bind is still mounted below the bind point: no later bind covered it.
    pub mounted: bool,
}

/// The binds the sentry holds, by tenant path, each path's from the bottom up, and the last
/// number a name took.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entered {
    /// The binds of each path.
    pub paths: BTreeMap<String, Vec<Bound>>,
    /// The last `N` of a name `m<N>`.
    pub last: u64,
}

impl Entered {
    /// A name no bind of this sentry took.
    pub fn name(&mut self) -> String {
        self.last += 1;
        format!("m{}", self.last)
    }
}

/// What a synchronization changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// One path for each bind that leaves, from the top of its path: the deepest paths first.
    pub leaving: Vec<String>,
    /// The paths that enter, new or with another mount, the shallowest first.
    pub entering: Vec<(String, Viewed)>,
}

/// The plan from the binds `entered` to `view`, where `present` holds every mount of the table.
pub fn plan(
    entered: &BTreeMap<String, Vec<Bound>>,
    view: &BTreeMap<String, Viewed>,
    present: &HashSet<u64>,
) -> Plan {
    let mut leaving = Vec::new();
    let mut left: HashMap<&str, usize> = HashMap::new();
    for (path, binds) in entered.iter().rev() {
        let viewed = view.get(path);
        let count = binds
            .iter()
            .rev()
            .take_while(|bound| match viewed {
                None => true,
                Some(viewed) => bound.id != viewed.id && !present.contains(&bound.id),
            })
            .count();
        leaving.extend(std::iter::repeat_n(path.clone(), count));
        left.insert(path.as_str(), count);
    }
    let entering = view
        .iter()
        .filter(|(path, viewed)| {
            let binds = entered.get(*path).map_or(&[][..], Vec::as_slice);
            let kept = binds.len() - left.get(path.as_str()).copied().unwrap_or(0);
            kept == 0 || binds[kept - 1].id != viewed.id
        })
        .map(|(path, viewed)| (path.clone(), *viewed))
        .collect();
    Plan { leaving, entering }
}

#[cfg(test)]
#[path = "view.test.rs"]
mod tests;
