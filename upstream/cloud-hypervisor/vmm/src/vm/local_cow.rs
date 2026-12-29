// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! `PUT vm.local-cow-update`: an update of a drive the local COW engine
//! serves. `{"id": "<drive>", "seal": true}` seals the drive's writer where
//! it is; `{"id": "<drive>", "switch": true, "path": "<child>"}` moves the
//! drive to the child delta made over its writer, sealing the writer first
//! if it was written since its seal. Exactly one verb; no descriptor.
//! `"settle_ms"` says how long the update waits for the requests of a running
//! guest's drive before it is refused; without it, as long as a pause does.

use std::fs::File;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::anyhow;
use block::formats::local_cow::DriveChange;
use serde::Deserialize;
use virtio_devices::block::SETTLE_BOUND;

use crate::api::http::carried::{Accepted, Refused, descriptors, json_body};
use crate::{VmOwnership, Vmm};

/// The request's body.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    id: String,
    #[serde(default)]
    seal: bool,
    #[serde(default)]
    switch: bool,
    #[serde(default)]
    path: Option<PathBuf>,
    #[serde(default)]
    settle_ms: Option<u64>,
}

impl Body {
    /// How long the update waits for the drive's active requests: never longer
    /// than a pause of the VM does.
    fn settle(&self) -> Duration {
        self.settle_ms.map_or(SETTLE_BOUND, |ms| {
            Duration::from_millis(ms).min(SETTLE_BOUND)
        })
    }

    /// The drive and its change; anything but exactly one verb is refused.
    fn change(self) -> Result<(String, DriveChange), Refused> {
        let change = match (self.seal, self.switch, self.path) {
            (true, false, None) => DriveChange::Seal,
            (false, true, Some(path)) if !path.as_os_str().is_empty() => DriveChange::Switch(path),
            _ => {
                return Err(Refused::new(
                    "exactly one verb: {\"seal\": true}, or {\"switch\": true, \"path\": <child>}",
                ));
            }
        };
        if self.id.is_empty() {
            return Err(Refused::new("the request names no drive"));
        }
        Ok((self.id, change))
    }
}

/// `vm.local-cow-update`: the body checked on the HTTP thread, the update
/// served on the VMM thread.
pub(crate) fn accept(body: Option<&[u8]>, files: Vec<File>) -> Result<Accepted, Refused> {
    descriptors(files, 0)?;
    let body = json_body::<Body>(body)?;
    let settle = body.settle();
    let (id, change) = body.change()?;
    Ok(Accepted::OnVmm(Box::new(move |vmm: &mut Vmm| {
        let VmOwnership::Owned(vm) = &vmm.vm else {
            return Err(anyhow!("the VMM has no VM it owns"));
        };
        // The device manager is not held while the drive updates.
        let block = vm
            .device_manager
            .lock()
            .map_err(|_| anyhow!("the device manager is poisoned"))?
            .block_device(&id)
            .ok_or_else(|| anyhow!("the VM has no drive {id}"))?;
        block
            .lock()
            .map_err(|_| anyhow!("the drive {id} is poisoned"))?
            .local_cow_update(&change, settle)?;
        Ok(None)
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(body: &str) -> Result<(String, DriveChange), Refused> {
        json_body::<Body>(Some(body.as_bytes()))?.change()
    }

    #[test]
    fn a_seal_and_a_switch_parse() {
        let (id, change) = parse(r#"{"id": "rootfs", "seal": true}"#).unwrap();
        assert_eq!((id.as_str(), change), ("rootfs", DriveChange::Seal));
        let (id, change) =
            parse(r#"{"id": "d1", "switch": true, "path": "/run/vm/drive-1.2.cow"}"#).unwrap();
        assert_eq!(id, "d1");
        assert_eq!(
            change,
            DriveChange::Switch(PathBuf::from("/run/vm/drive-1.2.cow"))
        );
    }

    #[test]
    fn the_wait_for_the_drives_requests_is_the_callers() {
        let settle = |body: &str| json_body::<Body>(Some(body.as_bytes())).unwrap().settle();
        assert_eq!(settle(r#"{"id": "d1", "seal": true}"#), SETTLE_BOUND);
        assert_eq!(
            settle(r#"{"id": "d1", "seal": true, "settle_ms": 150}"#),
            Duration::from_millis(150)
        );
        assert_eq!(
            settle(r#"{"id": "d1", "seal": true, "settle_ms": 86400000}"#),
            SETTLE_BOUND
        );
    }

    #[test]
    fn anything_but_exactly_one_verb_is_refused() {
        for body in [
            r#"{"id": "d1"}"#,
            r#"{"id": "d1", "seal": true, "switch": true, "path": "/c"}"#,
            r#"{"id": "d1", "seal": true, "path": "/c"}"#,
            r#"{"id": "d1", "switch": true}"#,
            r#"{"id": "d1", "switch": true, "path": ""}"#,
            r#"{"id": "", "seal": true}"#,
            r#"{"id": "d1", "seal": true, "unseal": true}"#,
            r#"{"seal": true}"#,
            "not json",
        ] {
            let Err(_) = parse(body) else {
                panic!("{body} was accepted");
            };
        }
    }

    #[test]
    fn a_descriptor_is_refused() {
        let file = File::open("/dev/null").unwrap();
        let Err(_) = accept(Some(br#"{"id": "d1", "seal": true}"#), vec![file]) else {
            panic!("a descriptor was taken");
        };
    }
}
