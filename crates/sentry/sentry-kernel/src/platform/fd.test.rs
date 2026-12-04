use std::sync::Arc;

use super::*;
use crate::testhost::fs::FsLog;
use crate::testhost::{HostLog, TestHost};

fn host() -> (Arc<TestHost>, Arc<dyn Host>) {
    let h = Arc::new(TestHost::new());
    let d: Arc<dyn Host> = Arc::clone(&h) as Arc<dyn Host>;
    (h, d)
}

fn closes(h: &TestHost) -> Vec<i32> {
    h.log()
        .into_iter()
        .filter_map(|e| match e {
            HostLog::Close(fd) => Some(fd),
            _ => None,
        })
        .collect()
}

#[test]
fn the_last_owner_closes_the_number() {
    let (h, d) = host();
    let fd = HostFd::new(7, d);
    let copy = fd.clone();
    assert_eq!(fd.owners(), 2);
    drop(fd);
    assert!(closes(&h).is_empty());
    drop(copy);
    assert_eq!(closes(&h), [7]);
    assert!(!h.fs.log().contains(&FsLog::Retire(7)));
}

#[test]
fn a_hold_retires_the_number_and_its_last_drop_frees_it() {
    let (h, d) = host();
    let fd = HostFd::new(9, d);
    let hold = fd.hold();
    assert_eq!(fd.holds(), 1);
    assert!(hold.names(&fd));
    drop(fd);
    // The file closed and the placeholder took the number: the number is not free.
    assert_eq!(h.fs.log(), [FsLog::Retire(9)]);
    assert!(closes(&h).is_empty());
    assert_eq!(hold.raw(), 9);
    drop(hold);
    assert_eq!(closes(&h), [9]);
}

#[test]
fn into_last_decides_in_one_step() {
    let (h, d) = host();
    let fd = HostFd::new(11, d);
    let other = fd.clone();
    let back = match fd.into_last() {
        Ok(_) => panic!("another owner holds the file"),
        Err(back) => back,
    };
    assert!(back.same(&other));
    drop(other);
    let last = match back.into_last() {
        Ok(last) => last,
        Err(_) => panic!("the sole owner is the last"),
    };
    assert_eq!(last.raw(), 11);
    assert_eq!(last.holds(), 0);
    drop(last);
    assert_eq!(closes(&h), [11]);
}
