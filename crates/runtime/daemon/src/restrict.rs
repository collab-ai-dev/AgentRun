//! What the network process, an egress worker and the remote process give up once they have read
//! their configuration: each holds itself to a Landlock ruleset while it has one thread, so every
//! thread it starts later is held too. What no rule grants is denied, whatever the process's
//! account and capabilities would allow.
//!
//! A rule names the directory of a file that is read again (keys, certificates, the node file),
//! never the file: a rotation replaces the file, and a rule holds the file that was there. A
//! secret of another process that lies beneath such a directory, and that the process's unit does
//! not hide, stays in reach: under `on` the start is refused and names it, under `auto` the log
//! does.
//!
//! A ruleset stays for the life of the process and passes to the programs it starts. The candidate
//! of a hot upgrade is held by its predecessor's and adds its own, so it reaches no path or port
//! that the predecessor could not; a node file that names another needs a restart.

use std::path::{Path, PathBuf};

use agentrun_node_config::{Choice, Credentials, NodeConfiguration, Origin};
use agentrun_vmm_driver::jail::ruleset::{
    PathRule, PortRule, RulesetPlan, access, handled_fs, net, scope, scoped,
};

use crate::error::{DaemonError, Result};

/// To read files and list directories.
const READ: u64 = access::READ_FILE | access::READ_DIR;
/// To run programs, and read what they are made of.
const RUN: u64 = READ | access::EXECUTE;
/// To keep files: every right but running a program, making a device node and a device's `ioctl`s.
const KEEP: u64 = READ
    | access::WRITE_FILE
    | access::TRUNCATE
    | access::REMOVE_FILE
    | access::REMOVE_DIR
    | access::MAKE_DIR
    | access::MAKE_REG
    | access::MAKE_SOCK
    | access::MAKE_FIFO
    | access::MAKE_SYM
    | access::REFER;
/// To use devices.
const DEVICES: u64 = READ | access::WRITE_FILE | access::IOCTL_DEV;

/// The libraries a program is loaded with.
const LIBRARIES: [&str; 5] = [
    "/lib",
    "/lib64",
    "/usr/lib",
    "/usr/lib64",
    "/etc/ld.so.cache",
];
/// What the allocator and the runtime read of the host.
const HOST: [&str; 4] = [
    "/proc",
    "/sys/fs/cgroup",
    "/sys/devices/system",
    "/sys/kernel/mm",
];
/// What a client of the network reads: how names are resolved and whom it trusts.
const RESOLVER: [&str; 9] = [
    "/etc/resolv.conf",
    "/run/systemd/resolve",
    "/etc/hosts",
    "/etc/nsswitch.conf",
    "/etc/gai.conf",
    "/etc/ssl",
    "/etc/pki",
    "/usr/share/ca-certificates",
    "/usr/local/share/ca-certificates",
];
/// The variables that name another trust store: a file, and directories parted by colons.
const TRUST: [&str; 2] = ["SSL_CERT_FILE", "SSL_CERT_DIR"];

/// What holds a process from now on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restriction {
    /// A ruleset of this Landlock ABI.
    Held {
        /// The ABI.
        abi: u32,
    },
    /// None, and why: its unit and its account are all that holds it.
    Free {
        /// Why.
        why: String,
    },
}

/// What a ruleset grants, and what of other processes stays in reach under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grants {
    /// The ruleset.
    pub plan: RulesetPlan,
    /// The secrets of other processes beneath a directory it grants.
    pub in_reach: Vec<PathBuf>,
}

/// Holds this process to what `grants` answers for the host's Landlock ABI, as `choice` asks:
/// `on` refuses to start without a ruleset, or with a secret of another process in reach.
pub fn restrict(
    process: &'static str,
    choice: Choice,
    grants: impl FnOnce(u32) -> std::result::Result<Grants, String>,
) -> Result<Restriction> {
    let held = match choice {
        Choice::Off => Err("node.landlock is \"off\"".to_owned()),
        Choice::Auto | Choice::On => hold(choice, grants),
    };
    match held {
        Ok((abi, in_reach)) => {
            for secret in &in_reach {
                tracing::warn!(
                    process,
                    secret = %secret.display(),
                    "a secret of another process stays in reach of the ruleset: it lies beneath a \
                     directory whose files this process reads"
                );
            }
            tracing::info!(process, abi, "a Landlock ruleset holds the process");
            Ok(Restriction::Held { abi })
        }
        Err(why) if choice == Choice::On => Err(DaemonError::refused(format!(
            "node.landlock is \"on\", and no Landlock ruleset can hold the {process}: {why}"
        ))),
        Err(why) => {
            tracing::warn!(
                process,
                why,
                "no Landlock ruleset holds the process: its unit and its account do"
            );
            Ok(Restriction::Free { why })
        }
    }
}

#[cfg(target_os = "linux")]
fn hold(
    choice: Choice,
    grants: impl FnOnce(u32) -> std::result::Result<Grants, String>,
) -> std::result::Result<(u32, Vec<PathBuf>), String> {
    use agentrun_vmm_driver::jail::{ruleset::negotiate, spawn};
    let abi = spawn::landlock_abi().map_err(|error| format!("the kernel has none: {error}"))?;
    let abi = negotiate(abi).map_err(|error| error.to_string())?;
    let Grants { plan, in_reach } = grants(abi)?;
    if choice == Choice::On && !in_reach.is_empty() {
        let secrets: Vec<_> = in_reach
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        return Err(format!(
            "{} lies beneath a directory whose files it reads: keep the two apart",
            secrets.join(", ")
        ));
    }
    let threads = std::fs::read_dir("/proc/self/task")
        .map_err(|error| format!("/proc/self/task: {error}"))?
        .count();
    if threads != 1 {
        return Err(format!("it has {threads} threads already"));
    }
    match spawn::restrict_self(&plan) {
        Ok(()) => Ok((abi, in_reach)),
        // The candidate of a hot upgrade is held by the ruleset of each process before it: the
        // kernel stacks no more.
        Err(error)
            if error.raw_os_error() == Some(rustix::io::Errno::TOOBIG.raw_os_error())
                && agentrun_owner_ingress::upgrade::is_candidate() =>
        {
            Ok((abi, in_reach))
        }
        Err(error) => Err(format!("the kernel refuses the ruleset: {error}")),
    }
}

// Landlock is Linux's alone; a node on another system is a development node.
#[cfg(not(target_os = "linux"))]
fn hold(
    _choice: Choice,
    _grants: impl FnOnce(u32) -> std::result::Result<Grants, String>,
) -> std::result::Result<(u32, Vec<PathBuf>), String> {
    Err("this system has no Landlock".to_owned())
}

/// The rules of one process as they gather.
struct Rules {
    abi: u32,
    rules: Vec<PathRule>,
}

impl Rules {
    /// The rules every process has: what its runtime reads of the host, and the null device.
    fn new(abi: u32) -> Self {
        let mut rules = Rules {
            abi,
            rules: Vec::new(),
        };
        rules.grant(HOST, READ);
        rules.grant(["/dev/null", "/dev/urandom"], DEVICES);
        rules
    }

    /// Grants `rights` beneath each path. A path that is not there grants nothing.
    fn grant<P: AsRef<Path>>(&mut self, paths: impl IntoIterator<Item = P>, rights: u64) {
        for path in paths {
            let path = path.as_ref();
            let Ok(found) = std::fs::metadata(path) else {
                continue;
            };
            let kind = if found.is_dir() {
                u64::MAX
            } else {
                access::FILE
            };
            self.rules.push(PathRule {
                path: path.to_path_buf(),
                access: rights & kind & handled_fs(self.abi),
                directory: found.is_dir(),
            });
        }
    }

    /// Grants the directory of each file: what replaces the file lies there.
    fn grant_beside<'a>(&mut self, files: impl IntoIterator<Item = &'a Path>) {
        for file in files {
            self.grant([directory_of(file)], READ);
        }
    }

    /// The ruleset: with `binds`, the process listens on these TCP ports and dials none.
    fn grants(self, binds: Option<&[u16]>, secrets: &[PathBuf]) -> Grants {
        let plan = RulesetPlan {
            abi: self.abi,
            handled_fs: handled_fs(self.abi),
            handled_net: binds.map_or(0, |_| net::BIND_TCP | net::CONNECT_TCP),
            scoped: scoped(self.abi) & !unscoped(),
            rules: self.rules,
            ports: binds
                .unwrap_or_default()
                .iter()
                .map(|port| PortRule {
                    port: *port,
                    access: net::BIND_TCP,
                })
                .collect(),
        };
        let in_reach = secrets
            .iter()
            .filter(|secret| legible(secret))
            .filter(|secret| {
                let real = std::fs::canonicalize(secret).unwrap_or_else(|_| secret.to_path_buf());
                plan.rules.iter().any(|rule| {
                    rule.access & access::READ_FILE != 0
                        && std::fs::canonicalize(&rule.path).is_ok_and(|dir| real.starts_with(dir))
                })
            })
            .cloned()
            .collect();
        Grants { plan, in_reach }
    }
}

/// The scopes a process cannot take: a service manager that listens on an abstract socket is
/// outside the ruleset's scope and would hear nothing.
fn unscoped() -> u64 {
    match std::env::var_os("NOTIFY_SOCKET") {
        Some(socket) if socket.as_encoded_bytes().starts_with(b"@") => scope::ABSTRACT_UNIX_SOCKET,
        _ => 0,
    }
}

fn directory_of(file: &Path) -> PathBuf {
    match file.parent() {
        Some(dir) if dir != Path::new("") => dir.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// Whether this process reads something at `secret` today. What a unit hides is there, and empty.
fn legible(secret: &Path) -> bool {
    match std::fs::metadata(secret) {
        Ok(found) if found.is_dir() => {
            std::fs::read_dir(secret).is_ok_and(|mut entries| entries.next().is_some())
        }
        Ok(found) => found.len() > 0 && std::fs::File::open(secret).is_ok(),
        Err(_) => false,
    }
}

/// The secrets of the node's control process and of its remote process, which the network unit
/// hides.
pub(crate) fn secrets(configuration: &NodeConfiguration) -> Vec<PathBuf> {
    let (node, auth) = (&configuration.node, &configuration.auth);
    let named = [
        node.node_token_file.as_ref(),
        auth.admin_token_file.as_ref(),
        auth.control_token_file.as_ref(),
        auth.ticket_seed_file.as_ref(),
        configuration.mounts.credentials_dir.as_ref(),
        configuration.remote_block.range_identity_path.as_ref(),
        configuration.remote.metrics_token_file.as_ref(),
        configuration.tls.as_ref().map(|tls| &tls.key_file),
        credentials_file(configuration),
    ];
    named
        .into_iter()
        .flatten()
        .chain(
            auth.tenants
                .iter()
                .filter_map(|tenant| tenant.token_file.as_ref()),
        )
        .cloned()
        .collect()
}

fn credentials(configuration: &NodeConfiguration) -> Option<&Credentials> {
    match configuration.artifact_storage.origin.as_ref()? {
        Origin::S3(origin) => Some(&origin.credentials),
        Origin::Filesystem { .. } => None,
    }
}

fn credentials_file(configuration: &NodeConfiguration) -> Option<&PathBuf> {
    match credentials(configuration)? {
        Credentials::File { path } => Some(path),
        Credentials::Static { .. } | Credentials::Environment {} | Credentials::Process { .. } => {
            None
        }
    }
}

/// The network process: it reads its keys, its certificates and the node file again, and the
/// desktops' framebuffers beneath the run directory; it keeps its socket's directory; it runs its
/// own program, for a hot upgrade; it listens on its data and metrics ports, and dials guests over
/// their sockets alone.
pub fn network(
    abi: u32,
    configuration: &NodeConfiguration,
    node_file: Option<&Path>,
    settings: &crate::net::NetSettings,
    executable: &Path,
) -> Grants {
    let ingress = &configuration.network.ingress;
    let mut rules = Rules::new(abi);
    rules.grant(LIBRARIES, RUN);
    rules.grant([directory_of(executable)], RUN);
    rules.grant_beside(node_file);
    rules.grant_beside([ingress.forwarded_metadata_key_file.as_path()]);
    rules.grant_beside(
        configuration
            .auth
            .ticket_keys
            .iter()
            .map(|key| key.public_key_file.as_path()),
    );
    if let Some(tls) = &settings.identity {
        rules.grant_beside([&*tls.certificate, &*tls.key, &*tls.ca]);
    }
    rules.grant_beside(settings.metrics_access.token_file.as_deref());
    rules.grant([&configuration.node.run_dir], READ);
    rules.grant([directory_of(&settings.channel)], KEEP);
    rules.grants(
        Some(&[settings.data.port(), settings.metrics.port()]),
        &secrets(configuration),
    )
}

/// An egress worker: it keeps its own directory and the audit file's. It read its settings and the
/// address denials before; the policies and the flows come from the control process.
pub fn egress(abi: u32, socket: &Path, audit_file: Option<&Path>) -> Grants {
    let mut rules = Rules::new(abi);
    rules.grant([directory_of(socket)], KEEP);
    rules.grant(audit_file.map(directory_of), KEEP);
    rules.grants(None, &[])
}

/// The remote process: it keeps the node's directories and the origin's, where that is one of this
/// host; it reads its credentials, its certificates and what a client of the network reads; it
/// opens devices. Refused, saying why, where it does what no ruleset allows.
pub fn remote(
    abi: u32,
    configuration: &NodeConfiguration,
    settings: &agentrun_remote::settings::ProcessSettings,
) -> std::result::Result<Grants, String> {
    if matches!(
        credentials(configuration),
        Some(Credentials::Process { .. })
    ) {
        return Err("the origin's credentials come from a program of the host".to_owned());
    }
    let node = &configuration.node;
    let mut rules = Rules::new(abi);
    rules.grant(["/dev"], DEVICES);
    rules.grant(["/sys"], READ | access::WRITE_FILE);
    rules.grant(LIBRARIES, READ);
    rules.grant(RESOLVER, READ);
    for named in TRUST.into_iter().filter_map(std::env::var_os) {
        rules.grant(std::env::split_paths(&named), READ);
    }
    let mut kept = vec![
        node.system_dir.clone(),
        node.run_dir.clone(),
        crate::remote::sparse_cache_dir(configuration),
        configuration.pool.ublk.mark_directory.clone(),
        directory_of(&settings.unit.lock_path()),
        directory_of(&settings.unit.socket()),
    ];
    kept.extend(node.data_dirs());
    kept.extend(crate::remote::hydration_dirs(configuration, settings));
    kept.extend(configuration.artifact_storage.root.clone());
    if let Some(Origin::Filesystem { root, .. }) = &configuration.artifact_storage.origin {
        kept.push(root.clone());
    }
    for dir in &kept {
        // A rule holds what is there now: a directory made later would be out of reach.
        if let Err(error) = std::fs::create_dir_all(dir) {
            tracing::warn!(dir = %dir.display(), %error, "a directory of the process is not made");
        }
    }
    rules.grant(kept, KEEP);
    // The objects of the templates that the node file declares lie beside their manifests.
    rules.grant(configuration.template.object_dirs(), READ);
    let tls = configuration.tls.iter();
    rules.grant_beside(
        tls.flat_map(|tls| [&tls.cert_file, &tls.key_file, &tls.ca_file])
            .chain(&node.node_token_file)
            .chain(&configuration.remote_block.range_identity_path)
            .chain(&configuration.remote.metrics_token_file)
            .chain(credentials_file(configuration))
            .map(PathBuf::as_path),
    );
    Ok(rules.grants(None, &[]))
}

#[cfg(test)]
#[path = "restrict.test.rs"]
mod tests;
