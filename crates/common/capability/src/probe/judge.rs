//! What each probe's raw reading means: pure functions over text, numbers and flags, so the
//! decisions are tested on every host.

// The Linux probes are the only callers outside the tests.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use crate::capability::HostCapability;
use crate::decision::ProbeOutcome;

/// The Firecracker release the node needs at least.
pub(crate) const FIRECRACKER_MIN: Version = Version::new(1, 17, 0);
/// The snapshot state format major the node's Firecracker writes.
pub(crate) const FIRECRACKER_STATE_MAJOR: u64 = 14;
/// The process flag every node Firecracker must name in its help.
pub(crate) const FIRECRACKER_DIRECT_IO_FLAG: &str = "--direct-io-block-devices";
/// The Cloud Hypervisor release line the node accepts.
pub(crate) const CLOUD_HYPERVISOR_LINE: u64 = 55;
/// The features every node Cloud Hypervisor is built with.
pub(crate) const CLOUD_HYPERVISOR_FEATURES: [&str; 3] = ["io_uring", "kvm", "local-cow"];
/// The erofs-utils release the node needs at least.
pub(crate) const EROFS_MIN: Version = Version::new(1, 9, 4);
/// The Landlock ABI a node needs at least.
pub(crate) const LANDLOCK_MIN_ABI: i64 = 4;
/// The Landlock ABI each VMM is restricted at, at most.
pub(crate) const LANDLOCK_VMM_ABI: i64 = 6;
/// The neighbour entries of the host's own a family needs, besides the stock.
pub(crate) const NEIGHBOUR_HOST_ENTRIES: u64 = 1_024;

/// The ublk feature bits the capabilities read.
pub(crate) const UBLK_F_USER_RECOVERY: u64 = 1 << 3;
pub(crate) const UBLK_F_USER_RECOVERY_REISSUE: u64 = 1 << 4;
pub(crate) const UBLK_F_USER_COPY: u64 = 1 << 7;
pub(crate) const UBLK_F_UPDATE_SIZE: u64 = 1 << 10;
pub(crate) const UBLK_F_BATCH_IO: u64 = 1 << 15;

/// A release number: major, minor, patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Version {
    pub(crate) major: u64,
    pub(crate) minor: u64,
    pub(crate) patch: u64,
}

impl Version {
    pub(crate) const fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The first release number in `text`: a word `[v]MAJOR.MINOR[.PATCH][suffix]`.
pub(crate) fn parse_version(text: &str) -> Option<Version> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | '"' | '[' | ']'))
        .find_map(parse_version_word)
}

fn parse_version_word(word: &str) -> Option<Version> {
    let word = word.strip_prefix('v').unwrap_or(word);
    let mut parts = word.splitn(3, '.');
    let major = digits(parts.next()?, true)?;
    let minor = digits(parts.next()?, false)?;
    let patch = match parts.next() {
        Some(rest) => digits(rest, false).unwrap_or(0),
        None => 0,
    };
    Some(Version::new(major, minor, patch))
}

/// The number at the start of `text`; `whole` asks for nothing after it.
fn digits(text: &str, whole: bool) -> Option<u64> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    if end == 0 || (whole && end != text.len()) {
        return None;
    }
    text[..end].parse().ok()
}

/// Whether `help` names `flag` as a word of its own.
pub(crate) fn names_flag(help: &str, flag: &str) -> bool {
    help.split(|c: char| c.is_whitespace() || matches!(c, ',' | '=' | '[' | ']' | '<' | '>'))
        .any(|word| word == flag)
}

/// The Firecracker binary from its `--version`, `--snapshot-version` and `--help`.
pub(crate) fn judge_firecracker(version: &str, snapshot: &str, help: &str) -> ProbeOutcome {
    let Some(release) = parse_version(version) else {
        return ProbeOutcome::absent(format!(
            "no version in its --version: {:?}",
            first_line(version)
        ));
    };
    if release < FIRECRACKER_MIN {
        return ProbeOutcome::absent(format!("Firecracker {release}, below {FIRECRACKER_MIN}"));
    }
    let Some(state) = parse_version(snapshot) else {
        return ProbeOutcome::absent(format!(
            "Firecracker {release} reports no snapshot state format: {:?}",
            first_line(snapshot)
        ));
    };
    if state.major != FIRECRACKER_STATE_MAJOR {
        return ProbeOutcome::absent(format!(
            "Firecracker {release} writes snapshot state {}.{}, not {FIRECRACKER_STATE_MAJOR}",
            state.major, state.minor
        ));
    }
    if !names_flag(help, FIRECRACKER_DIRECT_IO_FLAG) {
        return ProbeOutcome::absent(format!(
            "Firecracker {release}: its --help does not name {FIRECRACKER_DIRECT_IO_FLAG}"
        ));
    }
    ProbeOutcome::present(format!(
        "Firecracker {release}, snapshot state {}.{}",
        state.major, state.minor
    ))
}

/// A flag the binary's `--help` must name.
pub(crate) fn judge_help_flag(binary: &str, help: &str, flag: &str) -> ProbeOutcome {
    if names_flag(help, flag) {
        ProbeOutcome::present(format!("{binary} --help names {flag}"))
    } else {
        ProbeOutcome::absent(format!("{binary} --help does not name {flag}"))
    }
}

/// The features `cloud-hypervisor --version -v` lists on its `Enabled features:` line.
pub(crate) fn enabled_features(text: &str) -> Option<Vec<String>> {
    let line = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("Enabled features:"))?;
    let list = line.trim().trim_start_matches('[').trim_end_matches(']');
    Some(
        list.split(',')
            .map(|item| item.trim().trim_matches('"').trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect(),
    )
}

/// The Cloud Hypervisor binary from `--version -v`: its release line, and every required feature
/// on its feature list. No capability is inferred from the version string.
pub(crate) fn judge_cloud_hypervisor(text: &str, extra_features: &[String]) -> ProbeOutcome {
    let Some(release) = parse_version(text) else {
        return ProbeOutcome::absent(format!(
            "no version in its --version: {:?}",
            first_line(text)
        ));
    };
    if release.major != CLOUD_HYPERVISOR_LINE {
        return ProbeOutcome::absent(format!(
            "cloud-hypervisor v{}, not release line {CLOUD_HYPERVISOR_LINE}",
            release.major
        ));
    }
    let Some(features) = enabled_features(text) else {
        return ProbeOutcome::absent(format!(
            "cloud-hypervisor v{release} lists no enabled features"
        ));
    };
    let missing: Vec<&str> = CLOUD_HYPERVISOR_FEATURES
        .iter()
        .copied()
        .chain(extra_features.iter().map(String::as_str))
        .filter(|wanted| !features.iter().any(|feature| feature == wanted))
        .collect();
    if missing.is_empty() {
        ProbeOutcome::present(format!(
            "cloud-hypervisor v{release} with {}",
            features.join(", ")
        ))
    } else {
        ProbeOutcome::absent(format!(
            "cloud-hypervisor v{release} lacks the features {}",
            missing.join(", ")
        ))
    }
}

/// `mkfs.erofs --version`: erofs-utils 1.9.4 or later.
pub(crate) fn judge_erofs(text: &str) -> ProbeOutcome {
    match parse_version(text) {
        Some(release) if release >= EROFS_MIN => {
            ProbeOutcome::present(format!("erofs-utils {release}"))
        }
        Some(release) => ProbeOutcome::absent(format!("erofs-utils {release}, below {EROFS_MIN}")),
        None => ProbeOutcome::absent(format!(
            "no version in mkfs.erofs --version: {:?}",
            first_line(text)
        )),
    }
}

/// What the host's KVM modules are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KvmModules {
    pub(crate) intel: bool,
    pub(crate) amd: bool,
    pub(crate) pvm: bool,
    /// Whether the core `kvm` module is present (built in or loaded).
    pub(crate) core: bool,
    /// Whether the host's architecture has no vendor module (arm64): there the core module
    /// serves `/dev/kvm` on its own.
    pub(crate) vendorless: bool,
    /// Whether `kvm_pvm` is installed for the running kernel, loaded or not.
    pub(crate) pvm_installed: bool,
    /// The kernel's boot arguments.
    pub(crate) cmdline: String,
    /// The kernel's line on Meltdown, where it has one.
    pub(crate) meltdown: Option<String>,
}

impl KvmModules {
    fn vendor(&self) -> Option<&'static str> {
        match (self.intel, self.amd) {
            (true, _) => Some("kvm_intel"),
            (false, true) => Some("kvm_amd"),
            (false, false) => None,
        }
    }
}

/// The boot arguments that a kernel booted with `cmdline`, whose Meltdown line is `meltdown`,
/// lacks for `kvm_pvm` to load. Page-table isolation keeps it out, and only a kernel that runs it
/// needs it turned off: a CPU that Meltdown does not reach runs none.
pub(crate) fn pvm_missing_arguments(cmdline: &str, meltdown: Option<&str>) -> Vec<&'static str> {
    let is_fixed = cmdline
        .split_whitespace()
        .any(|argument| argument == "nokaslr");
    let isolates = meltdown.is_some_and(|line| line.trim() == "Mitigation: PTI");
    let of = |lacks: bool, argument| lacks.then_some(argument);
    of(!is_fixed, "nokaslr")
        .into_iter()
        .chain(of(
            isolates,
            "pti=off (only where the tenants accept a host open to Meltdown)",
        ))
        .collect()
}

/// `kvm`: `/dev/kvm` opens (`opens` is its error otherwise) and exactly one module kind serves it:
/// a vendor module or `kvm_pvm`, or on an architecture without vendor modules (arm64) the core
/// module.
pub(crate) fn judge_kvm(opens: Result<(), String>, modules: &KvmModules) -> ProbeOutcome {
    let hint = || {
        if !modules.pvm_installed {
            return String::new();
        }
        let missing = pvm_missing_arguments(&modules.cmdline, modules.meltdown.as_deref());
        if missing.is_empty() {
            "; kvm_pvm is installed but not loaded".to_owned()
        } else {
            format!(
                "; kvm_pvm is installed but not loaded: the boot arguments lack {}",
                missing.join(" and ")
            )
        }
    };
    if modules.intel && modules.amd {
        return ProbeOutcome::absent("kvm_intel and kvm_amd are both loaded");
    }
    let core_only = modules.vendorless && modules.core;
    match (modules.vendor(), modules.pvm) {
        (Some(vendor), true) => {
            return ProbeOutcome::absent(format!(
                "kvm_pvm and {vendor} are both loaded; blacklist {vendor} in modprobe.d"
            ));
        }
        (None, false) if !core_only => {
            return ProbeOutcome::absent(format!("no KVM module is loaded{}", hint()));
        }
        (Some(_) | None, false) | (None, true) => {}
    }
    let kind = match (modules.vendor(), modules.pvm) {
        (Some(vendor), _) => vendor,
        (None, true) => "kvm_pvm",
        (None, false) => "kvm",
    };
    match opens {
        Ok(()) => ProbeOutcome::present(format!("{kind} serves /dev/kvm")),
        Err(error) => ProbeOutcome::absent(format!("{kind} is loaded; /dev/kvm: {error}")),
    }
}

/// The warning of a vendor module serving `/dev/kvm` beside an installed, unloaded `kvm_pvm`.
pub(crate) fn kvm_warning(modules: &KvmModules) -> Option<String> {
    let vendor = modules.vendor()?;
    (modules.pvm_installed && !modules.pvm)
        .then(|| format!("{vendor} serves /dev/kvm beside an installed kvm_pvm that is not loaded"))
}

/// The warning of the CPU's Meltdown line, which no check judges.
pub(crate) fn meltdown_warning(line: &str) -> Option<String> {
    let line = line.trim();
    line.starts_with("Vulnerable")
        .then(|| format!("the CPU's Meltdown line reads {line:?}"))
}

/// `landlock`: the kernel's ABI (or why it is unknown), 4 or later.
pub(crate) fn judge_landlock(abi: Result<i64, String>) -> ProbeOutcome {
    match abi {
        Ok(abi) if abi >= LANDLOCK_MIN_ABI => ProbeOutcome::present(format!(
            "Landlock ABI {abi}; each VMM is restricted at ABI {}",
            abi.min(LANDLOCK_VMM_ABI)
        )),
        Ok(abi) => ProbeOutcome::absent(format!("Landlock ABI {abi}, below {LANDLOCK_MIN_ABI}")),
        Err(error) => ProbeOutcome::absent(format!("no Landlock: {error}")),
    }
}

/// The controllers a `cgroup.controllers` file lists.
pub(crate) fn controllers(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

/// Whether a `cgroup.controllers` file lists every one of `wanted`.
pub(crate) fn judge_controllers(text: &str, wanted: &[&str]) -> ProbeOutcome {
    let listed = controllers(text);
    let missing: Vec<&str> = wanted
        .iter()
        .copied()
        .filter(|controller| !listed.contains(controller))
        .collect();
    if missing.is_empty() {
        ProbeOutcome::present(format!("the root delegates {}", wanted.join(" and ")))
    } else {
        ProbeOutcome::absent(format!(
            "the root does not delegate {} (it delegates: {})",
            missing.join(" and "),
            listed.join(" ")
        ))
    }
}

/// The filesystem type mounted at the deepest mount point holding `path`, from the text of
/// `/proc/self/mounts`; a later mount at one point hides an earlier one.
pub(crate) fn fs_type_of(mounts: &str, path: &Path) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for line in mounts.lines() {
        let mut fields = line.split_whitespace();
        let (Some(_source), Some(point), Some(fs_type)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let point = PathBuf::from(unescape_mount(point));
        if !path.starts_with(&point) {
            continue;
        }
        let depth = point
            .components()
            .filter(|component| matches!(component, Component::Normal(_)))
            .count();
        if best.as_ref().is_none_or(|(deepest, _)| depth >= *deepest) {
            best = Some((depth, fs_type.to_owned()));
        }
    }
    best.map(|(_, fs_type)| fs_type)
}

/// A mount point with its octal escapes (`\040` for a space) undone.
fn unescape_mount(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && let Some(code) = bytes.get(i + 1..i + 4)
            && code.iter().all(|b| (b'0'..=b'7').contains(b))
        {
            let value = code
                .iter()
                .fold(0u32, |value, digit| value * 8 + u32::from(digit - b'0'));
            if let Ok(byte) = u8::try_from(value) {
                out.push(byte);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A sysctl's integer value from its file's text.
pub(crate) fn parse_sysctl(text: &str) -> Option<i64> {
    text.split_whitespace().next()?.parse().ok()
}

/// `ip_forwarding`: the forwarding sysctl of each family the profile uses is on.
pub(crate) fn judge_forwarding(
    ipv4: Option<Option<i64>>,
    ipv6: Option<Option<i64>>,
) -> ProbeOutcome {
    let mut off = Vec::new();
    for (name, value) in [
        ("net.ipv4.ip_forward", ipv4),
        ("net.ipv6.conf.all.forwarding", ipv6),
    ] {
        match value {
            None => {}
            Some(Some(1)) => {}
            Some(Some(other)) => off.push(format!("{name} is {other}")),
            Some(None) => off.push(format!("{name} cannot be read")),
        }
    }
    if off.is_empty() {
        ProbeOutcome::present("forwarding is on for the profile's families")
    } else {
        ProbeOutcome::absent(off.join("; "))
    }
}

/// `local_bind_detection`: the `ip_nonlocal_bind` sysctl of each family the profile uses is 0.
pub(crate) fn judge_nonlocal_bind(
    ipv4: Option<Option<i64>>,
    ipv6: Option<Option<i64>>,
) -> ProbeOutcome {
    let mut on = Vec::new();
    for (name, value) in [
        ("net.ipv4.ip_nonlocal_bind", ipv4),
        ("net.ipv6.ip_nonlocal_bind", ipv6),
    ] {
        match value {
            None | Some(Some(0)) => {}
            Some(Some(other)) => on.push(format!("{name} is {other}")),
            Some(None) => on.push(format!("{name} cannot be read")),
        }
    }
    if on.is_empty() {
        ProbeOutcome::present("ip_nonlocal_bind is 0 for the profile's families")
    } else {
        ProbeOutcome::absent(on.join("; "))
    }
}

/// One family's neighbour limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NeighbourJudgement {
    /// Whether the hard limit holds what the node needs.
    pub(crate) holds: bool,
    pub(crate) found: String,
    /// Below the soft limit: a warning, not a refusal.
    pub(crate) warning: Option<String>,
}

/// One family's neighbour table: its hard limit (`gc_thresh3`) holds the host's own 1,024
/// entries and the stock; below the soft limit (`gc_thresh2`) only warns.
pub(crate) fn judge_neighbour(
    family: &str,
    soft: Option<i64>,
    hard: Option<i64>,
    stock: u64,
) -> NeighbourJudgement {
    let needed = NEIGHBOUR_HOST_ENTRIES.saturating_add(stock);
    let as_count = |value: Option<i64>| value.and_then(|value| u64::try_from(value).ok());
    let Some(hard) = as_count(hard) else {
        return NeighbourJudgement {
            holds: false,
            found: format!("{family} gc_thresh3 cannot be read"),
            warning: None,
        };
    };
    let warning = match as_count(soft) {
        Some(soft) if soft < needed => Some(format!(
            "{family} gc_thresh2 is {soft}, below the {needed} entries the node needs"
        )),
        _ => None,
    };
    NeighbourJudgement {
        holds: hard >= needed,
        found: format!("{family} gc_thresh3 is {hard}; the node needs {needed}"),
        warning,
    }
}

/// The bits of the ublk feature word a capability needs.
pub(crate) fn ublk_bits(capability: HostCapability) -> Option<u64> {
    match capability {
        HostCapability::Ublk => Some(0),
        HostCapability::UblkWorkerRecovery => {
            Some(UBLK_F_USER_RECOVERY | UBLK_F_USER_RECOVERY_REISSUE)
        }
        HostCapability::UblkUserCopy => Some(UBLK_F_USER_COPY),
        HostCapability::UblkUpdateSize => Some(UBLK_F_UPDATE_SIZE),
        HostCapability::UblkBatchIo => Some(UBLK_F_BATCH_IO | UBLK_F_USER_COPY),
        _ => None,
    }
}

/// A ublk capability from the driver's feature word.
pub(crate) fn judge_ublk(capability: HostCapability, word: u64) -> ProbeOutcome {
    let Some(bits) = ublk_bits(capability) else {
        return ProbeOutcome::absent(format!(
            "{capability} is not read from the ublk feature word"
        ));
    };
    if word & bits == bits {
        ProbeOutcome::present(format!("the ublk feature word is {word:#x}"))
    } else {
        ProbeOutcome::absent(format!(
            "the ublk feature word {word:#x} lacks {:#x}",
            bits & !word
        ))
    }
}

/// What a VMM account needs of a path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    /// Read it.
    pub read: bool,
    /// Write it.
    pub write: bool,
    /// Execute it, or search it as a directory.
    pub execute: bool,
}

/// A VMM account: its user and its groups.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmAccount {
    /// Its user ID.
    pub uid: u32,
    /// Its primary and supplementary group IDs.
    pub gids: Vec<u32>,
}

/// Whether `account` may access a file of `mode`, owned by `owner` and `group`, as `want` asks,
/// by the file's permission bits.
pub(crate) fn access_allowed(
    mode: u32,
    owner: u32,
    group: u32,
    account: &VmmAccount,
    want: Access,
) -> bool {
    if account.uid == 0 {
        return !want.execute || mode & 0o111 != 0;
    }
    let shift = if account.uid == owner {
        6
    } else if account.gids.contains(&group) {
        3
    } else {
        0
    };
    let bits = (mode >> shift) & 0o7;
    (!want.read || bits & 0o4 != 0)
        && (!want.write || bits & 0o2 != 0)
        && (!want.execute || bits & 0o1 != 0)
}

/// The first executable file named `name` in the directories of `search_path`.
pub(crate) fn find_in_path(name: &str, search_path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(search_path)
        .map(|directory| directory.join(name))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("").trim()
}

#[cfg(test)]
#[path = "judge.test.rs"]
mod tests;
