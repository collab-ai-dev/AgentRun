use std::mem::{offset_of, size_of};

use super::*;

#[test]
fn structures_have_the_interface_sizes() {
    let sizes = [
        ("regs", size_of::<RegisterFile>(), 160),
        ("create", size_of::<Create>(), 16),
        ("map", size_of::<Map>(), 40),
        ("prot", size_of::<Prot>(), 24),
        ("unmap", size_of::<Unmap>(), 16),
        ("rw", size_of::<Rw>(), 24),
        ("stat", size_of::<Stat>(), 48),
        ("kick", size_of::<Kick>(), 8),
        ("madvise", size_of::<Madvise>(), 24),
        ("mremap", size_of::<Mremap>(), 40),
        ("fpu", size_of::<Fpu>(), 16),
        ("iovec", size_of::<Iovec>(), 16),
        ("io", size_of::<Io>(), 64),
        ("atomic", size_of::<Atomic>(), 24),
        ("exe", size_of::<Exe>(), 8),
        ("path_statx", size_of::<PathStatx>(), 40),
        ("path_access", size_of::<PathAccess>(), 40),
        ("path_readlink", size_of::<PathReadlink>(), 32),
        ("path_listxattr", size_of::<PathListxattr>(), 40),
        ("open_statx", size_of::<OpenStatx>(), 48),
        ("task_state", size_of::<TaskState>(), 8),
        ("attach", size_of::<Attach>(), 24),
        ("copy", size_of::<CopySlot>(), 16),
    ];
    for (name, got, want) in sizes {
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn the_register_file_keeps_its_order() {
    let words: [u64; 20] = std::array::from_fn(|i| i as u64 + 1);
    let regs = RegisterFile::from_words(words);
    assert_eq!(regs.words(), words);
    assert_eq!(regs.r15, 1);
    assert_eq!(regs.rax, 11);
    assert_eq!(regs.rdi, 15);
    assert_eq!(regs.gsbase, 20);
    assert_eq!(offset_of!(RegisterFile, rip), 15 * 8);
    assert_eq!(regs.args(), [15, 14, 13, 8, 10, 9]);
    let mut set = RegisterFile::default();
    set.set_args([1, 2, 3, 4, 5, 6]);
    assert_eq!(
        (set.rdi, set.rsi, set.rdx, set.r10, set.r8, set.r9),
        (1, 2, 3, 4, 5, 6)
    );
    // `store` hands every word exactly once, at its index; `load` reads them back.
    let mut seen = [0u32; 20];
    let mut stored = [0u64; 20];
    regs.store(|i, w| {
        seen[i] += 1;
        stored[i] = w;
    });
    assert_eq!(seen, [1; 20]);
    assert_eq!(stored, words);
    let mut back = RegisterFile::default();
    back.load(|i| stored[i]);
    assert_eq!(back, regs);
}

#[test]
fn a_load_sets_each_register_from_its_word() {
    let words: [u64; 20] = std::array::from_fn(|i| 0x1000 + (i as u64) * 0x11);
    let mut regs = RegisterFile::default();
    regs.load(|i| words[i]);
    assert_eq!(regs, RegisterFile::from_words(words));
    assert_eq!(regs.words(), words);
}

#[test]
fn an_enter_loads_only_the_passed_flags() {
    assert_eq!(loaded_rflags(0), 0x202);
    // IOPL (bits 12, 13) and NT (bit 14) never pass; ID (bit 21) and AC (bit 18) do.
    assert_eq!(loaded_rflags(0x3000 | 0x4000), 0x202);
    assert_eq!(loaded_rflags(1 << 21), 0x202 | (1 << 21));
    assert_eq!(loaded_rflags(1 << 18), 0x202 | (1 << 18));
    assert_eq!(loaded_rflags(u64::MAX), RFLAGS_PASSED | RFLAGS_FORCED);
}

#[test]
fn flag_sets_and_bounds() {
    assert_eq!(PROT_ALL, 7);
    assert_eq!(MAP_ALL, 31);
    assert_eq!(IO_MAX_BYTES, 1_048_576);
    assert_eq!(IO_MAX_RANGES, 64);
    assert_eq!(USER_TOP, 0x7fff_ffff_f000);
    assert!(MADVISE_ADVICE.contains(&23));
    assert!(!MADVISE_ADVICE.contains(&9));
    assert_eq!((ATOMIC_CMPXCHG, ATOMIC_XOR), (0, 5));
    assert_eq!((IO_READ, IO_SENDMSG), (1, 6));
}

#[test]
fn thread_states_decode() {
    assert_eq!(ThreadState::from_raw(0), ThreadState::Running);
    assert_eq!(ThreadState::from_raw(1), ThreadState::Interruptible);
    assert_eq!(ThreadState::from_raw(2), ThreadState::Killable);
    assert_eq!(ThreadState::from_raw(3), ThreadState::Uninterruptible);
    assert_eq!(ThreadState::from_raw(4), ThreadState::Other);
    assert_eq!(ThreadState::from_raw(99), ThreadState::Other);
}
