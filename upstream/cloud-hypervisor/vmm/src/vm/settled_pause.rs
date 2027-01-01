// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! `PUT vm.pause-settled`: a pause of a running VM for which its drives make
//! ready while the guest still runs. `{"settle_ms": <ms>}`; no descriptor.
//!
//! `vm.pause` stops the vCPUs and then waits for the active requests of each
//! drive, up to 30 s: one that hangs in the host's disk holds the guest still
//! for that long. Here the drives take no new request first, and the active
//! ones of all have `settle_ms` to end. Where one is left the pause is refused,
//! the drives serve the guest again, and its vCPUs never stopped. `vm.resume`
//! runs the VM again, as after `vm.pause`.

use std::fs::File;
use std::time::Duration;

use anyhow::anyhow;
use serde::Deserialize;
use virtio_devices::block::{SETTLE_BOUND, serve_again, settle_drives};
use vm_migration::Pausable;

use super::VmState;
use crate::api::http::carried::{Accepted, Refused, descriptors, json_body};
use crate::{VmOwnership, Vmm};

/// The request's body.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    settle_ms: u64,
}

impl Body {
    /// How long the drives have: never longer than a pause waits for one.
    fn settle(&self) -> Duration {
        Duration::from_millis(self.settle_ms).min(SETTLE_BOUND)
    }
}

/// `vm.pause-settled`: the body checked on the HTTP thread, the pause made on
/// the VMM thread.
pub(crate) fn accept(body: Option<&[u8]>, files: Vec<File>) -> Result<Accepted, Refused> {
    descriptors(files, 0)?;
    let settle = json_body::<Body>(body)?.settle();
    Ok(Accepted::OnVmm(Box::new(move |vmm: &mut Vmm| {
        let VmOwnership::Owned(vm) = &mut vmm.vm else {
            return Err(anyhow!("the VMM has no VM it owns"));
        };
        // The drives of a paused VM are parked, and no refusal may wake them.
        let state = vm.get_state();
        if state != VmState::Running {
            return Err(anyhow!("the VM is {state:?} and not running"));
        }
        // The device manager is not held while the drives settle.
        let drives = vm
            .device_manager
            .lock()
            .map_err(|_| anyhow!("the device manager is poisoned"))?
            .block_devices();
        settle_drives(&drives, settle)?;
        if let Err(e) = vm.pause() {
            serve_again(&drives);
            return Err(anyhow::Error::new(e).context("the VM did not pause"));
        }
        Ok(None)
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(body: &str) -> Result<Duration, Refused> {
        json_body::<Body>(Some(body.as_bytes())).map(|body| body.settle())
    }

    #[test]
    fn the_wait_is_the_callers_up_to_that_of_a_pause() {
        let of = |body| settle(body).unwrap();
        assert_eq!(of(r#"{"settle_ms": 150}"#), Duration::from_millis(150));
        assert_eq!(of(r#"{"settle_ms": 0}"#), Duration::ZERO);
        assert_eq!(of(r#"{"settle_ms": 86400000}"#), SETTLE_BOUND);
    }

    #[test]
    fn a_body_without_a_wait_or_with_more_is_refused() {
        for body in [
            "{}",
            r#"{"settle_ms": -1}"#,
            r#"{"settle_ms": 150, "id": "d1"}"#,
            "not json",
        ] {
            assert!(settle(body).is_err(), "{body} was accepted");
        }
    }

    #[test]
    fn a_descriptor_is_refused() {
        let file = File::open("/dev/null").unwrap();
        let Err(_) = accept(Some(br#"{"settle_ms": 150}"#), vec![file]) else {
            panic!("a descriptor was taken");
        };
    }
}
