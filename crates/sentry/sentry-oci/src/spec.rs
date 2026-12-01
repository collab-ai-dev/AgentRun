//! What the runtime reads of a spec: `config.json`'s properties that it knows, checked in order
//! (the first failure is the error), and the view of the container that `create` builds from.
//! A property the runtime does not know is ignored; a known one the sentry cannot honor is
//! refused by name.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use agentrun_sentry_control::{CapabilitySets, Rlimit, SeccompFilter, TerminalSize};
use serde::Deserialize;
use serde_json::Value;

use crate::error::{Error, refused};
use crate::idmap::{self, IdMap};
use crate::mounts::{self, Mapping, Mount, MountKind, MountPlan};
use crate::names;
use crate::resources::{self, CgroupWrite, Resources};
use crate::seccomp::{self, Seccomp};

/// The annotations that mark a pod's sandbox container, with the value `sandbox`.
pub const SANDBOX_ANNOTATIONS: [&str; 2] = [
    "io.kubernetes.cri.container-type",
    "io.kubernetes.cri-o.ContainerType",
];

/// `config.json`, as far as the runtime reads it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spec {
    pub oci_version: Option<String>,
    pub root: Option<Root>,
    pub process: Option<Process>,
    pub hostname: Option<String>,
    pub domainname: Option<String>,
    pub mounts: Option<Vec<Mount>>,
    pub hooks: Option<Hooks>,
    pub annotations: Option<BTreeMap<String, String>>,
    pub linux: Option<Linux>,
}

/// `root`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Root {
    pub path: Option<String>,
    pub readonly: Option<bool>,
}

/// `process`, and the whole of an `exec`'s `process.json`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Process {
    pub terminal: Option<bool>,
    pub console_size: Option<ConsoleSize>,
    pub user: Option<User>,
    pub args: Option<Vec<String>>,
    pub command_line: Option<Value>,
    pub env: Option<Vec<String>>,
    pub cwd: Option<String>,
    pub capabilities: Option<Capabilities>,
    pub rlimits: Option<Vec<ProcessRlimit>>,
    pub no_new_privileges: Option<bool>,
    pub apparmor_profile: Option<String>,
    pub oom_score_adj: Option<i64>,
    pub selinux_label: Option<String>,
    pub io_priority: Option<Value>,
    pub scheduler: Option<Value>,
    #[serde(rename = "execCPUAffinity")]
    pub exec_cpu_affinity: Option<Value>,
}

/// `process.consoleSize`.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct ConsoleSize {
    #[serde(default)]
    pub height: u64,
    #[serde(default)]
    pub width: u64,
}

/// `process.user`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    #[serde(default)]
    pub uid: u32,
    #[serde(default)]
    pub gid: u32,
    pub umask: Option<u32>,
    pub additional_gids: Option<Vec<u32>>,
}

/// `process.capabilities`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Capabilities {
    pub bounding: Option<Vec<String>>,
    pub effective: Option<Vec<String>>,
    pub inheritable: Option<Vec<String>>,
    pub permitted: Option<Vec<String>>,
    pub ambient: Option<Vec<String>>,
}

/// One of `process.rlimits`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct ProcessRlimit {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub hard: u64,
    #[serde(default)]
    pub soft: u64,
}

/// `hooks`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hooks {
    pub prestart: Option<Vec<Value>>,
    pub create_runtime: Option<Vec<Value>>,
    pub create_container: Option<Vec<Value>>,
    pub start_container: Option<Vec<Value>>,
    pub poststart: Option<Vec<Value>>,
    pub poststop: Option<Vec<Value>>,
}

/// `linux`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Linux {
    pub uid_mappings: Option<Vec<IdMap>>,
    pub gid_mappings: Option<Vec<IdMap>>,
    pub sysctl: Option<BTreeMap<String, String>>,
    pub resources: Option<Resources>,
    pub cgroups_path: Option<String>,
    pub namespaces: Option<Vec<Namespace>>,
    pub devices: Option<Vec<Device>>,
    pub seccomp: Option<Seccomp>,
    pub rootfs_propagation: Option<String>,
    pub masked_paths: Option<Vec<String>>,
    pub readonly_paths: Option<Vec<String>>,
    pub mount_label: Option<String>,
    pub intel_rdt: Option<Value>,
    pub time_offsets: Option<Value>,
    pub net_devices: Option<Value>,
    pub memory_policy: Option<Value>,
    pub personality: Option<Personality>,
}

/// One of `linux.namespaces`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Namespace {
    #[serde(rename = "type")]
    pub kind: String,
    pub path: Option<String>,
}

/// One of `linux.devices`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Device {
    #[serde(default)]
    pub path: String,
}

/// `linux.personality`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Personality {
    #[serde(default)]
    pub domain: String,
    pub flags: Option<Vec<String>>,
}

/// The checked process: what a `Spawn` carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessView {
    pub args: Vec<String>,
    pub env: Vec<String>,
    /// Absolute; `/` when the spec gives none.
    pub cwd: String,
    pub uid: u32,
    pub gid: u32,
    pub groups: Vec<u32>,
    pub umask: Option<u32>,
    pub capabilities: Option<CapabilitySets>,
    pub rlimits: Vec<Rlimit>,
    pub no_new_privs: bool,
    pub oom_score_adj: Option<i16>,
    pub terminal: bool,
    pub console_size: Option<TerminalSize>,
}

/// What a namespace of the spec asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ns {
    /// Not named: the guest's (or the runtime's).
    Absent,
    /// Named with no path: a new one.
    New,
    /// Named with a path: join it.
    Path(String),
}

/// The container's user namespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UserNamespace {
    /// The sentry stays in the runtime's namespace.
    None,
    /// A new namespace with these maps.
    New { uid: Vec<IdMap>, gid: Vec<IdMap> },
    /// The namespace at the path; its own maps must equal the spec's when the spec gives them.
    Join {
        path: String,
        expect: Option<(Vec<IdMap>, Vec<IdMap>)>,
    },
}

impl UserNamespace {
    /// Whether the container has a user namespace.
    pub fn exists(&self) -> bool {
        !matches!(self, UserNamespace::None)
    }
}

/// The namespaces the runtime makes, joins or leaves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Namespaces {
    pub network: Ns,
    pub ipc: Ns,
    pub uts: Ns,
    pub user: UserNamespace,
}

/// The checked spec: everything `create` acts on.
#[derive(Clone, Debug)]
pub struct SpecView {
    /// `root.path`, joined to the bundle when relative.
    pub root: PathBuf,
    pub readonly: bool,
    pub process: ProcessView,
    pub hostname: Option<String>,
    pub domainname: Option<String>,
    pub mounts: Vec<MountPlan>,
    pub annotations: BTreeMap<String, String>,
    /// A pod's sandbox container: the keeper runs in place of a sentry.
    pub sandbox: bool,
    pub namespaces: Namespaces,
    /// The `net.*` sysctls, in key order.
    pub sysctls: Vec<(String, String)>,
    /// The cgroup's path below the hierarchy, absolute and clean.
    pub cgroups_path: String,
    pub resources: Vec<CgroupWrite>,
    pub masked_paths: Vec<String>,
    pub readonly_paths: Vec<String>,
    pub seccomp: Option<SeccompFilter>,
}

/// What a check needs beside the spec.
#[derive(Clone, Copy, Debug)]
pub struct CheckContext<'a> {
    pub id: &'a str,
    /// The bundle's canonical path.
    pub bundle: &'a Path,
    pub systemd_cgroup: bool,
}

/// Checks a spec in the order the runtime checks it.
pub fn check(spec: &Spec, cx: CheckContext<'_>) -> Result<SpecView, Error> {
    // 1. ociVersion, root, root.path.
    if let Some(v) = spec.oci_version.as_deref()
        && !v.is_empty()
        && !v.starts_with("1.")
    {
        return Err(refused(format!("ociVersion {v} is not 1.x")));
    }
    let root = spec
        .root
        .as_ref()
        .ok_or_else(|| refused("root is required"))?;
    let root_path = root
        .path
        .as_deref()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| refused("root.path is required"))?;
    let root_path = if Path::new(root_path).is_absolute() {
        PathBuf::from(root_path)
    } else {
        cx.bundle.join(root_path)
    };

    // 2. process.
    let process = check_process(
        spec.process
            .as_ref()
            .ok_or_else(|| refused("process is required"))?,
        "process",
    )?;

    // 3. hooks; the refused linux objects; mountLabel; personality; rootfsPropagation; devices;
    // the keys of sysctl.
    if let Some(h) = &spec.hooks {
        for (name, list) in [
            ("prestart", &h.prestart),
            ("createRuntime", &h.create_runtime),
            ("createContainer", &h.create_container),
            ("startContainer", &h.start_container),
            ("poststart", &h.poststart),
            ("poststop", &h.poststop),
        ] {
            if list.as_ref().is_some_and(|l| !l.is_empty()) {
                return Err(refused(format!(
                    "hooks.{name} is not supported by the sentry"
                )));
            }
        }
    }
    let empty = Linux::default();
    let linux = spec.linux.as_ref().unwrap_or(&empty);
    for (name, value) in [
        ("timeOffsets", &linux.time_offsets),
        ("netDevices", &linux.net_devices),
        ("intelRdt", &linux.intel_rdt),
        ("memoryPolicy", &linux.memory_policy),
    ] {
        if value.is_some() {
            return Err(refused(format!(
                "linux.{name} is not supported by the sentry"
            )));
        }
    }
    if linux.mount_label.as_deref().is_some_and(|l| !l.is_empty()) {
        return Err(refused(
            "linux.mountLabel is not supported by the sentry: the guest has no SELinux",
        ));
    }
    if let Some(p) = &linux.personality
        && (p.domain != "LINUX" || p.flags.as_ref().is_some_and(|f| !f.is_empty()))
    {
        return Err(refused(format!(
            "linux.personality {} is not supported by the sentry: only LINUX with no flags",
            p.domain
        )));
    }
    if let Some(p) = linux.rootfs_propagation.as_deref()
        && !matches!(
            p,
            "" | "private" | "rprivate" | "slave" | "rslave" | "unbindable" | "runbindable"
        )
    {
        return Err(refused(format!(
            "linux.rootfsPropagation {p} is not supported by the sentry"
        )));
    }
    for d in linux.devices.iter().flatten() {
        if !matches!(
            d.path.as_str(),
            "/dev/null"
                | "/dev/zero"
                | "/dev/full"
                | "/dev/random"
                | "/dev/urandom"
                | "/dev/tty"
                | "/dev/ptmx"
        ) {
            return Err(refused(format!(
                "linux.devices: {} is not supported by the sentry, which serves its own devices",
                d.path
            )));
        }
    }
    let mut sysctls = Vec::new();
    for (key, value) in linux.sysctl.iter().flatten() {
        if !key.starts_with("net.") || key.contains("..") || key.contains('/') {
            return Err(refused(format!(
                "linux.sysctl {key} is not supported by the sentry: only net. keys"
            )));
        }
        sysctls.push((key.clone(), value.clone()));
    }

    // 4. --systemd-cgroup; cgroupsPath; resources.
    if cx.systemd_cgroup {
        return Err(refused(
            "--systemd-cgroup: the guest runs no systemd; use cgroupfs",
        ));
    }
    let cgroups_path = match linux.cgroups_path.as_deref() {
        None | Some("") => mounts::clean(&format!("/{}", cx.id)),
        Some(p) => {
            let clean = mounts::clean(p);
            if clean == "/" {
                return Err(refused(format!(
                    "linux.cgroupsPath {p} names the hierarchy's root"
                )));
            }
            clean
        }
    };
    let resources = match &linux.resources {
        Some(r) => resources::plan(r)?,
        None => Vec::new(),
    };

    // 5. The namespaces; the user namespace's maps; the network namespace of the sysctls.
    let namespaces = check_namespaces(linux)?;
    if !sysctls.is_empty() && namespaces.network == Ns::Absent {
        return Err(refused(
            "linux.sysctl needs a network namespace of the container's own: the write would change the guest's",
        ));
    }

    // 6. Each mount in the spec's order; idmap with no maps; the seccomp profile.
    let has_userns = namespaces.user.exists();
    let mut planned = Vec::new();
    for (index, m) in spec.mounts.iter().flatten().enumerate() {
        planned.push(mounts::plan(index, m, cx.bundle, has_userns)?);
    }
    let seccomp = linux.seccomp.as_ref().map(seccomp::compile).transpose()?;

    let annotations = spec.annotations.clone().unwrap_or_default();
    let sandbox = SANDBOX_ANNOTATIONS
        .iter()
        .any(|key| annotations.get(*key).is_some_and(|v| v == "sandbox"));
    Ok(SpecView {
        root: root_path,
        readonly: root.readonly.unwrap_or(false),
        process,
        hostname: spec.hostname.clone().filter(|h| !h.is_empty()),
        domainname: spec.domainname.clone().filter(|d| !d.is_empty()),
        mounts: planned,
        annotations,
        sandbox,
        namespaces,
        sysctls,
        cgroups_path,
        resources,
        masked_paths: clean_all(linux.masked_paths.as_deref()),
        readonly_paths: clean_all(linux.readonly_paths.as_deref()),
        seccomp,
    })
}

fn clean_all(paths: Option<&[String]>) -> Vec<String> {
    paths
        .unwrap_or_default()
        .iter()
        .map(|p| mounts::clean(p))
        .collect()
}

/// Checks a process by the `process` rows; `what` names it in a refusal.
pub fn check_process(p: &Process, what: &str) -> Result<ProcessView, Error> {
    let args = p
        .args
        .clone()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| refused(format!("{what}.args is required and not empty")))?;
    if p.command_line.is_some() {
        return Err(refused(format!(
            "{what}.commandLine is not supported by the sentry"
        )));
    }
    if p.apparmor_profile.as_deref().is_some_and(|s| !s.is_empty()) {
        return Err(refused(format!(
            "{what}.apparmorProfile is not supported by the sentry: the guest has no AppArmor"
        )));
    }
    if p.selinux_label.as_deref().is_some_and(|s| !s.is_empty()) {
        return Err(refused(format!(
            "{what}.selinuxLabel is not supported by the sentry: the guest has no SELinux"
        )));
    }
    for (name, value) in [
        ("ioPriority", &p.io_priority),
        ("scheduler", &p.scheduler),
        ("execCPUAffinity", &p.exec_cpu_affinity),
    ] {
        if value.is_some() {
            return Err(refused(format!(
                "{what}.{name} is not supported by the sentry"
            )));
        }
    }
    let cwd = match p.cwd.as_deref() {
        None | Some("") => "/".to_owned(),
        Some(c) if c.starts_with('/') => c.to_owned(),
        Some(c) => {
            return Err(refused(format!("{what}.cwd {c} is not absolute")));
        }
    };
    let capabilities = p
        .capabilities
        .as_ref()
        .map(|c| capability_sets(c, what))
        .transpose()?;
    let mut rlimits = Vec::new();
    for r in p.rlimits.iter().flatten() {
        let resource = names::rlimit(&r.kind)
            .ok_or_else(|| refused(format!("{what}.rlimits: unknown limit \"{}\"", r.kind)))?;
        if r.soft > r.hard {
            return Err(refused(format!(
                "{what}.rlimits: {} has a soft limit above its hard limit",
                r.kind
            )));
        }
        rlimits.push(Rlimit {
            resource,
            soft: r.soft,
            hard: r.hard,
        });
    }
    let oom_score_adj = match p.oom_score_adj {
        None => None,
        Some(v) => Some(
            i16::try_from(v)
                .ok()
                .filter(|v| (-1000..=1000).contains(v))
                .ok_or_else(|| {
                    refused(format!("{what}.oomScoreAdj {v} is outside -1000 to 1000"))
                })?,
        ),
    };
    let user = p.user.clone().unwrap_or_default();
    let clamp = |v: u64| u16::try_from(v).unwrap_or(u16::MAX);
    Ok(ProcessView {
        args,
        env: p.env.clone().unwrap_or_default(),
        cwd,
        uid: user.uid,
        gid: user.gid,
        groups: user.additional_gids.unwrap_or_default(),
        umask: user.umask,
        capabilities,
        rlimits,
        no_new_privs: p.no_new_privileges.unwrap_or(false),
        oom_score_adj,
        terminal: p.terminal.unwrap_or(false),
        console_size: p.console_size.map(|s| TerminalSize {
            rows: clamp(s.height),
            columns: clamp(s.width),
        }),
    })
}

fn capability_sets(c: &Capabilities, what: &str) -> Result<CapabilitySets, Error> {
    let mask = |set: &Option<Vec<String>>, name: &str| -> Result<u64, Error> {
        let mut m = 0u64;
        for cap in set.iter().flatten() {
            let n = names::capability(cap).ok_or_else(|| {
                refused(format!(
                    "{what}.capabilities.{name}: unknown capability \"{cap}\""
                ))
            })?;
            m |= 1u64 << n;
        }
        Ok(m)
    };
    let sets = CapabilitySets {
        bounding: mask(&c.bounding, "bounding")?,
        effective: mask(&c.effective, "effective")?,
        permitted: mask(&c.permitted, "permitted")?,
        inheritable: mask(&c.inheritable, "inheritable")?,
        ambient: mask(&c.ambient, "ambient")?,
    };
    if sets.effective & !sets.permitted != 0 {
        return Err(refused(format!(
            "{what}.capabilities: an effective capability is not permitted"
        )));
    }
    if sets.ambient & !(sets.permitted & sets.inheritable) != 0 {
        return Err(refused(format!(
            "{what}.capabilities: an ambient capability is not permitted and inheritable"
        )));
    }
    Ok(sets)
}

fn check_namespaces(linux: &Linux) -> Result<Namespaces, Error> {
    let mut seen: BTreeMap<&str, Ns> = BTreeMap::new();
    for ns in linux.namespaces.iter().flatten() {
        let kind = ns.kind.as_str();
        if !matches!(
            kind,
            "pid" | "network" | "mount" | "ipc" | "uts" | "user" | "cgroup" | "time"
        ) {
            return Err(refused(format!(
                "linux.namespaces: unknown namespace type \"{kind}\""
            )));
        }
        let value = match ns.path.as_deref() {
            None | Some("") => Ns::New,
            Some(p) => Ns::Path(p.to_owned()),
        };
        if seen.insert(kind, value).is_some() {
            return Err(refused(format!(
                "linux.namespaces: the {kind} namespace is named twice"
            )));
        }
    }
    let get = |kind: &str| seen.get(kind).cloned().unwrap_or(Ns::Absent);
    match get("pid") {
        Ns::New => {}
        Ns::Path(p) => {
            return Err(refused(format!(
                "pid namespace {p}: a sentry cannot join another container's processes"
            )));
        }
        Ns::Absent => {
            return Err(refused(
                "the host's pid namespace is not supported by the sentry",
            ));
        }
    }
    match get("mount") {
        Ns::New => {}
        Ns::Path(p) => {
            return Err(refused(format!(
                "mount namespace {p}: the sentry's view needs a new mount namespace"
            )));
        }
        Ns::Absent => {
            return Err(refused(
                "the host's mount namespace is not supported by the sentry",
            ));
        }
    }
    if get("time") != Ns::Absent {
        return Err(refused("the time namespace is not supported by the sentry"));
    }
    if let Ns::Path(p) = get("cgroup") {
        return Err(refused(format!(
            "cgroup namespace {p}: joining one is not supported by the sentry"
        )));
    }
    let ipc = get("ipc");
    if ipc == Ns::Absent {
        return Err(refused(
            "the host's ipc namespace is not supported by the sentry",
        ));
    }
    let uts = get("uts");
    if uts == Ns::Absent {
        return Err(refused(
            "the host's uts namespace is not supported by the sentry",
        ));
    }
    let maps = match (&linux.uid_mappings, &linux.gid_mappings) {
        (None, None) => None,
        (Some(u), Some(g)) if u.is_empty() && g.is_empty() => None,
        (u, g) => Some((u.clone().unwrap_or_default(), g.clone().unwrap_or_default())),
    };
    let user = match (get("user"), maps) {
        (Ns::Absent, None) => UserNamespace::None,
        (Ns::Absent, Some(_)) => {
            return Err(refused(
                "linux.uidMappings and gidMappings need a user namespace",
            ));
        }
        (Ns::New, Some((uid, gid))) if !uid.is_empty() && !gid.is_empty() => {
            idmap::check_form(&uid, "linux.uidMappings")?;
            idmap::check_form(&gid, "linux.gidMappings")?;
            idmap::check_sentry_id(&uid, &gid)?;
            UserNamespace::New { uid, gid }
        }
        (Ns::New, _) => {
            return Err(refused(
                "a new user namespace needs linux.uidMappings and gidMappings",
            ));
        }
        (Ns::Path(path), maps) => {
            if let Some((uid, gid)) = &maps {
                idmap::check_form(uid, "linux.uidMappings")?;
                idmap::check_form(gid, "linux.gidMappings")?;
                idmap::check_sentry_id(uid, gid)?;
            }
            UserNamespace::Join { path, expect: maps }
        }
    };
    Ok(Namespaces {
        network: get("network"),
        ipc,
        uts,
        user,
    })
}

impl SpecView {
    /// The real mounts with a mapping of IDs of their own, the container's excluded.
    pub fn mapped_binds(&self) -> impl Iterator<Item = &MountPlan> {
        self.mounts.iter().filter(|m| {
            matches!(
                &m.kind,
                MountKind::Bind {
                    mapping: Mapping::Own { .. },
                    ..
                }
            )
        })
    }
}

#[cfg(test)]
#[path = "spec.test.rs"]
mod tests;
