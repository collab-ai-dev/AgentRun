#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The spawn block reserved at the process's start: a control process opens its runtime, its
//! store and its listeners before it composes its driver, so the host takes the block reserved
//! before any of them, not one reserved when it is made.
//!
//! One test function: the block reserves fixed descriptor numbers of the process, which a second
//! test running beside it in the same binary would also want.

use std::fs::File;

use agentrun_vmm_driver::jail::spawn::SpawnBlock;

#[test]
fn a_block_reserved_at_the_start_is_the_one_the_host_takes() {
    assert!(SpawnBlock::take_reserved(1).is_none());
    SpawnBlock::reserve_at_start(1).unwrap();
    // The process opens what it opens: numbers above the block.
    let opened: Vec<File> = (0..8).map(|_| File::open("/dev/null").unwrap()).collect();
    // A block reserved now finds its numbers taken.
    assert!(SpawnBlock::reserve(1).is_err());
    // The one reserved at the start serves a host of as many threads, once.
    assert!(SpawnBlock::take_reserved(2).is_none());
    assert!(SpawnBlock::take_reserved(1).is_some());
    assert!(SpawnBlock::take_reserved(1).is_none());
    drop(opened);
}
