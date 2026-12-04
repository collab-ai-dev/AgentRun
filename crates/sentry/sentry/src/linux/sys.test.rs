use super::*;

/// Every number this module types for the raw calls is the C library's own value.
#[test]
fn the_kernel_numbers_equal_the_c_library_s() {
    let ours: [(u64, i64); 7] = [
        (u64::from(RLIMIT_FSIZE), libc::RLIMIT_FSIZE as i64),
        (u64::from(RLIMIT_CORE), libc::RLIMIT_CORE as i64),
        (u64::from(RLIMIT_NOFILE), libc::RLIMIT_NOFILE as i64),
        (u64::from(RLIMIT_SIGPENDING), libc::RLIMIT_SIGPENDING as i64),
        (u64::from(RLIMIT_NICE), libc::RLIMIT_NICE as i64),
        (TIOCSCTTY, libc::TIOCSCTTY as i64),
        (FIONREAD, libc::FIONREAD as i64),
    ];
    for (mine, theirs) in ours {
        assert_eq!(i64::try_from(mine).ok(), Some(theirs));
    }
}
