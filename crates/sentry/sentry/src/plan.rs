//! The confinement as rules and data, which the Linux start carries out: the identity the sentry
//! takes, the ping range, the Landlock rules, the view's flags, the launcher's user, the gaps the
//! start closes and the ranges of the sentry's own code.

use crate::cli::{BindFlags, TenantUser};

/// The sentry's own user and group: an ID that owns no file of the guest.
pub const SENTRY_ID: u32 = 65_533;
/// The capabilities the bounding set keeps: 0, 1, 2, 3, 4, 6, 7, 10.
pub const KEPT_BOUNDING: u64 = 0x4df;
/// The effective set: `CAP_CHOWN`, `CAP_DAC_OVERRIDE`, `CAP_DAC_READ_SEARCH`, `CAP_FOWNER`,
/// `CAP_FSETID`, `CAP_NET_BIND_SERVICE`.
pub const EFFECTIVE: u64 = 0x41f;
/// The permitted set: the effective one plus `CAP_SETUID` and `CAP_SETGID`.
pub const PERMITTED: u64 = 0x4df;
/// `CAP_SETUID` and `CAP_SETGID`, effective only while a thread changes its file identity.
pub const SET_ID_CAPS: u64 = (1 << 6) | (1 << 7);
/// The waiter's one capability, `CAP_KILL`.
pub const WAITER_CAPS: u64 = 1 << 5;
/// The broker's: `CAP_SYS_ADMIN`, `CAP_NET_ADMIN`, `CAP_SYS_CHROOT`.
pub const BROKER_CAPS: u64 = 0x24_1000;
/// `RLIMIT_NICE` of the sentry, soft and hard.
pub const NICE_LIMIT: u64 = 20;
/// Capabilities the kernel numbers, all of which a drop names.
pub const CAP_COUNT: u32 = 64;

/// Who the sentry runs as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Identity {
    /// User and group 65533 with the five file capabilities and the two set-ID ones permitted.
    Own,
    /// The tenant's one user, with no capability at all.
    OneUser(TenantUser),
}

/// Step 8 of the confinement, one column of the identity table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityPlan {
    /// Capabilities dropped from the bounding set, before the change of user.
    pub drop_bounding: Vec<u32>,
    pub groups: Vec<u32>,
    pub keep_caps: bool,
    pub uid: u32,
    pub gid: u32,
    pub effective: u64,
    pub permitted: u64,
    /// Whether `capget` must read all three sets empty afterwards.
    pub check_empty: bool,
    /// `RLIMIT_CORE` 0 and then `PR_SET_DUMPABLE` 1.
    pub dumpable: bool,
}

impl Identity {
    /// The identity the options ask.
    pub fn of(tenant: Option<&TenantUser>) -> Identity {
        tenant.map_or(Identity::Own, |t| Identity::OneUser(t.clone()))
    }

    /// The group a ping range must hold: 65533, or the one user's.
    pub fn ping_group(&self) -> u32 {
        match self {
            Identity::Own => SENTRY_ID,
            Identity::OneUser(t) => t.gid,
        }
    }

    /// The sentry's user after the change.
    pub fn uid(&self) -> u32 {
        match self {
            Identity::Own => SENTRY_ID,
            Identity::OneUser(t) => t.uid,
        }
    }

    /// The steps, with a user namespace (`userns`) or not.
    pub fn plan(&self, userns: bool) -> IdentityPlan {
        match self {
            Identity::Own => IdentityPlan {
                drop_bounding: (0..CAP_COUNT)
                    .filter(|c| KEPT_BOUNDING & (1u64 << c) == 0)
                    .collect(),
                groups: Vec::new(),
                keep_caps: true,
                uid: SENTRY_ID,
                gid: SENTRY_ID,
                effective: EFFECTIVE,
                permitted: PERMITTED,
                check_empty: false,
                dumpable: userns,
            },
            Identity::OneUser(t) => IdentityPlan {
                drop_bounding: (0..CAP_COUNT).collect(),
                groups: t.groups.clone(),
                keep_caps: false,
                uid: t.uid,
                gid: t.gid,
                effective: 0,
                permitted: 0,
                check_empty: true,
                dumpable: true,
            },
        }
    }
}

/// The new `net.ipv4.ping_group_range` that holds `gid`, or `None` when the range holds it.
/// An empty range (low above high) becomes the group alone; another grows to include it; a value
/// that is not two numbers is refused.
pub fn ping_range(current: &str, gid: u32) -> Result<Option<(u32, u32)>, String> {
    let mut words = current.split_whitespace();
    let parse = |w: Option<&str>| -> Result<u32, String> {
        w.and_then(|w| w.parse().ok())
            .ok_or_else(|| format!("ping_group_range is not two numbers: {current:?}"))
    };
    let low = parse(words.next())?;
    let high = parse(words.next())?;
    if words.next().is_some() {
        return Err(format!("ping_group_range is not two numbers: {current:?}"));
    }
    if low > high {
        return Ok(Some((gid, gid)));
    }
    if (low..=high).contains(&gid) {
        return Ok(None);
    }
    Ok(Some((low.min(gid), high.max(gid))))
}

/// Landlock's rights.
pub mod landlock {
    /// Every filesystem right of ABI 6 (16 rights).
    pub const ALL_FS: u64 = 0xFFFF;
    /// The three device rights: make a character device, make a block device, device `ioctl`.
    pub const DEVICES: u64 = 0x8840;
    /// Every right but the device ones.
    pub const ALL_BUT_DEVICES: u64 = 0x77BF;
    /// Read files and directories.
    pub const READ: u64 = 0xC;
    /// Read a file.
    pub const READ_FILE: u64 = 0x4;
    /// Execute, write, read and truncate: a one-file bind.
    pub const ONE_FILE: u64 = 0x4007;
    /// The least ABI: it scopes signals and abstract sockets.
    pub const ABI: i32 = 6;
    /// The two scopes: abstract Unix sockets and signals.
    pub const SCOPES: u64 = 0x3;
}

/// The 21 paths below `/proc` that a file rule reads, when the guest has them.
pub const PROC_ENTRIES: [&str; 21] = [
    "cpuinfo",
    "cgroups",
    "meminfo",
    "stat",
    "uptime",
    "loadavg",
    "swaps",
    "diskstats",
    "partitions",
    "vmstat",
    "zoneinfo",
    "buddyinfo",
    "interrupts",
    "softirqs",
    "pressure",
    "sys/net",
    "sys/fs",
    "sys/vm/overcommit_ratio",
    "sys/vm/swappiness",
    "sys/kernel/random",
    "sys/kernel/threads-max",
];

/// What a Landlock rule is beneath.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Beneath {
    /// A bind copy of a directory, the scratch tmpfs, the bind point copy.
    Writable,
    /// `/proc/self`.
    ProcSelf,
    /// One of the `/proc` entries: a directory or a file.
    ProcEntry { dir: bool },
    /// The cgroup copy and the sysfs copies.
    ReadTree,
    /// A one-file copy, the file itself.
    OneFile,
}

impl Beneath {
    /// The rights of a rule beneath this.
    pub fn rights(&self) -> u64 {
        match self {
            Beneath::Writable => landlock::ALL_BUT_DEVICES,
            Beneath::ProcSelf | Beneath::ReadTree | Beneath::ProcEntry { dir: true } => {
                landlock::READ
            }
            Beneath::ProcEntry { dir: false } => landlock::READ_FILE,
            Beneath::OneFile => landlock::ONE_FILE,
        }
    }
}

/// The filesystem rights a domain handles: all 16 with the file rules, the three device ones
/// without.
pub const fn handled_fs(file_rules: bool) -> u64 {
    if file_rules {
        landlock::ALL_FS
    } else {
        landlock::DEVICES
    }
}

/// `statfs`'s `ST_` flags and the mount flags a view shows.
pub mod flags {
    pub const ST_RDONLY: u64 = 1;
    pub const ST_NOSUID: u64 = 2;
    pub const ST_NODEV: u64 = 4;
    pub const ST_NOEXEC: u64 = 8;
    pub const ST_SYNCHRONOUS: u64 = 16;
    pub const ST_MANDLOCK: u64 = 64;
    pub const ST_NOATIME: u64 = 1024;
    pub const ST_NODIRATIME: u64 = 2048;
    pub const ST_RELATIME: u64 = 4096;

    pub const MS_RDONLY: u32 = 1;
    pub const MS_NOSUID: u32 = 2;
    pub const MS_NODEV: u32 = 4;
    pub const MS_NOEXEC: u32 = 8;
    pub const MS_SYNCHRONOUS: u32 = 16;
    pub const MS_MANDLOCK: u32 = 64;
    pub const MS_NOATIME: u32 = 1024;
    pub const MS_NODIRATIME: u32 = 2048;
    pub const MS_RELATIME: u32 = 1 << 21;

    /// Each `ST_` flag and its mount flag.
    pub const PAIRS: [(u64, u32); 9] = [
        (ST_RDONLY, MS_RDONLY),
        (ST_NOSUID, MS_NOSUID),
        (ST_NODEV, MS_NODEV),
        (ST_NOEXEC, MS_NOEXEC),
        (ST_SYNCHRONOUS, MS_SYNCHRONOUS),
        (ST_MANDLOCK, MS_MANDLOCK),
        (ST_NOATIME, MS_NOATIME),
        (ST_NODIRATIME, MS_NODIRATIME),
        (ST_RELATIME, MS_RELATIME),
    ];
}

/// The flags a bind's view mount shows, computed once at the start: the base is `statfs`'s
/// flags of the directory the sentry holds, as mount flags, less `nosuid`; `--bind-flags`
/// names the four of read-only, `nosuid`, `nodev` and `noexec`, plus read-only and `noexec` where
/// the base holds them, so the view never says less than the guest kernel enforces.
pub fn view_flags(statfs_flags: u64, named: Option<BindFlags>) -> u32 {
    use flags::*;
    let mut base = 0u32;
    for (st, ms) in PAIRS {
        if statfs_flags & st != 0 {
            base |= ms;
        }
    }
    base &= !MS_NOSUID;
    let Some(n) = named else {
        return base;
    };
    let four = MS_RDONLY | MS_NOSUID | MS_NODEV | MS_NOEXEC;
    let mut out = base & !four;
    out |= base & (MS_RDONLY | MS_NOEXEC);
    for (on, ms) in [
        (n.read_only, MS_RDONLY),
        (n.nosuid, MS_NOSUID),
        (n.nodev, MS_NODEV),
        (n.noexec, MS_NOEXEC),
    ] {
        if on {
            out |= ms;
        }
    }
    out
}

/// `mount_setattr`'s attributes.
pub mod attr {
    pub const RDONLY: u64 = 0x1;
    pub const NOSUID: u64 = 0x2;
    pub const NODEV: u64 = 0x4;
    pub const NOEXEC: u64 = 0x8;
}

/// What a copy of the confinement's step 3 holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyKind {
    /// A bind of a directory, with its flags.
    Directory(Option<BindFlags>),
    /// The cgroup or a sysfs tree.
    ReadTree,
    /// The bind point: the whole tree a slave of the launcher's mount, then the top read-only.
    BindPoint,
    /// A bind of one file, with its flags.
    File(BindFlags),
}

impl CopyKind {
    /// The attributes the copy's `mount_setattr` sets.
    pub fn attributes(self) -> u64 {
        use attr::*;
        let named = |f: BindFlags| {
            (if f.read_only { RDONLY } else { 0 }) | (if f.noexec { NOEXEC } else { 0 })
        };
        match self {
            CopyKind::Directory(f) => NODEV | NOSUID | f.map_or(0, named),
            CopyKind::ReadTree | CopyKind::BindPoint => NODEV | NOSUID | RDONLY | NOEXEC,
            CopyKind::File(f) => NODEV | NOSUID | named(f),
        }
    }
}

/// The UID a launcher's control connections carry, read once in the sentry's root: 0 with no
/// user namespace; with one, the inside ID of the map line whose outside ID is 0 (it must differ
/// from the sentry's own ID), else the guest's overflow ID.
pub fn launcher_uid(userns: bool, uid_map: &str, overflow: u32, own: u32) -> Result<u32, String> {
    if !userns {
        return Ok(0);
    }
    for line in uid_map.lines() {
        let nums: Vec<u64> = line
            .split_whitespace()
            .filter_map(|w| w.parse().ok())
            .collect();
        let [inside, outside, count] = nums[..] else {
            continue;
        };
        if count == 0 || outside != 0 {
            continue;
        }
        let uid = u32::try_from(inside).map_err(|_| "a map line is out of range".to_owned())?;
        if uid == own {
            return Err("the launcher's user is the sentry's own".to_owned());
        }
        return Ok(uid);
    }
    Ok(overflow)
}

/// The ranges `close_range` closes so only 0 to 2 and `keep` stay open: each gap between kept
/// numbers, then everything past the last. A negative number is ignored.
pub fn close_gaps(keep: &[i32]) -> Vec<(u32, u32)> {
    let mut kept: Vec<u32> = (0..3)
        .chain(keep.iter().filter_map(|&f| u32::try_from(f).ok()))
        .collect();
    kept.sort_unstable();
    kept.dedup();
    let mut gaps = Vec::new();
    for pair in kept.windows(2) {
        if pair[1] > pair[0] + 1 {
            gaps.push((pair[0] + 1, pair[1] - 1));
        }
    }
    if let Some(&last) = kept.last()
        && last < u32::MAX
    {
        gaps.push((last + 1, u32::MAX));
    }
    gaps
}

/// One mapping of `/proc/self/maps`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub start: u64,
    pub end: u64,
    pub exec: bool,
    pub name: String,
}

/// Parses the lines of `/proc/self/maps`.
pub fn parse_maps(text: &str) -> Vec<Mapping> {
    text.lines()
        .filter_map(|line| {
            let mut w = line.split_whitespace();
            let range = w.next()?;
            let perms = w.next()?;
            let name = w.nth(3).unwrap_or("").to_owned();
            let (a, b) = range.split_once('-')?;
            Some(Mapping {
                start: u64::from_str_radix(a, 16).ok()?,
                end: u64::from_str_radix(b, 16).ok()?,
                exec: perms.as_bytes().get(2) == Some(&b'x'),
                name,
            })
        })
        .collect()
}

/// The executable ranges: every executable mapping but `[vsyscall]`, in address order.
pub fn exec_ranges(maps: &[Mapping]) -> Vec<(u64, u64)> {
    let mut out: Vec<(u64, u64)> = maps
        .iter()
        .filter(|m| m.exec && m.name != "[vsyscall]")
        .map(|m| (m.start, m.end))
        .collect();
    out.sort_unstable();
    out
}

/// The text range: the executable range that holds `code`.
pub fn text_range(ranges: &[(u64, u64)], code: u64) -> Option<(u64, u64)> {
    ranges.iter().copied().find(|&(s, e)| s <= code && code < e)
}

/// The `[vdso]` mapping.
pub fn vdso_range(maps: &[Mapping]) -> Option<(u64, u64)> {
    maps.iter()
        .find(|m| m.name == "[vdso]")
        .map(|m| (m.start, m.end))
}

/// The vDSO place of a new space: `0x7f0010000000 + (r & (2^27 - 1)) * 4096`, moved past each
/// executable range its 64 pages would touch, in address order.
pub fn vdso_place(random: u64, ranges: &[(u64, u64)]) -> u64 {
    const FLOOR: u64 = 0x7f00_1000_0000;
    const SPAN: u64 = 64 * 4096;
    let mut place = FLOOR + (random & ((1 << 27) - 1)) * 4096;
    let mut sorted = ranges.to_vec();
    sorted.sort_unstable();
    for (s, e) in sorted {
        if place < e && s < place + SPAN {
            place = e.next_multiple_of(4096);
        }
    }
    place
}

/// The UTS names when `uname` fails.
pub const FALLBACK_NAMES: (&str, &str) = ("sandbox", "(none)");

#[cfg(test)]
#[path = "plan.test.rs"]
mod tests;
