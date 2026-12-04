// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// GuestDiagnosticMemory : The guest's memory, as its /proc/meminfo reads it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestDiagnosticMemory {
    #[serde(rename = "total_bytes")]
    pub total_bytes: u64,
    #[serde(rename = "free_bytes")]
    pub free_bytes: u64,
    #[serde(rename = "available_bytes")]
    pub available_bytes: u64,
    #[serde(rename = "buffers_bytes")]
    pub buffers_bytes: u64,
    #[serde(rename = "cached_bytes")]
    pub cached_bytes: u64,
    #[serde(rename = "shmem_bytes")]
    pub shmem_bytes: u64,
    #[serde(rename = "dirty_bytes")]
    pub dirty_bytes: u64,
    #[serde(rename = "writeback_bytes")]
    pub writeback_bytes: u64,
    #[serde(rename = "anon_bytes")]
    pub anon_bytes: u64,
    #[serde(rename = "mapped_bytes")]
    pub mapped_bytes: u64,
    #[serde(rename = "slab_bytes")]
    pub slab_bytes: u64,
    #[serde(rename = "slab_reclaimable_bytes")]
    pub slab_reclaimable_bytes: u64,
    #[serde(rename = "page_tables_bytes")]
    pub page_tables_bytes: u64,
}

impl GuestDiagnosticMemory {
    /// The guest's memory, as its /proc/meminfo reads it.
    pub fn new(
        total_bytes: u64,
        free_bytes: u64,
        available_bytes: u64,
        buffers_bytes: u64,
        cached_bytes: u64,
        shmem_bytes: u64,
        dirty_bytes: u64,
        writeback_bytes: u64,
        anon_bytes: u64,
        mapped_bytes: u64,
        slab_bytes: u64,
        slab_reclaimable_bytes: u64,
        page_tables_bytes: u64,
    ) -> GuestDiagnosticMemory {
        GuestDiagnosticMemory {
            total_bytes,
            free_bytes,
            available_bytes,
            buffers_bytes,
            cached_bytes,
            shmem_bytes,
            dirty_bytes,
            writeback_bytes,
            anon_bytes,
            mapped_bytes,
            slab_bytes,
            slab_reclaimable_bytes,
            page_tables_bytes,
        }
    }
}
