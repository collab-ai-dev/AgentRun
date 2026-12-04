// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A snapshot saves each virtio-mem region whole.
//!
//! Upstream saves only the blocks a virtio-mem region has plugged, so a page's
//! offset in the memory file moves with what the guest plugged, and memory
//! layers over a base need each page at one offset for the guest's life. A
//! snapshot saves each virtio-mem zone as one range, the whole region; a
//! restore maps it copy-on-write like any other range, so a copy-on-write
//! restore accepts virtio-mem hotplug. Migration keeps sending the plugged
//! blocks only.

use vm_memory::{Address, GuestMemoryRegion};
use vm_migration::protocol::{MemoryRange, MemoryRangeTable};

use super::{MemoryRangePolicy, VirtioMemZone};

/// The ranges of a virtio-mem region a table of `policy` saves.
pub(super) fn ranges(zone: &VirtioMemZone, policy: &MemoryRangePolicy) -> MemoryRangeTable {
    if !matches!(policy, MemoryRangePolicy::SkipPersisted) {
        return zone.plugged_ranges();
    }
    let region = zone.region();
    let mut table = MemoryRangeTable::default();
    table.push(MemoryRange {
        gpa: region.start_addr().raw_value(),
        length: region.len(),
    });
    table
}
