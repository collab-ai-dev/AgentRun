#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::Uuid;

use super::{layer_encode, toolkit_build};

fn source() -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Regular);
    header.set_mode(0o755);
    header.set_size(5);
    builder
        .append_data(&mut header, "bin/tool", &b"hello"[..])
        .unwrap();
    builder.into_inner().unwrap()
}

#[test]
fn a_toolkit_build_reports_its_image_and_builds_the_same_bytes_again() {
    let operation: Uuid = "0190f3a27c4e7d1a9a7b2f1c3d4e5f60".parse().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let work = |name: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        path
    };
    let first = toolkit_build(
        &mut source().as_slice(),
        operation,
        &dir.path().join("one"),
        &work("w1"),
        (1000, 1000),
        None,
    )
    .unwrap();
    let second = toolkit_build(
        &mut source().as_slice(),
        operation,
        &dir.path().join("two"),
        &work("w2"),
        (1000, 1000),
        None,
    )
    .unwrap();
    assert_eq!(first.digest, second.digest);
    assert!(first.digest.starts_with("sha256:"));
    // A bound below the image refuses it.
    assert!(
        toolkit_build(
            &mut source().as_slice(),
            operation,
            &dir.path().join("three"),
            &work("w3"),
            (0, 0),
            Some(4096),
        )
        .is_err()
    );
}

#[test]
fn a_layer_encode_refuses_a_plan_it_cannot_read() {
    let dir = tempfile::tempdir().unwrap();
    let plan = dir.path().join("plan.json");
    std::fs::write(&plan, b"{\"disk\": {}}").unwrap();
    let out = dir.path().join("layer.tar");
    let direct = dir.path().join("direct.tar");
    assert!(layer_encode(&plan, &out, &direct).is_err());
    // A base that is no ext4 disk.
    let base = dir.path().join("base");
    std::fs::write(&base, vec![0u8; 8192]).unwrap();
    std::fs::write(
        &plan,
        serde_json::to_vec(&serde_json::json!({
            "disk": {"dir": dir.path(), "base": base},
            "layers": []
        }))
        .unwrap(),
    )
    .unwrap();
    assert!(layer_encode(&plan, &out, &direct).is_err());
    assert!(!out.exists());
}
