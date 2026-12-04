use std::ffi::OsString;

use super::*;

#[test]
fn a_task_sleeps_in_state_s_or_i() {
    assert!(asleep(b"12 (a b) c) S 1 2"));
    assert!(asleep(b"12 (x) I 1"));
    assert!(!asleep(b"12 (x) R 1"));
    assert!(!asleep(b"12 (S) D 1"));
    assert!(!asleep(b"no state"));
}

#[test]
fn a_bad_command_line_is_the_usage() {
    assert_eq!(plan(&[OsString::from("--x")]), Plan::Usage);
    assert_eq!(plan(&[]), Plan::Run(crate::cli::Args::default()));
}
