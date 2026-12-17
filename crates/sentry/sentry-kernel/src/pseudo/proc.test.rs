use super::*;

#[test]
fn the_kernels_base_0_parsers() {
    assert_eq!(parse_unsigned("0x1f"), Ok(31));
    assert_eq!(parse_unsigned("+017"), Ok(15));
    assert_eq!(parse_unsigned("12"), Ok(12));
    assert_eq!(parse_unsigned("0"), Ok(0));
    assert_eq!(parse_unsigned("4294967296"), Err(Errno::ERANGE));
    assert_eq!(parse_unsigned("x"), Err(Errno::EINVAL));
    assert_eq!(parse_signed("-1000"), Ok(-1000));
    assert_eq!(parse_signed("0x10"), Ok(16));
    assert_eq!(parse_signed("2147483648"), Err(Errno::ERANGE));
    assert_eq!(parse_signed("-2147483648"), Ok(-2_147_483_648));
    for bad in ["-+5", "+-5", "0x-5", "-"] {
        assert_eq!(parse_signed(bad), Err(Errno::EINVAL), "{bad}");
    }
    assert_eq!(parse_signed("99999999999999999999"), Err(Errno::ERANGE));
    for bad in ["0x+5", "++5", "0x", "08"] {
        assert_eq!(parse_unsigned(bad), Err(Errno::EINVAL), "{bad}");
    }
}

#[test]
fn the_sysctls_of_the_sentrys_own() {
    assert_eq!(sysctl(b"kernel/osrelease").unwrap(), b"6.18.0-sentry\n");
    assert_eq!(sysctl(b"kernel/cap_last_cap").unwrap(), b"40\n");
    assert_eq!(sysctl(b"kernel/nothing"), None);
    assert_eq!(
        sysctl_dir(b"").unwrap(),
        ["kernel", "vm", "crypto", "fs", "net", "user"]
    );
}

#[test]
fn the_sentry_threads_lines_end_a_tenants_status() {
    let guest = b"Name:\tagentrun-sentry\nCpus_allowed:\tf\nCpus_allowed_list:\t0-3\nMems_allowed:\t00000001\nMems_allowed_list:\t0\nvoluntary_ctxt_switches:\t40\nnonvoluntary_ctxt_switches:\t7\n";
    assert_eq!(
        String::from_utf8(sentry_lines(guest, Some([10, 2]))).unwrap(),
        "Cpus_allowed:\tf\nCpus_allowed_list:\t0-3\nMems_allowed:\t00000001\nMems_allowed_list:\t0\nvoluntary_ctxt_switches:\t30\nnonvoluntary_ctxt_switches:\t5\n"
    );
    // The process's lines: 0 switches; a line the guest lacks is absent.
    assert_eq!(
        String::from_utf8(sentry_lines(
            b"Cpus_allowed:\t1\nvoluntary_ctxt_switches:\t9\n",
            None
        ))
        .unwrap(),
        "Cpus_allowed:\t1\nvoluntary_ctxt_switches:\t0\n"
    );
}
