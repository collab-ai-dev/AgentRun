// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The changes this build carries on upstream, each named by one string of
//! the binary's feature list (`cloud-hypervisor --version -v`), so that a
//! manager can refuse a binary that lacks one without reading its version.

/// One string for each carried change, in the order the changes were added.
const FEATURES: &[&str] = &[
    // The VMM thread's seccomp filter refuses `SIOCSIFHWADDR`.
    "tap_mac_refused",
    // `vmm.create-vm-ahead` makes the hypervisor VM before its guest.
    "vm_ahead",
    // `vmm.threads-ahead` starts the threads every guest has, filtered.
    "threads_ahead",
    // `vm.vcpu-cgroup`: each vCPU thread moves itself into a lent cgroup.
    "vcpu_cgroup",
    // A restore may give the hypervisor its interrupt routes once.
    "restore_irq_routes_at_once",
    // A restore may keep the guest's clock at its saved value.
    "restore_clock_continues",
    // A restore may take each NIC's TAP queue as its owner set it up.
    "restore_owned_net_queues",
    // A restore may name its memory file's data runs; it maps the file in pieces.
    "restore_memory_runs",
    // `vm.memory-read-advice`: random or normal read-ahead of guest memory.
    "memory_read_advice",
    // A restore maps memory layers over its base; a capture writes into a layer.
    "memory_layers",
    // `vm.written-pages {"source": "dirty_log"}`; a restore may lend its pagemap.
    "written_pages_from_dirty_log",
    // A cold private guest captures over a zero baseline (`memory_zero_base`).
    "cold_memory_layers",
    // A restore may map a memory device chained from afar (`memory_chained`).
    "mapped_memory_chain",
    // A capture writes guest memory direct, at most 16 MiB a write.
    "direct_memory_snapshot",
    // A snapshot saves a virtio-mem region whole; copy-on-write restores take it.
    "virtio_mem_whole_region",
    // `vm.memory-round`: take a set of written pages, give one back.
    "memory_rounds",
    // A cold guest's first round lends its pagemap (`memory_zero_base`).
    "cold_memory_rounds",
    // `NetConfig.tx_rate_limit_only` limits only what a guest sends.
    "net_tx_rate_limit",
    // `vm.rate-limit` sets a running disk's or NIC's limit anew.
    "rate_limit_update",
    // `vm.local-cow-update` seals a drive's writer or moves it to a child.
    #[cfg(feature = "local-cow")]
    "local_cow_update",
    // A guest's BAR move is served from whichever window holds the range.
    "pci_bar_window_move",
    // A restored BAR the guest moved into the 32-bit window is allocated there.
    "pci_bar_window_restore",
    // A bochs-display compatible framebuffer that the host reads from a file.
    "display_framebuffer",
    // Virtio-input tablets and mice fed from host datagram sockets.
    "virtio_input",
    // A capture into a new image leaves zero pages holes (`memory_skip_zero`).
    "memory_skip_zero",
    // `vm.local-cow-update` may say how long it waits for the drive's requests.
    #[cfg(feature = "local-cow")]
    "local_cow_settle_bound",
    // A drive may offer its guest no flush (`no_guest_flush`).
    "no_guest_flush",
    // A virtio queue enabled before `FEATURES_OK` is enabled.
    "virtio_early_queue_enable",
    // The vsock device's configuration is read at any width.
    "vsock_config_any_width",
    // A vsock receive buffer may be a chain of descriptors.
    "vsock_rx_chained_buffers",
    // `vm.pause-settled`: the drives end their requests before the vCPUs stop.
    #[cfg(feature = "local-cow")]
    "pause_settled",
];

/// The feature strings of the carried changes.
pub(crate) fn features() -> impl Iterator<Item = String> {
    FEATURES.iter().map(|feature| (*feature).to_string())
}

#[cfg(test)]
mod tests {
    use super::FEATURES;

    #[test]
    fn every_feature_is_listed_once() {
        for (i, feature) in FEATURES.iter().enumerate() {
            assert!(!FEATURES[..i].contains(feature), "{feature} listed twice");
            assert!(
                feature
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "{feature} is not a lower-case identifier"
            );
        }
    }

    #[test]
    fn the_binary_lists_the_carried_features() {
        let listed = crate::feature_list();
        for feature in FEATURES {
            assert!(listed.iter().any(|f| f == feature), "{feature} missing");
        }
    }
}
