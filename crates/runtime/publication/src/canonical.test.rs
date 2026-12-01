use std::path::Path;

use serde_json::{Value, json};

use super::*;

#[test]
fn paths_under_the_closure_become_artifact_paths_and_node_local_goes() {
    let manifest = json!({
        "schema_version": 4,
        "state_path": "/var/lib/agentrun/snapshots/c1/vmstate.bin",
        "memory_path": "/var/lib/agentrun/published/art/memory.bin",
        "dir": "/var/lib/agentrun/snapshots/c1",
        "node_local": {"layer": "x"},
        "writable_rootfs": {"file": {"path": "/var/lib/agentrun/snapshots/c1/drive-0.img", "node_local": "y"}},
        "disks": [{"path": "/var/lib/agentrun/snapshots/c1//disk-1.img", "node_local": true}],
        "elsewhere": "/var/lib/agentrun/snapshots/c10/vmstate.bin"
    });
    let bytes = serde_json::to_vec(&manifest).unwrap();
    let roots = [
        Path::new("/var/lib/agentrun/snapshots/c1/"),
        Path::new("/var/lib/agentrun/published/art"),
    ];
    let canonical = canonical_manifest(&bytes, &roots).unwrap();
    let value: Value = serde_json::from_slice(&canonical).unwrap();
    assert_eq!(value["state_path"], "$ARTIFACT/vmstate.bin");
    assert_eq!(value["memory_path"], "$ARTIFACT/memory.bin");
    assert_eq!(value["dir"], "$ARTIFACT");
    assert_eq!(
        value["writable_rootfs"]["file"]["path"],
        "$ARTIFACT/drive-0.img"
    );
    assert_eq!(value["disks"][0]["path"], "$ARTIFACT/disk-1.img");
    // A sibling directory that shares the prefix is not under the closure.
    assert_eq!(
        value["elsewhere"],
        "/var/lib/agentrun/snapshots/c10/vmstate.bin"
    );
    assert!(
        !String::from_utf8(canonical.clone())
            .unwrap()
            .contains("node_local")
    );
    assert!(!canonical.contains(&b' '));
}

#[test]
fn the_source_and_its_laid_out_copy_have_one_canonical_form() {
    let source = br#"{"a":"/src/ck/state","b":[1,true,null]}"#;
    let copy = br#"{"b":[1,true,null],"a":"/published/art/state"}"#;
    let roots = [Path::new("/src/ck"), Path::new("/published/art")];
    assert_eq!(
        canonical_manifest(source, &roots).unwrap(),
        canonical_manifest(copy, &roots).unwrap()
    );
}

#[test]
fn a_manifest_that_is_not_json_ends_the_step() {
    let error = canonical_manifest(b"{not json", &[]).unwrap_err();
    assert_eq!(error.class(), crate::FailureClass::Terminal);
}
