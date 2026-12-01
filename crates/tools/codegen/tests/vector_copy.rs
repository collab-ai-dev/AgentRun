//! The vector copy against its manifest, and the check's refusals on a tampered copy.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use agentrun_codegen::vectors::{VECTOR_MANIFEST, VectorCopy};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/vectors")
}

/// A scratch repository root holding a copy of the vectors.
fn scratch_copy() -> tempfile::TempDir {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let path = entry.unwrap().path();
            let target = to.join(path.file_name().unwrap());
            if path.is_dir() {
                copy(&path, &target);
            } else {
                std::fs::copy(&path, &target).unwrap();
            }
        }
    }
    let scratch = tempfile::tempdir().unwrap();
    copy(&vectors(), &scratch.path().join("fixtures/vectors"));
    scratch
}

#[test]
fn the_copy_matches_its_manifest() {
    let files = VectorCopy::new(&root()).verify().unwrap();
    let listed = std::fs::read_to_string(vectors().join(VECTOR_MANIFEST))
        .unwrap()
        .lines()
        .count();
    assert_eq!(files, listed);
}

#[test]
fn a_changed_file_is_refused() {
    let scratch = scratch_copy();
    let file = scratch
        .path()
        .join("fixtures/vectors/errors/codes.valid.json");
    let mut bytes = std::fs::read(&file).unwrap();
    bytes.push(b'\n');
    std::fs::write(&file, bytes).unwrap();
    let error = VectorCopy::new(scratch.path()).verify().unwrap_err();
    assert!(
        error
            .to_string()
            .contains("errors/codes.valid.json differs"),
        "{error}"
    );
}

#[test]
fn an_unlisted_or_missing_file_is_refused() {
    let scratch = scratch_copy();
    let dir = scratch.path().join("fixtures/vectors");
    std::fs::write(dir.join("errors/extra.json"), b"[]").unwrap();
    std::fs::remove_file(dir.join("placement/messages.valid.json")).unwrap();
    let error = VectorCopy::new(scratch.path()).verify().unwrap_err();
    let text = error.to_string();
    assert!(text.contains("errors/extra.json is not listed"), "{text}");
    assert!(
        text.contains("placement/messages.valid.json is listed but missing"),
        "{text}"
    );
}
