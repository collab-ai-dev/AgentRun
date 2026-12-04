use super::*;

#[test]
fn bytes_round_trip() {
    let cases = [
        ArgCopy::string(0),
        ArgCopy::string(5),
        ArgCopy::fixed(1, 0),
        ArgCopy::fixed(2, MAX_SIZE_CLASS),
        ArgCopy::sized(1),
        ArgCopy::stack(6),
        ArgCopy {
            source: ArgSource::Arg(3),
            kind: CopyKind::None,
        },
    ];
    for copy in cases {
        assert_eq!(ArgCopy::decode(copy.encode()), Some(copy), "{copy:?}");
    }
    assert_eq!(ArgCopy::decode(0), None);
    assert_eq!(ArgCopy::string(0).encode(), 1);
    assert_eq!(ArgCopy::fixed(1, 2).encode(), 2 | (1 << 3) | (2 << 5));
    assert_eq!(ArgCopy::sized(1).encode(), 2 | (2 << 3));
    assert_eq!(ArgCopy::stack(6).encode(), 7 | (1 << 3) | (6 << 5));
    assert_eq!(CopyKind::Fixed { class: 2 }.fixed_bytes(), Some(32));
    assert_eq!(CopyKind::Fixed { class: 6 }.fixed_bytes(), Some(512));
    assert_eq!(CopyKind::String.fixed_bytes(), None);
}

#[test]
fn answer_marks() {
    assert_eq!(AnswerKind::File.mark(), 0x57);
    assert_eq!(AnswerKind::Futex.mark(), 0x4f);
    assert_eq!(AnswerKind::Yield.mark(), 0x47);
    assert_eq!(AnswerKind::Slot(0).mark(), 0x07);
    assert_eq!(AnswerKind::Slot(1).mark(), 0x0f);
    assert_eq!(CopyDescriptor::answered(None, AnswerKind::File).0, 0x5700);
    assert_eq!(CopyDescriptor::answered(None, AnswerKind::Futex).0, 0x4f00);
    for k in 0..32u8 {
        assert_eq!(AnswerKind::from_kind(k).kind(), k);
    }
    assert_eq!(AnswerKind::from_kind(11), AnswerKind::None(11));
}

#[test]
fn the_stopping_rules() {
    let both = CopyDescriptor::new(Some(ArgCopy::string(0)), Some(ArgCopy::fixed(1, 1)));
    assert_eq!(
        both.copies(),
        [Some(ArgCopy::string(0)), Some(ArgCopy::fixed(1, 1))]
    );
    assert_eq!(both.processed(4), 2);
    assert_eq!(both.answer(), None);
    // A call number of 512 or more processes none.
    assert_eq!(both.processed(512), 0);
    // A low byte of 0 ends the list, whatever the high byte holds.
    let ended = CopyDescriptor(u16::from(ArgCopy::string(1).encode()) << 8);
    assert_eq!(ended.copies(), [None, None]);
    assert_eq!(ended.processed(1), 0);
    // A high byte that marks an answer is no argument.
    let read = CopyDescriptor::answered(Some(ArgCopy::fixed(1, 0)), AnswerKind::File);
    assert_eq!(read.copies(), [Some(ArgCopy::fixed(1, 0)), None]);
    assert_eq!(read.processed(0), 1);
    assert_eq!(read.answer(), Some(AnswerKind::File));
    // The stack index is valid in the low byte only.
    let stack_high = CopyDescriptor::new(Some(ArgCopy::string(0)), Some(ArgCopy::stack(2)));
    assert_eq!(stack_high.copies(), [Some(ArgCopy::string(0)), None]);
    assert_eq!(
        CopyDescriptor::new(None, Some(ArgCopy::string(0))),
        CopyDescriptor::NONE
    );
}

#[test]
fn the_room_advances_by_eight() {
    assert_eq!(copy_advance(0), 8);
    assert_eq!(copy_advance(7), 8);
    assert_eq!(copy_advance(8), 16);
    assert_eq!(copy_advance(255), 256);
    assert_eq!(copy_advance(256), 264);
    assert_eq!(SIZED_MAX, 256);
    assert_eq!(MIN_COPY_ADDR, 4096);
}
