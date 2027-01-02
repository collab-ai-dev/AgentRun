use super::*;

/// Every number this module types for the raw calls is the C library's own value.
#[test]
fn the_kernel_numbers_equal_the_c_library_s() {
    let ours: [(u64, i64); 8] = [
        (u64::from(RLIMIT_FSIZE), libc::RLIMIT_FSIZE as i64),
        (u64::from(RLIMIT_CORE), libc::RLIMIT_CORE as i64),
        (u64::from(RLIMIT_NOFILE), libc::RLIMIT_NOFILE as i64),
        (u64::from(RLIMIT_SIGPENDING), libc::RLIMIT_SIGPENDING as i64),
        (u64::from(RLIMIT_NICE), libc::RLIMIT_NICE as i64),
        (TIOCSCTTY, libc::TIOCSCTTY as i64),
        (TIOCGWINSZ, libc::TIOCGWINSZ as i64),
        (FIONREAD, libc::FIONREAD as i64),
    ];
    for (mine, theirs) in ours {
        assert_eq!(i64::try_from(mine).ok(), Some(theirs));
    }
}

#[test]
fn a_path_on_the_stack_is_the_string_an_owned_one_is() {
    for len in [
        0,
        1,
        3,
        SMALL_PATH - 2,
        SMALL_PATH - 1,
        SMALL_PATH,
        SMALL_PATH + 7,
    ] {
        let path: Vec<u8> = (0..len).map(|i| b'a' + (i % 26) as u8).collect();
        let owned = cpath(&path).map(|c| c.as_bytes_with_nul().to_vec());
        let stacked = with_cpath(&path, |c| Ok(c.to_bytes_with_nul().to_vec()));
        assert_eq!(stacked, owned, "{len}");
        assert_eq!(stacked.map(|b| b.len()), Ok(len + 1), "{len}");
    }
    // An interior NUL is refused on both sides of the limit.
    for len in [5, SMALL_PATH + 3] {
        let mut path = vec![b'x'; len];
        path[2] = 0;
        assert_eq!(cpath(&path).map(drop), Err(Errno::EINVAL));
        assert_eq!(with_cpath(&path, |_| Ok(())), Err(Errno::EINVAL));
    }
    // An interior NUL just past the stack room, which a check of the first bytes alone misses.
    let mut path = vec![b'x'; SMALL_PATH + 3];
    path[SMALL_PATH] = 0;
    assert_eq!(cpath(&path).map(drop), Err(Errno::EINVAL));
    assert_eq!(with_cpath(&path, |_| Ok(())), Err(Errno::EINVAL));
}
