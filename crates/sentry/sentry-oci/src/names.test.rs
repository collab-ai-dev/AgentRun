use super::*;

#[test]
fn capabilities_take_any_case_and_an_optional_prefix() {
    assert_eq!(capability("CAP_CHOWN"), Some(0));
    assert_eq!(capability("cap_net_bind_service"), Some(10));
    assert_eq!(capability("sys_admin"), Some(21));
    assert_eq!(capability("CHECKPOINT_RESTORE"), Some(40));
    assert_eq!(capability("CAP_NOPE"), None);
    assert_eq!(CAPABILITIES.len(), 41);
}

#[test]
fn rlimits_are_the_sixteen_names() {
    assert_eq!(rlimit("RLIMIT_CPU"), Some(0));
    assert_eq!(rlimit("RLIMIT_NOFILE"), Some(7));
    assert_eq!(rlimit("RLIMIT_RTTIME"), Some(15));
    assert_eq!(rlimit("RLIMIT_NOPE"), None);
    assert_eq!(rlimit("rlimit_cpu"), None);
}

#[test]
fn signal_names_and_numbers() {
    assert_eq!(signal("KILL"), Some(9));
    assert_eq!(signal("sigterm"), Some(15));
    assert_eq!(signal("SIGHUP"), Some(1));
    assert_eq!(signal("IOT"), Some(6));
    assert_eq!(signal("POLL"), Some(29));
    assert_eq!(signal("SYS"), Some(31));
    assert_eq!(signal("WINCH"), Some(28));
    assert_eq!(signal("9"), Some(9));
    assert_eq!(signal("64"), Some(64));
    assert_eq!(signal("RTMIN"), Some(34));
    assert_eq!(signal("RTMIN+0"), Some(34));
    assert_eq!(signal("RTMIN+30"), Some(64));
    assert_eq!(signal("SIGRTMAX-2"), Some(62));
    assert_eq!(signal("RTMAX-30"), Some(34));
}

#[test]
fn bad_signals_are_refused() {
    for text in [
        "0",
        "65",
        "-1",
        "NOPE",
        "",
        "RTMIN+-100",
        "RTMIN-1",
        "RTMIN+31",
        "RTMAX--1",
        "RTMAX+1",
        "RTMIN+",
        "RTMIN+1x",
    ] {
        assert_eq!(signal(text), None, "{text}");
    }
}

#[test]
fn which_defaults_end_a_process() {
    assert!(ends_by_default(15));
    assert!(ends_by_default(9));
    assert!(ends_by_default(34));
    for s in [17, 18, 19, 20, 21, 22, 23, 28] {
        assert!(!ends_by_default(s));
    }
}
