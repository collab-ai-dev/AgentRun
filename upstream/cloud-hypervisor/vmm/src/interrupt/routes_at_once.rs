// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A restore gives the hypervisor its VM's interrupt routes once.
//!
//! Each change of a VM's MSI routes replaces KVM's whole routing table, and
//! the kernel frees the old table after an SRCU grace period it does not
//! hurry: a restore that rebuilds its devices changes the routes about twenty
//! times. With `irq_routes_at_once`, a route change during the restore
//! updates the VM's one route table without telling KVM; once the restore
//! built its devices, the VMM gives KVM the unmasked routes in one call,
//! before any vCPU runs. KVM refusing the table fails the restore.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

use hypervisor::IrqRoutingEntry;

use super::RoutingEntry;
use crate::restore_options;

type Table = Arc<Mutex<HashMap<u32, RoutingEntry>>>;

/// The VM and its route table, from the first change the restore kept.
static KEPT: Mutex<Option<(Arc<dyn hypervisor::Vm>, Table)>> = Mutex::new(None);

fn kept() -> MutexGuard<'static, Option<(Arc<dyn hypervisor::Vm>, Table)>> {
    KEPT.lock().unwrap_or_else(|p| p.into_inner())
}

/// Called before a route change reaches the hypervisor: during a restore
/// with the option, the change stays in the table and the call is skipped.
pub(super) fn defer(vm: &Arc<dyn hypervisor::Vm>, table: &Table) -> bool {
    if !restore_options::routes_at_once() {
        return false;
    }
    let mut kept = kept();
    if kept.is_none() {
        *kept = Some((Arc::clone(vm), Arc::clone(table)));
    }
    true
}

/// The entries KVM takes: every unmasked route.
pub(super) fn unmasked(routes: &HashMap<u32, RoutingEntry>) -> Vec<IrqRoutingEntry> {
    routes
        .values()
        .filter(|entry| !entry.masked)
        .map(|entry| entry.route)
        .collect()
}

/// Gives the hypervisor the routes the restore kept, in one call.
pub(crate) fn give_routes() -> anyhow::Result<()> {
    let Some((vm, table)) = kept().take() else {
        return Ok(());
    };
    let entries = unmasked(&table.lock().unwrap_or_else(|p| p.into_inner()));
    vm.set_gsi_routing(&entries)
        .map_err(|e| io::Error::other(format!("Failed setting GSI routing: {e}")))?;
    Ok(())
}
