use agentrun_error::{ErrorExt as _, InternalCode, StatusCode};
use agentrun_vmm_ir::test_support::linux_spec;

use super::*;

fn drive(release: Option<(&str, &str)>) -> ToolsDrive {
    let mut tools = linux_spec("/run/x").unwrap().tools;
    tools.envd = release.map(|(version, commit)| EnvdRelease {
        version: version.to_owned(),
        commit: commit.to_owned(),
    });
    tools
}

#[test]
fn a_start_with_the_daemon_needs_a_tested_daemon_and_a_network_process() {
    let (version, commit) = QUALIFIED_DAEMONS[0];
    admit(&drive(Some((version, commit))), true).unwrap();
    // Another node's drive may hold the daemon: placement goes on.
    let none = admit(&drive(None), true).unwrap_err();
    assert_eq!(
        none.status_code(),
        StatusCode::Internal(InternalCode::NodeInfeasible)
    );
    let image = drive(None).image.digest.to_string();
    assert!(none.to_string().contains(&image), "{none}");
    // An untested daemon, by its version or by its commit alone, and a node that serves no SDK
    // call are final.
    let other = "0".repeat(40);
    for (release, has_data_plane, named) in [
        (("0.5.99", commit), true, "0.5.99"),
        ((version, other.as_str()), true, other.as_str()),
        ((version, commit), false, "network.ingress.listen"),
    ] {
        let refused = admit(&drive(Some(release)), has_data_plane).unwrap_err();
        assert_eq!(
            refused.status_code(),
            StatusCode::Internal(InternalCode::Unsupported)
        );
        let text = refused.to_string();
        assert!(text.contains(named), "{text}");
        assert!(!has_data_plane || text.contains(version), "{text}");
    }
}
