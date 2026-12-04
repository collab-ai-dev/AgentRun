use std::ffi::OsString;

use super::*;

fn words(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

#[test]
fn help_ends_with_0_and_a_refused_argument_with_1() {
    assert_eq!(main_with(&words(&["--help"])), 0);
    assert_eq!(main_with(&words(&["--no-such-option"])), 1);
    assert_eq!(main_with(&words(&["--uid", "x"])), 1);
}

#[test]
fn a_dump_that_cannot_read_its_process_ends_with_1() {
    // No process has the ID -1: on Linux its `/proc` files do not read, and another host
    // refuses the dump.
    assert_eq!(main_with(&words(&["--dump", "-1"])), 1);
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
#[test]
fn a_host_other_than_x86_64_linux_refuses_to_run() {
    assert_eq!(
        main_with(&words(&["--confine", "/r", "--bind-fd", "3", "/"])),
        1
    );
}
