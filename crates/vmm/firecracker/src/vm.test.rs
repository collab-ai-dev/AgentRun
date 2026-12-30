#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use agentrun_vmm_ir::MemoryState;

use super::HeldCapture;

fn held(dir: &str) -> HeldCapture {
    HeldCapture {
        dir: PathBuf::from(dir),
        memory: Some(Path::new(dir).join("memory")),
        memory_offset: 4096,
        stood_on: MemoryState::Paged {},
        captured_before: true,
    }
}

#[test]
fn a_held_capture_is_found_at_its_own_directory() {
    let capture = held("/data/checkpoints/c1");
    assert_eq!(
        capture.placed_at(Path::new("/data/checkpoints/c1")),
        Some(capture.clone())
    );
}

#[test]
fn a_staged_capture_is_found_at_its_final_name_with_its_memory_moved() {
    let capture = held("/data/checkpoints/.c1.tmp");
    let placed = capture
        .placed_at(Path::new("/data/checkpoints/c1"))
        .unwrap();
    assert_eq!(placed.dir, Path::new("/data/checkpoints/c1"));
    assert_eq!(
        placed.memory.as_deref(),
        Some(Path::new("/data/checkpoints/c1/memory"))
    );
    assert_eq!(placed.memory_offset, 4096);
}

#[test]
fn another_capture_is_not_the_held_one() {
    let capture = held("/data/checkpoints/.c1.tmp");
    assert!(
        capture
            .placed_at(Path::new("/data/checkpoints/c2"))
            .is_none()
    );
    assert!(capture.placed_at(Path::new("/other/c1")).is_none());
}
