#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The two binaries, run as an operator runs them.

use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::{Command, Output};

const OCI_TEMPLATE: &str = env!("CARGO_BIN_EXE_agentrun-oci-template");
const REMOTE_IMAGE: &str = env!("CARGO_BIN_EXE_agentrun-remote-image");

fn run(binary: &str, args: &[&str]) -> Output {
    Command::new(binary).args(args).output().unwrap()
}

fn stdout_json(output: &Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// A sparse file whose superblock reads as an ext4 disk.
fn disk(path: &Path) {
    let file = std::fs::File::create(path).unwrap();
    file.set_len(16 << 20).unwrap();
    let mut sb = vec![0u8; 1024];
    sb[0x18..0x1c].copy_from_slice(&2u32.to_le_bytes());
    sb[0x38..0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
    sb[0x60..0x64].copy_from_slice(&0x2c2u32.to_le_bytes());
    file.write_all_at(&sb, 1024).unwrap();
    file.write_all_at(b"data", 1 << 20).unwrap();
}

#[test]
fn both_tools_describe_themselves() {
    for (binary, args) in [
        (OCI_TEMPLATE, &["--help"][..]),
        (OCI_TEMPLATE, &["pull", "--help"][..]),
        (REMOTE_IMAGE, &["--help"][..]),
        (REMOTE_IMAGE, &["encode-overlay", "--help"][..]),
    ] {
        let output = run(binary, args);
        assert!(output.status.success(), "{binary} {args:?}");
        assert!(!output.stdout.is_empty());
    }
    let help = String::from_utf8(run(OCI_TEMPLATE, &["--help"]).stdout).unwrap();
    for option in [
        "--layout",
        "--reference",
        "--platform",
        "--size",
        "--direct",
        "--base",
        "--output",
    ] {
        assert!(help.contains(option), "{option}");
    }
}

#[test]
fn a_disk_encodes_and_its_manifest_inspects() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("disk.ext4");
    disk(&image);
    let out = dir.path().join("origin");
    let report = stdout_json(&run(
        REMOTE_IMAGE,
        &[
            "encode",
            "--image",
            image.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--tenant",
            "t0a1b2c3",
        ],
    ));
    let digest = report["manifest_digest"].as_str().unwrap();
    assert!(digest.starts_with("sha256:"));
    assert_eq!(report["images"][0]["role"], "disk");
    let manifest = out.join(digest);
    let inspected = stdout_json(&run(
        REMOTE_IMAGE,
        &["inspect", "--manifest", manifest.to_str().unwrap()],
    ));
    assert_eq!(inspected["manifest_digest"], digest);
    assert_eq!(inspected["kind"], "rootfs");
    assert_eq!(inspected["tenant_id"], "t0a1b2c3");
    assert_eq!(inspected["blobs"].as_array().unwrap().len(), 2);
}

#[test]
fn a_disk_publishes_to_a_filesystem_origin() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("disk.ext4");
    disk(&image);
    let out = dir.path().join("encoded");
    let report = stdout_json(&run(
        REMOTE_IMAGE,
        &[
            "encode",
            "--image",
            image.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--tenant",
            "t0a1b2c3",
        ],
    ));
    let digest = report["manifest_digest"].as_str().unwrap();
    let root = dir.path().join("origin");
    let config = dir.path().join("origin.toml");
    std::fs::write(
        &config,
        format!(
            "kind = \"filesystem\"\nid = \"drill\"\nroot = {:?}\n",
            root.to_str().unwrap()
        ),
    )
    .unwrap();
    let body = stdout_json(&run(
        REMOTE_IMAGE,
        &[
            "publish",
            "--dir",
            out.to_str().unwrap(),
            "--origin",
            config.to_str().unwrap(),
            "--manifest",
            digest,
        ],
    ));
    assert_eq!(body["origin"], "drill");
    assert_eq!(body["manifest_digest"], digest);
    let copies = body["copies"].as_array().unwrap();
    assert_eq!(copies.len(), 2);
    for copy in copies {
        let key = format!(
            "objects/{}.{}",
            copy["name"].as_str().unwrap(),
            copy["copy"].as_str().unwrap()
        );
        assert!(root.join(key).is_file());
    }
}

#[test]
fn bad_inputs_fail_with_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("disk.ext4");
    disk(&image);
    let output = run(
        REMOTE_IMAGE,
        &[
            "encode",
            "--image",
            image.to_str().unwrap(),
            "--out",
            dir.path().join("o").to_str().unwrap(),
            "--tenant",
            "t0a1b2c3",
            "--object-compression",
            "zstd:23",
        ],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("agentrun-remote-image: "), "{stderr}");
    assert!(stderr.contains("`zstd:23` is none of"), "{stderr}");

    let output = run(
        REMOTE_IMAGE,
        &[
            "encode",
            "--image",
            image.to_str().unwrap(),
            "--out",
            "o",
            "--tenant",
            "NOT A TENANT",
        ],
    );
    assert!(!output.status.success());

    let output = run(
        OCI_TEMPLATE,
        &[
            "--layout",
            dir.path().join("no-layout").to_str().unwrap(),
            "--size",
            "1G",
            "--output",
            dir.path().join("out").to_str().unwrap(),
        ],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("agentrun-oci-template: "), "{stderr}");
    assert!(!dir.path().join("out").exists());

    // A required option missing is the command line's refusal.
    let output = run(OCI_TEMPLATE, &["--size", "1G"]);
    assert_eq!(output.status.code(), Some(2));
    let output = run(OCI_TEMPLATE, &["pull", "--image", "UPPER", "--layout", "x"]);
    assert!(!output.status.success());
}
