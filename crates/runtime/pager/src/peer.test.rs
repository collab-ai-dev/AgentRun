use super::*;

#[test]
fn the_start_time_is_field_22_after_the_name() {
    let stat = "1234 (fire cracker (vmm)) S 1 1234 1234 0 -1 4194560 100 0 0 0 5 6 0 0 20 0 9 0 987654 1000000 200 18446744073709551615";
    assert_eq!(start_time_of(stat), Some(987_654));
    assert_eq!(start_time_of("1 (x) S 1"), None);
    assert_eq!(start_time_of("no parenthesis"), None);
}

#[test]
fn a_peer_must_be_the_expected_one() {
    let expected = PeerIdentity {
        pid: 10,
        start_time: 99,
        uid: 1000,
    };
    assert!(expected.check(10, 1000, 99).is_ok());
    assert!(expected.check(10, 1000, 98).is_err());
    assert!(expected.check(11, 1000, 99).is_err());
    assert!(expected.check(10, 0, 99).is_err());
}

#[test]
fn the_staging_name_keeps_the_length() {
    assert_eq!(staging_name("pager.sock"), "pager.soc~");
    assert_eq!(staging_name("pager.soc~"), "pager.soc#");
    assert_eq!(staging_name(""), "~");
}

#[test]
fn this_process_has_a_start_time_on_linux() {
    let pid = std::process::id() as i32;
    let read = read_start_time(pid);
    if cfg!(target_os = "linux") {
        assert!(read.unwrap() > 0);
    } else {
        assert!(read.is_err());
    }
}
