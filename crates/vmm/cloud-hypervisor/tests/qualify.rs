#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The binary's qualification against mock Cloud Hypervisor binaries: scripts that print what a
//! build prints for `--version -v`, so the read, the parse and the refusals run on any platform.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use agentrun_vmm_cloud_hypervisor::features::{
    BUILD_FEATURES, BinaryVersion, DESKTOP_FEATURES, REQUIRED_FEATURES,
};

/// Serialises writing and running each fake binary: a test's fork made while another test's
/// script is still open for writing inherits that descriptor, and the script's exec then fails
/// with `ETXTBSY`.
static SCRIPTS: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

/// A script at `dir/cloud-hypervisor` that records its arguments and prints `output`.
fn binary(dir: &tempfile::TempDir, output: &str) -> PathBuf {
    let path = dir.path().join("cloud-hypervisor");
    let args = dir.path().join("args");
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\necho \"$@\" > '{}'\ncat <<'END'\n{output}END\n",
            args.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn listed(version: &str, features: &[&str]) -> String {
    let quoted: Vec<String> = features.iter().map(|f| format!("\"{f}\"")).collect();
    format!(
        "cloud-hypervisor v{version}\nEnabled features: [{}]\n",
        quoted.join(", ")
    )
}

fn every(desktop: bool) -> Vec<&'static str> {
    let mut all: Vec<&str> = BUILD_FEATURES
        .iter()
        .chain(REQUIRED_FEATURES.iter())
        .copied()
        .collect();
    if desktop {
        all.extend(DESKTOP_FEATURES);
    }
    all
}

#[test]
fn a_build_with_every_feature_is_read_and_qualifies() {
    let _scripts = SCRIPTS.lock();
    let dir = tempfile::tempdir().unwrap();
    let path = binary(&dir, &listed("55.0.1", &every(true)));
    let version = BinaryVersion::read(&path).unwrap();
    assert_eq!(version.line, 55);
    assert_eq!(version.build, "55.0.1");
    version.check(true).unwrap();
    assert!(version.desktop());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("args"))
            .unwrap()
            .trim(),
        "--version -v"
    );
}

#[test]
fn a_build_lacking_a_feature_or_of_another_line_is_refused() {
    let _scripts = SCRIPTS.lock();
    let dir = tempfile::tempdir().unwrap();
    let mut features = every(false);
    let dropped = features.pop().unwrap();
    let path = binary(&dir, &listed("55.0.0", &features));
    let error = BinaryVersion::read(&path)
        .unwrap()
        .check(false)
        .unwrap_err();
    assert!(error.to_string().contains(dropped), "{error}");

    let dir = tempfile::tempdir().unwrap();
    let path = binary(&dir, &listed("54.0.0", &every(false)));
    let error = BinaryVersion::read(&path)
        .unwrap()
        .check(false)
        .unwrap_err();
    assert!(error.to_string().contains("54.0.0"), "{error}");

    // A node with desktop guests needs the desktop features too.
    let dir = tempfile::tempdir().unwrap();
    let path = binary(&dir, &listed("55.0.0", &every(false)));
    let version = BinaryVersion::read(&path).unwrap();
    version.check(false).unwrap();
    assert!(version.check(true).is_err());
}

#[test]
fn a_binary_that_prints_no_version_or_is_missing_is_refused() {
    let _scripts = SCRIPTS.lock();
    let dir = tempfile::tempdir().unwrap();
    let path = binary(&dir, "usage: cloud-hypervisor [OPTIONS]\n");
    let error = BinaryVersion::read(&path).unwrap_err();
    assert!(error.to_string().contains("prints no version"), "{error}");
    assert!(BinaryVersion::read(&dir.path().join("absent")).is_err());
}
