//! The thread's two shared pages: page 0 holds the control fields ([`SharedPage`], 2,048 bytes,
//! the rest zero), page 1 is data (argument copies in its first 2,048 bytes, result copies from
//! anywhere in it). The switcher reads every "in" field once for each use.

use crate::abi::{CopySlot, RegisterFile, layout};

/// The size of one page.
pub const PAGE_SIZE: usize = 4096;
/// The size of a thread's two pages, mapped at offset 0 of a space descriptor.
pub const THREAD_PAGES_SIZE: usize = 2 * PAGE_SIZE;
/// The size of page 0's structure.
pub const SHARED_PAGE_SIZE: usize = 2048;
/// The offset of the data page within the thread's two pages.
pub const DATA_PAGE_OFFSET: usize = PAGE_SIZE;
/// The room of the argument copies: the first 2,048 bytes of the data page.
pub const ARG_COPY_ROOM: usize = 2048;
/// Where the sentry puts its result copies in the data page.
pub const RESULT_COPY_START: usize = 2048;

/// Result copy slots of page 0; more than this answers `EINVAL`.
pub const RESULT_COPY_SLOTS: usize = 4;
/// Argument copy slots of page 0.
pub const ARG_COPY_SLOTS: usize = 2;
/// Answer slots of page 0.
pub const ANSWER_SLOTS: usize = 8;
/// One argument-copy descriptor for each call number below this.
pub const COPY_DESCRIPTORS: usize = 512;
/// The length of an argument copy slot that was not copied.
pub const NOT_COPIED: u32 = 0xFFFF_FFFF;

/// The call state an enter reads: armed.
pub const CALL_ARMED: u32 = 1;
/// The call state after an enter: the call ran and its result passed.
pub const CALL_DONE: u32 = 2;
/// The call ran and its result did not pass; the application did not run.
pub const CALL_FAILED: u32 = 3;
/// The switcher did not run the call, or the call met the placeholder; the result is `-ENOSYS`.
pub const CALL_NOT_RUN: u32 = 4;

/// A call pass value that lets every error pass.
pub const CALL_PASS_ALL: u32 = 0xFFFF_FFFF;

/// No FPU frame operation.
pub const FPU_NONE: u32 = 0;
/// Save the application's FPU state as a signal frame, then reset it.
pub const FPU_SAVE: u32 = 1;
/// Restore the state from a frame.
pub const FPU_RESTORE: u32 = 2;
/// Reset the state.
pub const FPU_INIT: u32 = 3;
/// The alignment of a save's FPU area.
pub const FPU_SAVE_ALIGN: u64 = 64;
/// The trailing magic's bytes a save needs past the state's user size.
pub const FPU_TRAILING_MAGIC: usize = 4;

/// The call slot of page 0: the one call the sentry may arm before an enter, which the switcher
/// runs in the application's mm with the sentry's credentials and descriptor table.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallSlot {
    /// In: [`CALL_ARMED`]; any other value arms nothing. Out: done, failed or not run.
    pub state: u32,
    pub nr: u32,
    pub args: [u64; 6],
    /// Out.
    pub result: i64,
}

/// Page 0 of a thread's two pages.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedPage {
    /// In at an enter (the GS base ignored); out at an exit (the GS base untouched).
    pub regs: RegisterFile,
    /// Out: an [`ExitReason`](crate::ExitReason) value.
    pub exit_reason: u32,
    /// Out.
    pub exit_code: u32,
    /// Out.
    pub exit_addr: u64,
    /// Out.
    pub exit_error: u64,
    /// In; 0 after the copies succeed.
    pub result_copy_count: u32,
    /// Out; 0 at every exit that is not a system call.
    pub arg_copy_count: u32,
    /// In.
    pub result_copies: [CopySlot; RESULT_COPY_SLOTS],
    /// Out; length [`NOT_COPIED`] means not copied.
    pub arg_copies: [CopySlot; ARG_COPY_SLOTS],
    pub call: CallSlot,
    /// In: any value but 0 enables.
    pub answers_enabled: u32,
    /// In: a positive errno, or [`CALL_PASS_ALL`].
    pub call_pass: u32,
    /// Out: calls answered with no exit.
    pub answered: u64,
    /// In.
    pub answer_slots: [i64; ANSWER_SLOTS],
    /// In: one of the `FPU_*` operations; 0 after success.
    pub fpu_op: u32,
    /// In: the bytes of room at the FPU address.
    pub fpu_size: u32,
    /// In: the frame's FPU area in the application; 64-aligned for a save.
    pub fpu_addr: u64,
    /// Out: answered calls of the read family.
    pub answered_reads: u64,
    pub answered_read_bytes: u64,
    /// Out: answered calls of the write family.
    pub answered_writes: u64,
    pub answered_write_bytes: u64,
    /// In: the least count of the armed call that the application takes; 0 takes every count.
    pub call_least: u64,
    pub reserved: [u8; 536],
    /// In: one argument-copy descriptor for each call number.
    pub copy_descriptors: [u16; COPY_DESCRIPTORS],
}

impl Default for SharedPage {
    fn default() -> Self {
        SharedPage {
            regs: RegisterFile::default(),
            exit_reason: 0,
            exit_code: 0,
            exit_addr: 0,
            exit_error: 0,
            result_copy_count: 0,
            arg_copy_count: 0,
            result_copies: [CopySlot::default(); RESULT_COPY_SLOTS],
            arg_copies: [CopySlot::default(); ARG_COPY_SLOTS],
            call: CallSlot::default(),
            answers_enabled: 0,
            call_pass: 0,
            answered: 0,
            answer_slots: [0; ANSWER_SLOTS],
            fpu_op: 0,
            fpu_size: 0,
            fpu_addr: 0,
            answered_reads: 0,
            answered_read_bytes: 0,
            answered_writes: 0,
            answered_write_bytes: 0,
            call_least: 0,
            reserved: [0; 536],
            copy_descriptors: [0; COPY_DESCRIPTORS],
        }
    }
}

/// Offsets of page 0's fields, for word reads and stores through a mapping.
pub mod offsets {
    use std::mem::offset_of;

    use super::{CallSlot, SharedPage};

    pub const REGS: usize = offset_of!(SharedPage, regs);
    pub const EXIT_REASON: usize = offset_of!(SharedPage, exit_reason);
    pub const EXIT_CODE: usize = offset_of!(SharedPage, exit_code);
    pub const EXIT_ADDR: usize = offset_of!(SharedPage, exit_addr);
    pub const EXIT_ERROR: usize = offset_of!(SharedPage, exit_error);
    pub const RESULT_COPY_COUNT: usize = offset_of!(SharedPage, result_copy_count);
    pub const ARG_COPY_COUNT: usize = offset_of!(SharedPage, arg_copy_count);
    pub const RESULT_COPIES: usize = offset_of!(SharedPage, result_copies);
    pub const ARG_COPIES: usize = offset_of!(SharedPage, arg_copies);
    pub const CALL_STATE: usize = offset_of!(SharedPage, call) + offset_of!(CallSlot, state);
    pub const CALL_NR: usize = offset_of!(SharedPage, call) + offset_of!(CallSlot, nr);
    pub const CALL_ARGS: usize = offset_of!(SharedPage, call) + offset_of!(CallSlot, args);
    pub const CALL_RESULT: usize = offset_of!(SharedPage, call) + offset_of!(CallSlot, result);
    pub const ANSWERS_ENABLED: usize = offset_of!(SharedPage, answers_enabled);
    pub const CALL_PASS: usize = offset_of!(SharedPage, call_pass);
    pub const ANSWERED: usize = offset_of!(SharedPage, answered);
    pub const ANSWER_SLOTS: usize = offset_of!(SharedPage, answer_slots);
    pub const FPU_OP: usize = offset_of!(SharedPage, fpu_op);
    pub const FPU_SIZE: usize = offset_of!(SharedPage, fpu_size);
    pub const FPU_ADDR: usize = offset_of!(SharedPage, fpu_addr);
    pub const ANSWERED_READS: usize = offset_of!(SharedPage, answered_reads);
    pub const ANSWERED_READ_BYTES: usize = offset_of!(SharedPage, answered_read_bytes);
    pub const ANSWERED_WRITES: usize = offset_of!(SharedPage, answered_writes);
    pub const ANSWERED_WRITE_BYTES: usize = offset_of!(SharedPage, answered_write_bytes);
    pub const CALL_LEAST: usize = offset_of!(SharedPage, call_least);
    pub const RESERVED: usize = offset_of!(SharedPage, reserved);
    pub const COPY_DESCRIPTORS: usize = offset_of!(SharedPage, copy_descriptors);
}

layout!(CallSlot, 64, 8, state @ 0, nr @ 4, args @ 8, result @ 56);
layout!(SharedPage, SHARED_PAGE_SIZE, 8, regs @ 0, exit_reason @ 160, exit_code @ 164,
    exit_addr @ 168, exit_error @ 176, result_copy_count @ 184, arg_copy_count @ 188,
    result_copies @ 192, arg_copies @ 256, call @ 288, answers_enabled @ 352, call_pass @ 356,
    answered @ 360, answer_slots @ 368, fpu_op @ 432, fpu_size @ 436, fpu_addr @ 440,
    answered_reads @ 448, answered_read_bytes @ 456, answered_writes @ 464,
    answered_write_bytes @ 472, call_least @ 480, reserved @ 488, copy_descriptors @ 1024);
const _: () = assert!(offsets::CALL_STATE == 288 && offsets::CALL_NR == 292);
const _: () = assert!(offsets::CALL_ARGS == 296 && offsets::CALL_RESULT == 344);

/// The pass rule of a carried call: an error passes when it is above `-512` and its negation
/// equals the call pass field, or the field is [`CALL_PASS_ALL`]; a count passes when it is at
/// least the least count. Every restart code is `-512` or below, so a restart never passes.
pub const fn call_passes(result: i64, pass: u32, least: u64) -> bool {
    if result < 0 {
        result > -512 && (pass == CALL_PASS_ALL || -result == pass as i64)
    } else {
        result as u64 >= least
    }
}

/// The call numbers the call slot carries. `fstat` of an `O_PATH` descriptor answers `EBADF`;
/// `recvfrom` and `sendto` only with no address argument and no `MSG_ZEROCOPY`.
pub const CARRIED_CALLS: [u32; 13] = [0, 1, 17, 18, 19, 20, 8, 318, 27, 217, 5, 45, 44];

/// The call numbers the switcher may answer with no exit: `getpid`, `gettid`, `sched_yield`,
/// `futex` (an uncontended private wake), `read`, `pread64`, `lseek`, `fstat`, and `write` of a
/// sink.
pub const ANSWERED_CALLS: [u32; 9] = [39, 186, 24, 202, 0, 17, 8, 5, 1];

/// The futex operations an answered wake takes: `FUTEX_WAKE` or `FUTEX_WAKE_BITSET`, each with
/// `FUTEX_PRIVATE_FLAG`.
pub const ANSWERED_FUTEX_OPS: [u32; 2] = [129, 138];

/// The count a sink's answered `write` gives at most (`MAX_RW_COUNT`).
pub const MAX_RW_COUNT: u64 = 0x7fff_f000;

#[cfg(test)]
#[path = "page.test.rs"]
mod tests;
