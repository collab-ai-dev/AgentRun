//! The control process's tools for a template publication's disk work: `agentrund layer-encode`
//! run as a confined child over the pinned cut (the plan written to a file beside its outputs),
//! the writable disk built with `mkfs.ext4` from the child's direct stream, and each object
//! stored in the durable origin through the remote process.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_node::subsystems::RemoteChannel;
use agentrun_node::{LayerPlan, LayerReport, PublishTools};

use crate::error::DaemonError;
use crate::toolkit_builds::ChildCommand;

/// The publication tools of a node.
#[derive(Debug)]
pub struct DaemonPublishTools {
    /// The confined child.
    pub child: ChildCommand,
    /// The remote process, which stores the objects in the durable origin.
    pub remote: Option<RemoteChannel>,
}

fn refused(reason: impl Into<String>) -> BoxError {
    BoxError::new(DaemonError::refused(reason))
}

/// Whether this process proved the host's disk builder: proven once, it is not asked again; a
/// refusal is asked again at the next publication, after the host may have changed.
static DISK_BUILDER_PROVEN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

impl PublishTools for DaemonPublishTools {
    fn check_disk_builder(&self, dir: &Path) -> Result<(), BoxError> {
        use std::sync::atomic::Ordering;
        if DISK_BUILDER_PROVEN.load(Ordering::Relaxed) {
            return Ok(());
        }
        agentrun_image_builder::check_stream_builder(dir).map_err(BoxError::new)?;
        DISK_BUILDER_PROVEN.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn encode_layer(
        &self,
        plan: &LayerPlan,
        out: &Path,
        direct_out: &Path,
    ) -> Result<LayerReport, BoxError> {
        let plan_path = out.with_extension("plan.json");
        let text = serde_json::to_vec(plan).map_err(|error| refused(error.to_string()))?;
        std::fs::write(&plan_path, text)
            .map_err(|error| refused(format!("write the encode's plan: {error}")))?;
        let output = Command::new(&self.child.program)
            .arg("layer-encode")
            .arg("--plan")
            .arg(&plan_path)
            .arg("--out")
            .arg(out)
            .arg("--direct-out")
            .arg(direct_out)
            .args(self.child.confinement.words())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|error| refused(format!("the encode's child did not start: {error}")))?;
        let _ = std::fs::remove_file(&plan_path);
        if !output.status.success() {
            // The child makes both streams before it reads a byte.
            let _ = std::fs::remove_file(out);
            let _ = std::fs::remove_file(direct_out);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let last = stderr.lines().last().unwrap_or_default();
            return Err(refused(format!(
                "the encode's child failed ({}): {last}",
                output.status
            )));
        }
        let line = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str(line.trim())
            .map_err(|error| refused(format!("the encode's child printed no report: {error}")))
    }

    fn build_disk(
        &self,
        stream: &Path,
        out: &Path,
        size: u64,
        uuid: &[u8; 16],
        time: i64,
    ) -> Result<(), BoxError> {
        agentrun_image_builder::build_disk_from_stream(stream, out, size, uuid, time)
            .map(drop)
            .map_err(BoxError::new)
    }

    fn store(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        digest: &str,
        bound: Duration,
    ) -> Result<(), BoxError> {
        let remote = self
            .remote
            .as_ref()
            .ok_or_else(|| refused("this node runs no remote process: no object is stored"))?;
        remote
            .store_file(key, path, size, digest, bound)
            .map(drop)
            .map_err(BoxError::new)
    }
}

#[cfg(test)]
#[path = "publish_tools.test.rs"]
mod tests;
