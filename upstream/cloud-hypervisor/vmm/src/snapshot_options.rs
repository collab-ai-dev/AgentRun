// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The options a `vm.snapshot` request may name beside its destination.
//!
//! `memory_layer_offset: u64` lends exactly one descriptor, a memory layer:
//! the capture writes the pages the guest wrote into it at that offset plus
//! their offset in the memory file, instead of a memory file of its own.
//! Without the offset no descriptor may be lent. As for a restore, the HTTP
//! thread reads the options and takes the descriptors; they are in force
//! while that one snapshot request runs on the VMM thread.
//!
//! `memory_skip_zero: true`, only with `memory_zero_base` at offset 0, says
//! the layer is a new image whose holes read as zero: the capture leaves
//! each page that reads as zero a hole.

use std::fs::File;
use std::sync::{Mutex, MutexGuard};

use anyhow::anyhow;
use serde::Deserialize;
use vm_migration::MigratableError;

/// The options, as the body names them.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Named {
    /// Write the memory into the lent layer at this offset.
    pub(crate) memory_layer_offset: Option<u64>,
    /// A cold private guest: capture over a zero baseline, with the VMM's
    /// pagemap lent after the layer.
    pub(crate) memory_zero_base: bool,
    /// The layer is a new image at offset 0, whose holes read as zero: the
    /// capture leaves each page that reads as zero a hole.
    pub(crate) memory_skip_zero: bool,
}

/// A layer a capture writes into, and where.
#[derive(Debug)]
pub(crate) struct Layer {
    pub(crate) file: File,
    pub(crate) offset: u64,
}

#[derive(Debug, Default)]
pub(crate) struct SnapshotOptions {
    pub(crate) named: Named,
    pub(crate) layer: Option<Layer>,
    /// The VMM's pagemap, for a cold guest's first capture.
    pub(crate) pagemap: Option<File>,
    /// The capture wrote the lent layer.
    pub(crate) layer_written: bool,
}

static PENDING: Mutex<Option<SnapshotOptions>> = Mutex::new(None);
static IN_FORCE: Mutex<Option<SnapshotOptions>> = Mutex::new(None);

fn lock(
    slot: &'static Mutex<Option<SnapshotOptions>>,
) -> MutexGuard<'static, Option<SnapshotOptions>> {
    slot.lock().unwrap_or_else(|p| p.into_inner())
}

/// Reads a snapshot request's options on the HTTP thread and takes the
/// descriptors they lend.
pub(crate) fn accept(body: &[u8], mut files: Vec<File>) -> Result<(), String> {
    *lock(&PENDING) = None;
    let named: Named =
        serde_json::from_slice(body).map_err(|e| format!("malformed snapshot options: {e}"))?;
    if named.memory_zero_base && named.memory_layer_offset.is_none() {
        return Err("`memory_zero_base` takes `memory_layer_offset`".into());
    }
    if named.memory_skip_zero && !(named.memory_zero_base && named.memory_layer_offset == Some(0)) {
        return Err(
            "`memory_skip_zero` takes `memory_zero_base` at `memory_layer_offset` 0".into(),
        );
    }
    let lent =
        usize::from(named.memory_layer_offset.is_some()) + usize::from(named.memory_zero_base);
    if files.len() != lent {
        return Err(format!(
            "expected {lent} descriptors, received {}",
            files.len()
        ));
    }
    let pagemap = if named.memory_zero_base {
        files.pop()
    } else {
        None
    };
    let layer = named.memory_layer_offset.map(|offset| Layer {
        file: files.remove(0),
        offset,
    });
    *lock(&PENDING) = Some(SnapshotOptions {
        named,
        layer,
        pagemap,
        layer_written: false,
    });
    Ok(())
}

/// The options in force while one snapshot runs on the VMM thread.
pub(crate) struct InForce(());

impl InForce {
    pub(crate) fn take() -> Self {
        *lock(&IN_FORCE) = lock(&PENDING).take();
        InForce(())
    }
}

impl Drop for InForce {
    fn drop(&mut self) {
        *lock(&IN_FORCE) = None;
    }
}

/// Fails a snapshot that lent a layer its capture did not write.
pub(crate) fn finish() -> Result<(), MigratableError> {
    if with(|o| o.named.memory_layer_offset.is_some() && !o.layer_written) == Some(true) {
        return Err(MigratableError::MigrateSend(anyhow!(
            "the capture wrote no memory layer"
        )));
    }
    Ok(())
}

/// Runs `f` over the options in force, if a snapshot runs with options.
pub(crate) fn with<T>(f: impl FnOnce(&mut SnapshotOptions) -> T) -> Option<T> {
    lock(&IN_FORCE).as_mut().map(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The slots are the process's: one test touches them.
    #[test]
    fn a_layer_is_lent_with_its_offset_only() {
        let layer = || File::open("/dev/null").unwrap();
        accept(br#"{"destination_url": "file:///s"}"#, vec![layer()]).unwrap_err();
        accept(
            br#"{"destination_url": "file:///s", "memory_layer_offset": 4096}"#,
            Vec::new(),
        )
        .unwrap_err();
        accept(
            br#"{"destination_url": "file:///s", "memory_layer_offset": 4096}"#,
            vec![layer()],
        )
        .unwrap();
        let _in_force = InForce::take();
        assert_eq!(
            with(|o| o.layer.as_ref().map(|l| l.offset)),
            Some(Some(4096))
        );
        assert_eq!(with(|o| o.named.memory_skip_zero), Some(false));
        drop(_in_force);

        // Zero pages are left holes only over the zero baseline, at offset 0.
        accept(
            br#"{"destination_url": "file:///s", "memory_layer_offset": 0, "memory_skip_zero": true}"#,
            vec![layer()],
        )
        .unwrap_err();
        accept(
            br#"{"destination_url": "file:///s", "memory_layer_offset": 4096, "memory_zero_base": true, "memory_skip_zero": true}"#,
            vec![layer(), layer()],
        )
        .unwrap_err();
        accept(
            br#"{"destination_url": "file:///s", "memory_layer_offset": 0, "memory_zero_base": true, "memory_skip_zero": true}"#,
            vec![layer(), layer()],
        )
        .unwrap();
        let _in_force = InForce::take();
        assert_eq!(with(|o| o.named.memory_skip_zero), Some(true));
        assert!(with(|o| o.pagemap.is_some()).unwrap());
    }
}
