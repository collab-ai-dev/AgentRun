// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A hypervisor VM made ahead of its guest.
//!
//! `PUT vmm.create-vm-ahead {"nested": bool, "smt": bool}` has a VMM with no
//! VM create its hypervisor VM through the normal path and keep it. The next
//! boot or restore whose VM has equal properties takes it; one with other
//! properties creates its own, and the kept VM is closed. Creating a VM
//! allocates per-CPU memory under a host-wide mutex and registers an MMU
//! notifier that takes every lock of the process's mappings, so a VMM made
//! ahead of its request does that work off the request's path, before any
//! guest memory is mapped.

use std::fs::File;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::anyhow;
use hypervisor::HypervisorVmConfig;
use log::info;
use serde::Deserialize;

use super::Vm;
use crate::api::http::carried::{Accepted, Refused, descriptors, json_body};
use crate::{VmOwnership, Vmm};

/// The properties a kept VM was made with.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Properties {
    pub(crate) nested: bool,
    pub(crate) smt: bool,
}

impl Properties {
    fn of(config: &HypervisorVmConfig) -> Option<Self> {
        #[cfg(feature = "sev_snp")]
        if config.sev_snp_enabled {
            return None;
        }
        Some(Properties {
            nested: config.nested,
            smt: config.smt_enabled,
        })
    }

    #[allow(clippy::needless_update, reason = "other builds have more fields")]
    fn config(self) -> HypervisorVmConfig {
        HypervisorVmConfig {
            nested: self.nested,
            smt_enabled: self.smt,
            ..Default::default()
        }
    }
}

struct Kept {
    properties: Properties,
    vm: Arc<dyn hypervisor::Vm>,
}

/// The one VM a VMM keeps. A VMM serves one VM, so one slot serves the
/// process.
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn kept() -> MutexGuard<'static, Option<Kept>> {
    KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Takes the kept VM for a VM of `config`'s properties. A kept VM of other
/// properties is closed: the caller creates its own.
pub(super) fn take(config: &HypervisorVmConfig) -> Option<Arc<dyn hypervisor::Vm>> {
    let kept = kept().take()?;
    if Properties::of(config) == Some(kept.properties) {
        info!("Taking the VM made ahead");
        Some(kept.vm)
    } else {
        info!("Closing the VM made ahead: the VM asks other properties");
        None
    }
}

/// Makes and keeps a VM of these properties, through the normal path. A VM
/// already kept with the same properties stays; one of others is closed
/// first.
pub(crate) fn create(
    hypervisor: &dyn hypervisor::Hypervisor,
    properties: Properties,
) -> anyhow::Result<()> {
    {
        let mut slot = kept();
        if slot.as_ref().is_some_and(|k| k.properties == properties) {
            return Ok(());
        }
        // The old VM closes before the new one exists.
        *slot = None;
    }
    // With the slot empty, this is the path a boot takes.
    let vm = Vm::create_hypervisor_vm(hypervisor, properties.config())
        .map_err(|e| anyhow!("Error creating the VM ahead: {e:?}"))?;
    *kept() = Some(Kept { properties, vm });
    Ok(())
}

/// Whether a VM is kept, for tests and logs.
#[cfg(test)]
pub(crate) fn is_kept() -> bool {
    kept().is_some()
}

/// `vmm.create-vm-ahead`: both properties required, unknown fields and any
/// descriptor refused.
pub(crate) fn accept(body: Option<&[u8]>, files: Vec<File>) -> Result<Accepted, Refused> {
    descriptors(files, 0)?;
    let properties: Properties = json_body(body)?;
    Ok(Accepted::OnVmm(Box::new(move |vmm: &mut Vmm| {
        if !matches!(vmm.vm, VmOwnership::None) {
            return Err(anyhow!("the VMM has a VM"));
        }
        create(vmm.hypervisor.as_ref(), properties)?;
        Ok(None)
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_properties_are_required_and_nothing_else() {
        let ok: Properties = json_body(Some(br#"{"nested": false, "smt": true}"#)).unwrap();
        assert_eq!(
            ok,
            Properties {
                nested: false,
                smt: true
            }
        );
        json_body::<Properties>(Some(br#"{"nested": false}"#)).unwrap_err();
        json_body::<Properties>(Some(br#"{"nested": false, "smt": false, "x": 1}"#)).unwrap_err();
        json_body::<Properties>(None).unwrap_err();
    }

    #[test]
    fn a_descriptor_is_refused() {
        let file = File::open("/dev/null").unwrap();
        accept(Some(br#"{"nested": false, "smt": false}"#), vec![file])
            .err()
            .unwrap();
    }

    #[test]
    fn properties_follow_the_vm_config() {
        let config = HypervisorVmConfig {
            nested: true,
            ..Default::default()
        };
        assert_eq!(
            Properties::of(&config),
            Some(Properties {
                nested: true,
                smt: false
            })
        );
    }

    #[cfg(feature = "kvm")]
    #[test]
    fn a_vm_of_equal_properties_is_taken_once() {
        let Ok(hypervisor) = hypervisor::new() else {
            eprintln!("skipped: no hypervisor here");
            return;
        };
        let properties = Properties {
            nested: false,
            smt: false,
        };
        if create(hypervisor.as_ref(), properties).is_err() {
            eprintln!("skipped: no VM can be created here");
            return;
        }
        assert!(is_kept());
        let other = Properties {
            nested: false,
            smt: true,
        };
        assert!(take(&other.config()).is_none());
        assert!(!is_kept(), "a VM of other properties closes the kept one");
        create(hypervisor.as_ref(), properties).unwrap();
        assert!(take(&properties.config()).is_some());
        assert!(take(&properties.config()).is_none());
    }
}
