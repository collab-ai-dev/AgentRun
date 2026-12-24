use super::*;

#[test]
fn a_relay_needs_two_descriptors_and_a_waiting_client_one() {
    assert_eq!(descriptors_needed(32_768, 16_384), 32_768 + 16_384 + 1_024);
}

/// The refusal says what is missing, and which setting asks for it.
#[test]
fn a_limit_below_the_need_is_refused_by_name() {
    let Some(hard) = getrlimit(Resource::Nofile).maximum else {
        return;
    };
    let need = hard.saturating_add(1);
    if need == hard {
        return;
    }
    let refused = check_descriptors(need).unwrap_err().to_string();
    assert!(refused.contains(&need.to_string()), "{refused}");
    assert!(refused.contains(&hard.to_string()), "{refused}");
    assert!(refused.contains("max_client_connections"), "{refused}");
}

#[test]
fn the_open_descriptors_are_counted() {
    let before = open_descriptors().unwrap();
    let held: Vec<_> = (0..32).map(|_| File::open("/dev/null").unwrap()).collect();
    // Other tests of this process open and close descriptors, too.
    assert!(open_descriptors().unwrap() + 16 >= before + held.len());
}

#[test]
fn only_a_missing_descriptor_uses_the_spare_one() {
    let error = |errno: rustix::io::Errno| io::Error::from_raw_os_error(errno.raw_os_error());
    assert!(Spare::is_needed(&error(rustix::io::Errno::MFILE)));
    assert!(Spare::is_needed(&error(rustix::io::Errno::NFILE)));
    assert!(!Spare::is_needed(&error(rustix::io::Errno::CONNABORTED)));
}
