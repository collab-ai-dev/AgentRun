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
