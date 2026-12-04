#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_node::subsystems::TemplateRecord;
use agentrun_vmm_ir::test_support::linux_spec;

use super::*;

fn record(reference: &str, identity: Option<serde_json::Value>) -> Vec<u8> {
    serde_json::to_vec(&TemplateRecord {
        reference: reference.to_owned(),
        identity,
        spec: linux_spec("/tmp/holdings").unwrap(),
        disk_mib: 1_024,
        disk_base: None,
        kernel: None,
        boot_args: String::new(),
        before_checkpoint: false,
        after_restore: false,
        agent_wire: 1,
        network_adapter_profile_version: 1,
    })
    .unwrap()
}

#[test]
fn each_template_whose_identity_resolves_is_held_and_the_revision_rises_with_the_set() {
    let dir = tempfile::tempdir().unwrap();
    let holdings = TemplateHoldings::new(dir.path());
    let empty = holdings.read();
    assert!(empty.templates.is_empty());
    assert_eq!(empty.revision, 0);
    std::fs::write(
        dir.path().join("base.json"),
        record(
            "t0a1b2c3/base@1",
            Some(serde_json::json!({"root": "sha256:aa"})),
        ),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("bare.json"),
        record("t0a1b2c3/bare@1", None),
    )
    .unwrap();
    std::fs::write(dir.path().join("junk.json"), b"{").unwrap();
    std::fs::write(dir.path().join(".staged.json.tmp"), b"{").unwrap();
    // A directory whose time stands within its granularity is read again after a while; a test
    // reads a fresh source.
    let holdings = TemplateHoldings::new(dir.path());
    let held = holdings.read();
    assert_eq!(held.templates.len(), 1, "{held:?}");
    let holding = &held.templates["t0a1b2c3/base@1"];
    assert!(holding.identity_digest.starts_with("sha256:"));
    assert_eq!(
        holding.readiness, 0,
        "a local root is neither encoded nor realized"
    );
    assert_eq!(held.revision, 0, "the first read is revision 0");
    assert!(
        Arc::ptr_eq(&held, &holdings.read()),
        "an unchanged directory is not read"
    );
    std::fs::remove_file(dir.path().join("base.json")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let gone = loop {
        let now = holdings.read();
        if now.templates.is_empty() {
            break now;
        }
        // The directory's time moves at its filesystem's granularity.
        std::thread::sleep(std::time::Duration::from_millis(200));
        std::fs::write(dir.path().join("touch.txt"), b"x").unwrap();
    };
    assert_eq!(gone.revision, 1);
}
