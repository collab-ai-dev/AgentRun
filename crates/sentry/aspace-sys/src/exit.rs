//! Why an enter came back: the exit reason, code, address and error code of page 0.

/// The exit reason field of page 0. Value 3 is unused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitReason {
    /// The code is the call number as a `u32`, the x32 bit kept. The `rax` field holds the
    /// kernel's entry frame value, not the number.
    Syscall = 1,
    /// The code is a [`FaultCode`]; the address and error code are the fault's.
    Fault = 2,
    /// A signal notice of the sentry thread ended the run.
    Signal = 4,
    /// A kick ended the run.
    Kick = 5,
}

impl ExitReason {
    /// The reason of a raw field value; `None` for any value the revision does not name.
    pub const fn from_raw(raw: u32) -> Option<ExitReason> {
        match raw {
            1 => Some(ExitReason::Syscall),
            2 => Some(ExitReason::Fault),
            4 => Some(ExitReason::Signal),
            5 => Some(ExitReason::Kick),
            _ => None,
        }
    }
}

/// The code of a fault exit: `(signo & 0xff) | ((trap & 0xff) << 8) | ((si_code & 0xffff) << 16)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaultCode {
    pub signo: u32,
    pub trap: u32,
    /// A signed 16-bit `si_code`.
    pub si_code: i32,
}

impl FaultCode {
    /// Decodes an exit code; `si_code` is read as a signed 16-bit value.
    pub const fn decode(code: u32) -> FaultCode {
        FaultCode {
            signo: code & 0xff,
            trap: (code >> 8) & 0xff,
            si_code: (code >> 16) as u16 as i16 as i32,
        }
    }

    /// Encodes the exit code.
    pub const fn encode(self) -> u32 {
        (self.signo & 0xff) | ((self.trap & 0xff) << 8) | (((self.si_code as u32) & 0xffff) << 16)
    }
}

/// The signals a fault exit carries.
pub const FAULT_SIGNALS: [u32; 5] = [SIGILL, SIGTRAP, SIGBUS, SIGFPE, SIGSEGV];
pub const SIGILL: u32 = 4;
pub const SIGTRAP: u32 = 5;
pub const SIGBUS: u32 = 7;
pub const SIGFPE: u32 = 8;
pub const SIGSEGV: u32 = 11;

/// The trap of a page fault; every other trap counts as an exception.
pub const TRAP_PAGE_FAULT: u32 = 14;
/// A general protection fault: an `int $0x80`, or a `sysenter` on an Intel CPU.
pub const TRAP_GENERAL_PROTECTION: u32 = 13;
/// A stack segment fault.
pub const TRAP_STACK_SEGMENT: u32 = 12;
/// An invalid opcode: a `sysenter` on an AMD CPU.
pub const TRAP_INVALID_OPCODE: u32 = 6;

/// A jump here is a fault exit with `SIGSEGV` and trap 14: there is no vsyscall page.
pub const VSYSCALL_ENTRY: u64 = 0xffff_ffff_ff60_0400;

/// The x32 bit of a call number. Such a call exits as a system call and is never answered,
/// copied or carried.
pub const X32_SYSCALL_BIT: u32 = 0x4000_0000;

#[cfg(test)]
#[path = "exit.test.rs"]
mod tests;
