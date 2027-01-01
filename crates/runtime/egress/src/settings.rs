//! An egress worker's settings: the JSON the supervisor snapshots into a version beside the
//! retained executable, and the version's digest.
//!
//! A version is the executable, the settings and the address lists together: SHA-256 over
//! [`VERSION_DOMAIN`], the executable's own SHA-256 in hex, and then the settings JSON and each
//! list, each as its name's length and its length, two big-endian u64, its name and its bytes.
//! The settings name the version's copies of the lists by their file names, so a version's
//! digest does not depend on where it is kept.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_network_policy::Cidr;
use agentrun_node_config::{Choice, NetworkSettings};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snafu::{ResultExt, ensure};

use crate::error::{Result, SettingsJsonSnafu, SettingsSnafu};

/// An egress worker's settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkerSettings {
    /// Executions a group serves.
    pub max_executions: u32,
    /// Flows of the worker.
    pub max_flows: u32,
    /// Flows of one sandbox, TCP and UDP sessions together.
    pub max_flows_per_sandbox: u32,
    /// The bound of recognition, in milliseconds.
    pub inspect_timeout_ms: u64,
    /// The bound of an upstream connect, in milliseconds.
    pub connect_timeout_ms: u64,
    /// The bound of one DNS query across its servers, in milliseconds.
    pub dns_timeout_ms: u64,
    /// The resolver of a network that names no DNS servers.
    pub dns_resolver: SocketAddr,
    /// Whether the guests solicit a router (Android's on IPv6 alone): the worker then tells them
    /// an IPv6 `dns_resolver`.
    pub guests_solicit: bool,
    /// A UDP session's idle bound, in seconds.
    pub udp_idle_secs: u64,
    /// How long a closed UDP tuple cools before reuse, in seconds.
    pub udp_reuse_delay_secs: u64,
    /// The audit file; absent, the worker audits nothing.
    pub audit_file: Option<PathBuf>,
    /// The size past which the audit file rotates, in MiB.
    pub audit_rotate_mib: u64,
    /// Records queued for the audit writer.
    pub audit_queue_records: u32,
    /// The address-denial files: a path that is not absolute names a file beside the settings,
    /// as a version names its copies.
    pub deny_files: Vec<PathBuf>,
    /// The internal allow file, which opens parts of the private ranges, named likewise.
    pub internal_allow_file: Option<PathBuf>,
    /// The NAT64 prefixes the node names, beside the well-known one.
    pub nat64: Vec<Cidr>,
    /// The memory the unit bounds the worker to, in MiB.
    pub memory_max_mib: u64,
    /// Whether the worker holds itself to a Landlock ruleset (`node.landlock`).
    pub landlock: Choice,
}

impl Default for WorkerSettings {
    fn default() -> Self {
        WorkerSettings {
            max_executions: 50,
            max_flows: 12_800,
            max_flows_per_sandbox: 1_024,
            inspect_timeout_ms: 5_000,
            connect_timeout_ms: 10_000,
            dns_timeout_ms: 5_000,
            dns_resolver: SocketAddr::from(([1, 1, 1, 1], 53)),
            guests_solicit: false,
            udp_idle_secs: 60,
            udp_reuse_delay_secs: 120,
            audit_file: None,
            audit_rotate_mib: 64,
            audit_queue_records: 8_192,
            deny_files: Vec::new(),
            internal_allow_file: None,
            nat64: Vec::new(),
            memory_max_mib: 2_560,
            landlock: Choice::Off,
        }
    }
}

impl WorkerSettings {
    /// The settings the node file's network section gives a worker; the bounds the node file
    /// does not name keep their defaults.
    pub fn from_network(network: &NetworkSettings) -> Self {
        WorkerSettings {
            max_executions: network.native.workers.max_executions,
            max_flows: network.native.workers.max_flows,
            max_flows_per_sandbox: network.native.workers.max_flows_per_sandbox,
            dns_resolver: network.native.dns_resolver,
            audit_file: network.audit.file.clone(),
            audit_rotate_mib: network.audit.rotate_mib,
            audit_queue_records: network.audit.queue_records,
            deny_files: network.deny_always_file.iter().cloned().collect(),
            internal_allow_file: network.internal_allow_file.clone(),
            nat64: network.nat64.clone(),
            memory_max_mib: network.native.workers.memory_max_mib,
            ..WorkerSettings::default()
        }
    }

    /// The settings of a version's JSON, checked.
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        let settings: WorkerSettings = serde_json::from_slice(bytes).context(SettingsJsonSnafu)?;
        settings.check()?;
        Ok(settings)
    }

    /// The settings read from a file in `dir`: each list named beside it by its full path.
    pub fn in_dir(mut self, dir: &Path) -> Self {
        let lists = self.deny_files.iter_mut();
        for list in lists.chain(self.internal_allow_file.as_mut()) {
            *list = dir.join(&*list);
        }
        self
    }

    /// The settings as the JSON a version stores.
    pub fn to_json(&self) -> Result<Vec<u8>> {
        serde_json::to_vec_pretty(self).context(SettingsJsonSnafu)
    }

    /// Refuses a bound of zero, and a total of flows that leaves a sandbox no part.
    pub fn check(&self) -> Result<()> {
        for (key, value) in [
            ("max_executions", u64::from(self.max_executions)),
            ("max_flows", u64::from(self.max_flows)),
            (
                "max_flows_per_sandbox",
                u64::from(self.max_flows_per_sandbox),
            ),
            ("inspect_timeout_ms", self.inspect_timeout_ms),
            ("connect_timeout_ms", self.connect_timeout_ms),
            ("dns_timeout_ms", self.dns_timeout_ms),
            ("udp_idle_secs", self.udp_idle_secs),
            ("audit_rotate_mib", self.audit_rotate_mib),
            ("audit_queue_records", u64::from(self.audit_queue_records)),
            ("memory_max_mib", self.memory_max_mib),
        ] {
            ensure!(
                value > 0,
                SettingsSnafu {
                    reason: format!("{key} is at least 1"),
                }
            );
        }
        ensure!(
            u64::from(self.max_flows) >= 2 * u64::from(self.max_executions),
            SettingsSnafu {
                reason: "max_flows is at least twice max_executions".to_owned(),
            }
        );
        Ok(())
    }

    /// The recognition bound.
    pub fn inspect_timeout(&self) -> Duration {
        Duration::from_millis(self.inspect_timeout_ms)
    }

    /// The connect bound.
    pub fn connect_timeout(&self) -> Duration {
        Duration::from_millis(self.connect_timeout_ms)
    }

    /// The DNS bound.
    pub fn dns_timeout(&self) -> Duration {
        Duration::from_millis(self.dns_timeout_ms)
    }
}

/// What the digest of a version begins with.
pub const VERSION_DOMAIN: &[u8] = b"agentrun-egress-worker-version";

/// The digest of the version that runs the executable `binary` (its SHA-256 in hex) with
/// `files`: the settings JSON and each address list, by name. As 64 hex characters.
pub fn version_digest(binary: &str, files: &[(&str, &[u8])]) -> String {
    let mut hash = Sha256::new();
    hash.update(VERSION_DOMAIN);
    hash.update((binary.len() as u64).to_be_bytes());
    hash.update(binary.as_bytes());
    for (name, bytes) in files {
        hash.update((name.len() as u64).to_be_bytes());
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(name.as_bytes());
        hash.update(bytes);
    }
    hex::encode(hash.finalize())
}

#[cfg(test)]
#[path = "settings.test.rs"]
mod tests;
