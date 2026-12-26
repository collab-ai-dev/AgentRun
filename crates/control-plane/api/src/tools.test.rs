use agentrun_internal_api::models::{ToolsRelease, ToolsReleases};
use serde_json::json;

use super::*;

#[test]
fn the_catalog_knows_each_image_s_daemon_release() {
    let image = |digest: &str, envd: Option<&str>| {
        let mut value = json!({
            "system": "linux", "architecture": "x86_64", "flavor": "envd",
            "digest": digest, "size_bytes": 1, "format": "tools-erofs", "agent_wire": "1.2",
        });
        if let Some(envd) = envd {
            value["envd_version"] = json!(envd);
        }
        serde_json::from_value(value).unwrap()
    };
    let release: ToolsRelease = serde_json::from_value(json!({
        "name": "r1", "state": "active", "images": [], "created_at": 0,
    }))
    .unwrap();
    let a = format!("sha256:{}", "a".repeat(64));
    let b = format!("sha256:{}", "b".repeat(64));
    let releases = ToolsReleases {
        releases: vec![ToolsRelease {
            images: vec![image(&a, Some("0.4.0")), image(&b, None)],
            ..release.clone()
        }],
    };
    let catalog = ToolsCatalog::new();
    assert_eq!(catalog.daemon_of(&a), ImageDaemon::Unknown);
    catalog.install(&releases);
    assert_eq!(
        catalog.daemon_of(&a),
        ImageDaemon::Release("0.4.0".to_owned())
    );
    assert_eq!(catalog.daemon_of(&b), ImageDaemon::Absent);
    // One drive under two flavors, in either order: it holds the daemon.
    for images in [
        vec![image(&b, None), image(&b, Some("0.6.0"))],
        vec![image(&b, Some("0.6.0")), image(&b, None)],
    ] {
        catalog.install(&ToolsReleases {
            releases: vec![ToolsRelease {
                images,
                ..release.clone()
            }],
        });
        assert_eq!(
            catalog.daemon_of(&b),
            ImageDaemon::Release("0.6.0".to_owned())
        );
    }
    // A release that is gone from the store is gone here.
    let c = format!("sha256:{}", "c".repeat(64));
    let later = ToolsReleases {
        releases: vec![ToolsRelease {
            images: vec![image(&c, Some("0.5.0"))],
            ..release
        }],
    };
    catalog.install(&later);
    assert_eq!(catalog.daemon_of(&a), ImageDaemon::Unknown);
    assert_eq!(
        catalog.daemon_of(&c),
        ImageDaemon::Release("0.5.0".to_owned())
    );
}
