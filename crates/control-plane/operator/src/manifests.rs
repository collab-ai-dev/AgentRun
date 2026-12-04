//! The resource definitions as YAML: what `deploy/` ships is what the derive generates.

use kube::CustomResourceExt;

use crate::crd::{Sandbox, SandboxBatch};
use crate::error::{EncodeSnafu, Result};

/// Both resource definitions, one YAML document each.
pub fn crds_yaml() -> Result<String> {
    let mut out = String::new();
    for crd in [Sandbox::crd(), SandboxBatch::crd()] {
        let text = serde_saphyr::to_string(&crd).map_err(|e| {
            EncodeSnafu {
                reason: e.to_string(),
            }
            .build()
        })?;
        out.push_str("---\n");
        out.push_str(&text);
        if !text.ends_with('\n') {
            out.push('\n');
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "manifests.test.rs"]
mod tests;
