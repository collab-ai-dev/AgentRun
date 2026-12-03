use agentrun_aspace_sys::copies::ArgSource;

use super::*;

#[test]
fn each_call_has_one_row_and_a_described_number() {
    let mut seen = std::collections::BTreeSet::new();
    for &(nr, first, _) in TABLE {
        assert!(nr < DESCRIBED_CALLS, "call {nr}");
        assert!(seen.insert(nr), "call {nr} twice");
        assert!(first.is_some(), "call {nr} copies nothing");
    }
}

#[test]
fn rows_name_what_the_calls_read() {
    // openat: its path, the second argument.
    assert_eq!(descriptor(257).copies(), [Some(ArgCopy::string(1)), None]);
    // rename: both paths.
    assert_eq!(
        descriptor(82).copies(),
        [Some(ArgCopy::string(0)), Some(ArgCopy::string(1))]
    );
    // select: 128 bytes of the read set and 16 of the timeout.
    let [set, timeout] = descriptor(23).copies();
    assert_eq!(set.and_then(|c| c.kind.fixed_bytes()), Some(128));
    assert_eq!(timeout.and_then(|c| c.kind.fixed_bytes()), Some(16));
    // rt_sigreturn: 512 bytes at the stack pointer.
    let [frame, _] = descriptor(15).copies();
    assert_eq!(frame.map(|c| c.source), Some(ArgSource::Stack));
    assert_eq!(frame.and_then(|c| c.kind.fixed_bytes()), Some(512));
    // connect: as many bytes as its length says.
    assert_eq!(
        descriptor(42).copies()[0].map(|c| c.kind),
        Some(CopyKind::Sized)
    );
    // accept and ioctl read nothing before a wait or through a number: no row.
    assert_eq!(descriptor(43), CopyDescriptor::NONE);
    assert_eq!(descriptor(16), CopyDescriptor::NONE);
    assert_eq!(descriptor(600), CopyDescriptor::NONE);
}

#[test]
fn answered_calls_have_no_row() {
    for nr in [39u64, 186, 24, 202, 0, 1, 8, 5, 17] {
        assert_eq!(descriptor(nr), CopyDescriptor::NONE, "call {nr}");
    }
}
