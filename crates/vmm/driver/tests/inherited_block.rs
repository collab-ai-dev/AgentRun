#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! A process that inherited a descriptor among the numbers a child is given at (a lock its
//! parent holds, say) still reserves its spawn block: the number is left as it is, open on what
//! it was, and the block's own numbers are reserved around it.
//!
//! One test function: the block reserves fixed descriptor numbers of the process, which a second
//! test running beside it in the same binary would also want.

use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, OwnedFd};

use agentrun_vmm_driver::jail::descriptors::{CHILD_LAST_FD, SHARED_DEVNULL_FD};
use agentrun_vmm_driver::jail::spawn::SpawnBlock;

#[test]
fn a_number_the_process_inherited_is_left_as_it_is() {
    let mut lock = tempfile::tempfile().unwrap();
    lock.write_all(b"held").unwrap();
    // The inherited descriptor sits among the numbers a child is given at.
    let inherited: OwnedFd = rustix::io::fcntl_dupfd_cloexec(&lock, 5).unwrap();
    let number = inherited.as_raw_fd();
    assert!((5..=CHILD_LAST_FD).contains(&number), "{number}");

    let block = SpawnBlock::reserve(1).unwrap();
    assert!(
        block.inherited().contains(&number),
        "{:?}",
        block.inherited()
    );
    // Still open, on the same file.
    let mut again = std::fs::File::from(inherited);
    again.seek(SeekFrom::Start(0)).unwrap();
    let mut text = String::new();
    again.read_to_string(&mut text).unwrap();
    assert_eq!(text, "held");

    // A taken shared `/dev/null` is still refused: every child's standard descriptors come
    // from it.
    drop(block);
    let squatter = rustix::io::fcntl_dupfd_cloexec(&lock, SHARED_DEVNULL_FD).unwrap();
    if squatter.as_raw_fd() == SHARED_DEVNULL_FD {
        assert!(SpawnBlock::reserve(1).is_err());
    }
    drop(again);
}
