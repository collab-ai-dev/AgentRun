use std::mem::size_of;

use super::*;

#[test]
fn page_zero_fields_sit_at_their_offsets() {
    let fields = [
        ("regs", offsets::REGS, 0),
        ("exit reason", offsets::EXIT_REASON, 160),
        ("exit code", offsets::EXIT_CODE, 164),
        ("exit address", offsets::EXIT_ADDR, 168),
        ("exit error", offsets::EXIT_ERROR, 176),
        ("result copy count", offsets::RESULT_COPY_COUNT, 184),
        ("argument copy count", offsets::ARG_COPY_COUNT, 188),
        ("result copies", offsets::RESULT_COPIES, 192),
        ("argument copies", offsets::ARG_COPIES, 256),
        ("call state", offsets::CALL_STATE, 288),
        ("call number", offsets::CALL_NR, 292),
        ("call arguments", offsets::CALL_ARGS, 296),
        ("call result", offsets::CALL_RESULT, 344),
        ("answers enabled", offsets::ANSWERS_ENABLED, 352),
        ("call pass", offsets::CALL_PASS, 356),
        ("answered", offsets::ANSWERED, 360),
        ("answer slots", offsets::ANSWER_SLOTS, 368),
        ("fpu operation", offsets::FPU_OP, 432),
        ("fpu size", offsets::FPU_SIZE, 436),
        ("fpu address", offsets::FPU_ADDR, 440),
        ("answered reads", offsets::ANSWERED_READS, 448),
        ("answered read bytes", offsets::ANSWERED_READ_BYTES, 456),
        ("answered writes", offsets::ANSWERED_WRITES, 464),
        ("answered write bytes", offsets::ANSWERED_WRITE_BYTES, 472),
        ("least count", offsets::CALL_LEAST, 480),
        ("reserved", offsets::RESERVED, 488),
        ("copy descriptors", offsets::COPY_DESCRIPTORS, 1024),
    ];
    for (name, got, want) in fields {
        assert_eq!(got, want, "{name}");
    }
    assert_eq!(size_of::<SharedPage>(), 2048);
    assert_eq!(size_of::<CallSlot>(), 64);
    assert_eq!(
        offsets::COPY_DESCRIPTORS + 2 * COPY_DESCRIPTORS,
        SHARED_PAGE_SIZE
    );
    const { assert!(SHARED_PAGE_SIZE <= PAGE_SIZE) };
    assert_eq!(THREAD_PAGES_SIZE, 8192);
}

#[test]
fn a_default_page_is_zero() {
    let page = SharedPage::default();
    assert_eq!(page.call, CallSlot::default());
    assert!(page.copy_descriptors.iter().all(|&d| d == 0));
    assert!(page.reserved.iter().all(|&b| b == 0));
}

#[test]
fn the_pass_rule() {
    // An error passes when it is the pass field's errno, or the field lets every error pass.
    assert!(call_passes(-11, 11, 0));
    assert!(!call_passes(-11, 4, 0));
    assert!(call_passes(-4, CALL_PASS_ALL, 0));
    assert!(!call_passes(-4, 0, 0));
    // A restart code never passes, whatever the field says.
    assert!(!call_passes(-512, CALL_PASS_ALL, 0));
    assert!(!call_passes(-512, 512, 0));
    assert!(!call_passes(-516, CALL_PASS_ALL, 0));
    assert!(call_passes(-511, 511, 0));
    // A count passes at or above the least.
    assert!(call_passes(0, 0, 0));
    assert!(call_passes(100, 0, 100));
    assert!(!call_passes(99, CALL_PASS_ALL, 100));
}

#[test]
fn call_lists() {
    assert_eq!(CARRIED_CALLS.len(), 13);
    for nr in [0, 1, 5, 8, 17, 18, 19, 20, 27, 44, 45, 217, 318] {
        assert!(CARRIED_CALLS.contains(&nr), "{nr}");
    }
    for nr in [0, 1, 5, 8, 17, 24, 39, 186, 202] {
        assert!(ANSWERED_CALLS.contains(&nr), "{nr}");
    }
    assert_eq!(ANSWERED_FUTEX_OPS, [129, 138]);
    assert_eq!(
        (CALL_ARMED, CALL_DONE, CALL_FAILED, CALL_NOT_RUN),
        (1, 2, 3, 4)
    );
    assert_eq!((FPU_NONE, FPU_SAVE, FPU_RESTORE, FPU_INIT), (0, 1, 2, 3));
}
