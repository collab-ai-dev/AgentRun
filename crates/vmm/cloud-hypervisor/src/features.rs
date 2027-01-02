//! Qualification of a Cloud Hypervisor binary by its feature list.
//!
//! Each change AgentRun carries adds a string to the binary's feature list, which
//! `cloud-hypervisor --version -v` prints as `Enabled features: [...]`. The node refuses a binary
//! that lacks a required feature, and a macOS node one that lacks a desktop feature. The node
//! never infers a capability from the version string: the release line only names the restore
//! format.

use std::path::Path;
use std::process::Command;

use agentrun_error::Disposition;
use agentrun_vmm_driver::{DriverError, Result};

/// The release line the node accepts.
pub const RELEASE_LINE: u64 = 55;

/// The build features every node binary has (the local COW engine among them).
pub const BUILD_FEATURES: [&str; 3] = ["io_uring", "kvm", "local-cow"];

/// The features of the changes every node needs.
pub const REQUIRED_FEATURES: [&str; 24] = [
    "mapped_memory_chain",
    "direct_memory_snapshot",
    "memory_layers",
    "written_pages_from_dirty_log",
    "cold_memory_layers",
    "net_tx_rate_limit",
    "vcpu_cgroup",
    "virtio_mem_whole_region",
    "rate_limit_update",
    "tap_mac_refused",
    "memory_read_advice",
    "restore_memory_runs",
    "restore_owned_net_queues",
    "restore_clock_continues",
    "vm_ahead",
    "threads_ahead",
    "restore_irq_routes_at_once",
    "memory_rounds",
    "cold_memory_rounds",
    "local_cow_update",
    "memory_skip_zero",
    "local_cow_settle_bound",
    "no_guest_flush",
    "pause_settled",
];

/// The features a macOS guest needs of its devices. Without the last three the guest boots with no
/// disk or no agent, and says so only by a boot that never ends.
pub const DESKTOP_FEATURES: [&str; 7] = [
    "pci_bar_window_move",
    "pci_bar_window_restore",
    "display_framebuffer",
    "virtio_input",
    "virtio_early_queue_enable",
    "vsock_config_any_width",
    "vsock_rx_chained_buffers",
];

/// The features a node's host probe must find besides the build features: every required
/// feature, and the desktop ones where the node runs macOS guests.
pub fn probe_features(desktop: bool) -> Vec<String> {
    let mut out: Vec<String> = REQUIRED_FEATURES.iter().map(|f| f.to_string()).collect();
    if desktop {
        out.extend(DESKTOP_FEATURES.iter().map(|f| f.to_string()));
    }
    out
}

/// What a binary says of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryVersion {
    /// The release line: the major of its version.
    pub line: u64,
    /// The whole version text, for an operator only.
    pub build: String,
    /// The feature list.
    pub features: Vec<String>,
}

impl BinaryVersion {
    /// Parses `cloud-hypervisor --version -v`: a first line `cloud-hypervisor v<version>`, and a
    /// line `Enabled features: [...]`.
    pub fn parse(text: &str) -> Option<Self> {
        let build = text
            .lines()
            .find_map(|line| {
                let line = line.trim();
                let rest = line.strip_prefix("cloud-hypervisor")?.trim();
                Some(rest.strip_prefix('v').unwrap_or(rest).to_string())
            })
            .filter(|build| !build.is_empty())?;
        let major = build
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .filter(|digits| !digits.is_empty())?;
        let line = major.parse().ok()?;
        let features = text
            .lines()
            .find_map(|line| line.trim().strip_prefix("Enabled features:"))
            .map(|list| {
                list.trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .split(',')
                    .map(|item| item.trim().trim_matches('"').trim().to_string())
                    .filter(|item| !item.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Some(BinaryVersion {
            line,
            build,
            features,
        })
    }

    /// Runs the binary with `--version -v` and parses what it prints.
    pub fn read(binary: &Path) -> Result<Self> {
        let output = Command::new(binary)
            .args(["--version", "-v"])
            .env_clear()
            .output()
            .map_err(|error| {
                DriverError::io(
                    "the Cloud Hypervisor binary",
                    Disposition::NotApplied,
                    error,
                )
            })?;
        let text = String::from_utf8_lossy(&output.stdout);
        BinaryVersion::parse(&text).ok_or_else(|| {
            DriverError::unsupported(
                "the Cloud Hypervisor binary",
                format!(
                    "{} prints no version: {:?}",
                    binary.display(),
                    text.lines().next().unwrap_or_default()
                ),
            )
        })
    }

    /// The features of `wanted` the binary lacks.
    pub fn missing<'a>(&self, wanted: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
        wanted
            .into_iter()
            .filter(|wanted| !self.features.iter().any(|feature| feature == wanted))
            .collect()
    }

    /// Refuses a binary of another release line, or one that lacks a build feature, a required
    /// feature, or (on a node with desktop guests) a desktop feature.
    pub fn check(&self, desktop: bool) -> Result<()> {
        if self.line != RELEASE_LINE {
            return Err(DriverError::unsupported(
                "the Cloud Hypervisor binary",
                format!(
                    "cloud-hypervisor v{}, not release line {RELEASE_LINE}",
                    self.build
                ),
            ));
        }
        let mut wanted: Vec<&str> = BUILD_FEATURES.to_vec();
        wanted.extend(REQUIRED_FEATURES);
        if desktop {
            wanted.extend(DESKTOP_FEATURES);
        }
        let missing = self.missing(wanted);
        if missing.is_empty() {
            Ok(())
        } else {
            Err(DriverError::unsupported(
                "the Cloud Hypervisor binary",
                format!(
                    "cloud-hypervisor v{} lacks the features {}",
                    self.build,
                    missing.join(", ")
                ),
            ))
        }
    }

    /// Whether the binary has the desktop features.
    pub fn desktop(&self) -> bool {
        self.missing(DESKTOP_FEATURES).is_empty()
    }
}

#[cfg(test)]
#[path = "features.test.rs"]
mod tests;
