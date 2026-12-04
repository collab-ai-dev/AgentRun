use super::*;

#[test]
fn reasons_decode() {
    assert_eq!(ExitReason::from_raw(1), Some(ExitReason::Syscall));
    assert_eq!(ExitReason::from_raw(2), Some(ExitReason::Fault));
    assert_eq!(ExitReason::from_raw(3), None);
    assert_eq!(ExitReason::from_raw(4), Some(ExitReason::Signal));
    assert_eq!(ExitReason::from_raw(5), Some(ExitReason::Kick));
    assert_eq!(ExitReason::from_raw(0), None);
}

#[test]
fn fault_codes_round_trip() {
    let page_fault = FaultCode {
        signo: SIGSEGV,
        trap: TRAP_PAGE_FAULT,
        si_code: 2,
    };
    assert_eq!(page_fault.encode(), 11 | (14 << 8) | (2 << 16));
    assert_eq!(FaultCode::decode(page_fault.encode()), page_fault);
    // A negative si_code is read back as a signed 16-bit value.
    let kernel = FaultCode {
        signo: SIGSEGV,
        trap: TRAP_GENERAL_PROTECTION,
        si_code: 128,
    };
    assert_eq!(FaultCode::decode(kernel.encode()), kernel);
    let negative = FaultCode {
        signo: SIGBUS,
        trap: 0,
        si_code: -6,
    };
    assert_eq!(negative.encode() >> 16, 0xfffa);
    assert_eq!(FaultCode::decode(negative.encode()), negative);
}

#[test]
fn constants() {
    assert_eq!(FAULT_SIGNALS, [4, 5, 7, 8, 11]);
    assert_eq!(VSYSCALL_ENTRY, 0xffff_ffff_ff60_0400);
    assert_eq!(X32_SYSCALL_BIT, 1 << 30);
}
