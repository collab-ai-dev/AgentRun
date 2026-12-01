#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;

use agentrun_mounts::credential::Credentials;
use agentrun_mounts::declaration::ScratchFs;
use agentrun_mounts::scratch::{BaseFormatter, ScratchBases, SparseDeltas};
use agentrun_mounts::{LiveFsCapture, MemoryLedger, MountSet, PlaneSettings, Providers};
use agentrun_vmm_ir::{CapabilityMatrix, HostPath};

use super::PlaneMounts;
use crate::subsystems::MountPlane;

#[derive(Debug)]
struct NoFormat;

impl BaseFormatter for NoFormat {
    fn format(&self, _fs: ScratchFs, _file: &Path) -> Result<(), String> {
        Ok(())
    }
}

fn plane(dir: &Path) -> PlaneMounts {
    let host = |name: &str| HostPath::from_path(&dir.join(name)).unwrap();
    let plane = agentrun_mounts::MountPlane::new(
        Arc::new(MemoryLedger::new()),
        Providers::new(Arc::new(ScratchBases::new(
            host("scratch-bases"),
            Arc::new(NoFormat),
        ))),
        Credentials::new(None),
        Arc::new(SparseDeltas),
        CapabilityMatrix::simulated(),
        PlaneSettings::new(host("scratch-deltas"), 1 << 40),
    );
    PlaneMounts::new(Arc::new(plane))
}

#[test]
fn a_sandbox_with_no_mount_is_captured_and_released_with_nothing_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane(dir.path());
    let sandbox = crate::testing::sandbox();
    assert!(mounts.capturable(sandbox).is_ok());
    mounts.detach(sandbox).unwrap();
    mounts.reattach(sandbox).unwrap();
    mounts.release(sandbox).unwrap();
}

#[test]
fn a_sandbox_whose_mounts_hold_no_live_mount_is_capturable_and_torn_down() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane(dir.path());
    let sandbox = crate::testing::sandbox();
    mounts.attach(sandbox, MountSet::default(), LiveFsCapture::NoCapture);
    assert!(mounts.capturable(sandbox).is_ok(), "no live mount: allowed");
    mounts.detach(sandbox).unwrap();
    mounts.reattach(sandbox).unwrap();
    mounts.release(sandbox).unwrap();
    // A second release finds nothing told of the sandbox.
    mounts.release(sandbox).unwrap();
}
