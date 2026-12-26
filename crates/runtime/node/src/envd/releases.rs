//! The releases of the SDK daemon that this node was tested with, and whether a start that asks
//! for the daemon may go on.

use agentrun_launch::{Refusal, RefusalCode};
use agentrun_vmm_ir::{EnvdRelease, ToolsDrive};

use crate::error::{EngineError, Result, UnsupportedSnafu};

/// The upstream releases that the code of this module was tested with: version and commit. A node
/// fetches, boots and restores no other. A new release is added here, and the nodes with it are
/// rolled out, before a tools release names it; an old one stays as long as a checkpoint may name
/// it.
pub const QUALIFIED_DAEMONS: &[(&str, &str)] = &[
    ("0.8.0", "f32ee8a2a50052f32e3632ceb451111a98dd5104"),
    ("0.5.28", "fe7bd8d15ecf67775096ee18a1f85340d635e7af"),
];

/// Refuses a daemon that this node was not tested with, by the name of what holds it.
pub fn check_release(release: &EnvdRelease, holder: &str) -> Result<()> {
    if QUALIFIED_DAEMONS.contains(&(&release.version, &release.commit)) {
        return Ok(());
    }
    let qualified: Vec<String> = QUALIFIED_DAEMONS
        .iter()
        .map(|(version, commit)| format!("{version} ({commit})"))
        .collect();
    UnsupportedSnafu {
        what: format!(
            "the SDK daemon {} ({}) of {holder}: this node runs {}",
            release.version,
            release.commit,
            qualified.join(", ")
        ),
    }
    .fail()
}

/// Admits a start that asks for the daemon in a guest that boots, or was booted, from `tools`: on
/// a node with a network process, which alone serves the SDK's calls (`has_data_plane`), whether
/// or not it is up at this moment, and with a daemon that the node was tested with. Another node
/// may serve a start whose drive holds no daemon here; the other two refusals are final.
pub(crate) fn admit(tools: &ToolsDrive, has_data_plane: bool) -> Result<()> {
    if !has_data_plane {
        return UnsupportedSnafu {
            what: "a start with the SDK daemon: the node file gives the node no network process \
                   (network.ingress.listen), which serves the SDK's calls",
        }
        .fail();
    }
    let image = format!("the tools image {}", tools.image.digest);
    let Some(release) = &tools.envd else {
        return Err(EngineError::refused(Refusal::new(
            RefusalCode::NodeInfeasible,
            format!("the start asks for the SDK daemon, and {image} holds none"),
        )));
    };
    check_release(release, &image)
}

#[cfg(test)]
#[path = "releases.test.rs"]
mod tests;
