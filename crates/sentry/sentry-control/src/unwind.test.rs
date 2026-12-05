use super::*;
use crate::elf::{ElfFile, Segment};
use crate::testelf::{EH_AT, Func, Spec, build};

#[test]
fn leb128() {
    let cases: &[(&[u8], u64)] = &[
        (&[0x02], 2),
        (&[0x7f], 127),
        (&[0x80, 0x01], 128),
        (&[0xe5, 0x8e, 0x26], 624_485),
    ];
    for (bytes, want) in cases {
        let mut pos = 0;
        assert_eq!(uleb(bytes, &mut pos), Some(*want));
        assert_eq!(pos, bytes.len());
    }
    let signed: &[(&[u8], i64)] = &[
        (&[0x02], 2),
        (&[0x7e], -2),
        (&[0x7f], -1),
        (&[0xff, 0x00], 127),
        (&[0x81, 0x7f], -127),
        (&[0x80, 0x01], 128),
        (&[0xc0, 0xbb, 0x78], -123_456),
    ];
    for (bytes, want) in signed {
        let mut pos = 0;
        assert_eq!(sleb(bytes, &mut pos), Some(*want), "{bytes:?}");
    }
    let mut pos = 0;
    assert_eq!(uleb(&[0x80, 0x80], &mut pos), None);
    let mut pos = 0;
    assert_eq!(uleb(&[0xff; 12], &mut pos), None);
}

#[test]
fn pointer_encodings() {
    let read = |enc: u8, bytes: &[u8]| Cursor::new(bytes, 0x1000).pointer(enc, 0x500, None);
    assert_eq!(read(0x00, &0x1122u64.to_le_bytes()), Some(0x1122));
    assert_eq!(read(0x01, &[0xe5, 0x8e, 0x26]), Some(624_485));
    assert_eq!(read(0x02, &[0x34, 0x12]), Some(0x1234));
    assert_eq!(read(0x03, &[0x78, 0x56, 0x34, 0x12]), Some(0x1234_5678));
    assert_eq!(read(0x04, &7u64.to_le_bytes()), Some(7));
    assert_eq!(read(0x09, &[0x7f]), Some(u64::MAX));
    assert_eq!(read(0x0a, &[0xfe, 0xff]), Some((-2i64) as u64));
    assert_eq!(read(0x0b, &(-16i32).to_le_bytes()), Some((-16i64) as u64));
    assert_eq!(read(0x0c, &5u64.to_le_bytes()), Some(5));
    // pc-relative: from the field's own address.
    assert_eq!(read(0x1b, &(-16i32).to_le_bytes()), Some(0x1000 - 16));
    // data-relative: from the base given.
    assert_eq!(read(0x3b, &16i32.to_le_bytes()), Some(0x510));
    // Omitted, text- and function-relative, aligned and unknown formats are not read.
    assert_eq!(read(0xff, &[0; 8]), None);
    assert_eq!(read(0x23, &[0; 8]), None);
    assert_eq!(read(0x43, &[0; 8]), None);
    assert_eq!(read(0x0d, &[0; 8]), None);
    assert_eq!(read(0x03, &[0; 3]), None);
    // Indirect: the pointer names the word that holds the value.
    let cell = 0xdead_beefu64.to_le_bytes();
    let image = Image::new(vec![Segment {
        vaddr: 0x40,
        bytes: &cell,
    }]);
    let mut c = Cursor::new(&[0x40, 0, 0, 0], 0);
    assert_eq!(c.pointer(0x83, 0, Some(&image)), Some(0xdead_beef));
    let mut c = Cursor::new(&[0x40, 0, 0, 0], 0);
    assert_eq!(c.pointer(0x83, 0, None), None);
}

/// A function at 0x1000 of 0x20 bytes: `push rbp` (1), `mov rbp, rsp` (3), body to 0x1018,
/// then `pop rbp` at 0x1018 and `ret` at 0x1019.
fn framed() -> Vec<u8> {
    vec![
        0x41, // advance 1
        0x0e, 16, // cfa = rsp+16
        0x86, 2,    // rbp at cfa-16
        0x43, // advance 3
        0x0d, 6,    // cfa = rbp+16
        0x0a, // remember
        0x54, // advance 0x14: 0x1018
        0x0c, 7, 8,    // cfa = rsp+8 after the pop
        0x41, // advance 1: 0x1019
        0x0b, // restore
    ]
}

fn spec(funcs: Vec<Func>) -> Spec {
    Spec {
        funcs,
        symtab: true,
        ..Spec::default()
    }
}

fn tables_of(bytes: &[u8]) -> Tables<'_> {
    let elf = ElfFile::parse(bytes, "test").unwrap();
    Tables::new(elf.image(), EH_AT as u64).unwrap()
}

#[test]
fn prologue_and_epilogue_rows() {
    let bytes = build(&spec(vec![Func {
        name: "f",
        start: 0x1000,
        len: 0x20,
        program: framed(),
    }]));
    let t = tables_of(&bytes);
    let row = |at| t.row(at).unwrap();
    let cfa = |register, offset| Cfa { register, offset };
    assert_eq!(row(0x1000).cfa, cfa(RSP, 8));
    assert_eq!(row(0x1000).ra, Rule::Offset(-8));
    assert_eq!(row(0x1000).rbp, Rule::Same);
    assert_eq!(row(0x1001).cfa, cfa(RSP, 16));
    assert_eq!(row(0x1001).rbp, Rule::Offset(-16));
    assert_eq!(row(0x1003).cfa, cfa(RSP, 16));
    assert_eq!(row(0x1004).cfa, cfa(RBP, 16));
    assert_eq!(row(0x1017).cfa, cfa(RBP, 16));
    assert_eq!(row(0x1018).cfa, cfa(RSP, 8));
    // After the restore, the remembered row holds again.
    assert_eq!(row(0x1019).cfa, cfa(RBP, 16));
    assert_eq!(t.row(0x1020), Err(Stop::NotCovered));
    assert_eq!(t.row(0xfff), Err(Stop::NotCovered));
}

#[test]
fn an_expression_ends_the_rows() {
    let bytes = build(&spec(vec![Func {
        name: "plt",
        start: 0x1000,
        len: 0x10,
        program: vec![0x41, 0x0f, 2, 0x77, 8],
    }]));
    let t = tables_of(&bytes);
    assert!(t.row(0x1000).is_ok());
    assert_eq!(t.row(0x1001), Err(Stop::Expression));
}

#[test]
fn remembered_rows_are_bounded() {
    // `depth` remembers that each set a CFA offset, then as many restores, one address apart.
    let program = |depth: u8| {
        let mut p = Vec::new();
        for i in 0..depth {
            p.extend_from_slice(&[0x0e, 16 + i, 0x0a]);
        }
        p.push(0x41);
        p.extend(std::iter::repeat_n(0x0b, usize::from(depth)));
        p
    };
    let bytes = build(&spec(vec![
        Func {
            name: "deep",
            start: 0x1000,
            len: 0x10,
            program: program(16),
        },
        Func {
            name: "deeper",
            start: 0x1100,
            len: 0x10,
            program: program(17),
        },
    ]));
    let t = tables_of(&bytes);
    // After the restores, the first remembered row holds again.
    assert_eq!(
        t.row(0x1001).unwrap().cfa,
        Cfa {
            register: RSP,
            offset: 16
        }
    );
    assert_eq!(
        t.row(0x1000).unwrap().cfa,
        Cfa {
            register: RSP,
            offset: 31
        }
    );
    assert_eq!(t.row(0x1100), Err(Stop::Malformed));
}

#[test]
fn a_cie_with_a_personality_parses() {
    let mut s = spec(vec![Func {
        name: "f",
        start: 0x1000,
        len: 0x20,
        program: framed(),
    }]);
    s.personality = true;
    let bytes = build(&s);
    let t = tables_of(&bytes);
    assert_eq!(
        t.row(0x1004).unwrap().cfa,
        Cfa {
            register: RBP,
            offset: 16
        }
    );
}

#[test]
fn a_header_of_another_version_or_table_is_refused() {
    let mut bytes = build(&spec(vec![]));
    bytes[EH_AT] = 2;
    let elf = ElfFile::parse(&bytes, "test").unwrap();
    assert!(Tables::new(elf.image(), EH_AT as u64).is_none());
    let mut bytes = build(&spec(vec![]));
    bytes[EH_AT + 3] = 0x1b;
    let elf = ElfFile::parse(&bytes, "test").unwrap();
    assert!(Tables::new(elf.image(), EH_AT as u64).is_none());
}

#[test]
fn a_walk_through_three_frames() {
    // c (leaf, cfa rsp+8) is called by b (cfa rsp+0x20 past its first 4 bytes), called by a
    // (framed by rbp).
    let sub = vec![0x44, 0x0e, 0x20];
    let bytes = build(&spec(vec![
        Func {
            name: "a",
            start: 0x1000,
            len: 0x20,
            program: framed(),
        },
        Func {
            name: "b",
            start: 0x1100,
            len: 0x40,
            program: sub,
        },
        Func {
            name: "c",
            start: 0x1200,
            len: 0x10,
            program: vec![],
        },
    ]));
    let t = tables_of(&bytes);
    let bias = 0x5555_0000u64;
    let sp = 0x7000u64;
    let mut stack = Stack {
        start: sp,
        bytes: vec![0; 0x100],
    };
    let mut put = |at: u64, v: u64| {
        let i = (at - sp) as usize;
        stack.bytes[i..i + 8].copy_from_slice(&v.to_le_bytes());
    };
    // c's return address into b.
    put(sp, bias + 0x1125);
    // b's frame: cfa = sp+8+0x20; its return address into a at cfa-8.
    let b_cfa = sp + 8 + 0x20;
    put(b_cfa - 8, bias + 0x1010);
    // a's frame by rbp: rbp = a's cfa - 16, the saved rbp at cfa-16, the return at cfa-8.
    let a_rbp = b_cfa + 0x30;
    put(a_rbp, 0);
    put(a_rbp + 8, 0);
    let regs = Regs {
        pc: bias + 0x1202,
        sp,
        bp: Some(a_rbp),
    };
    let frames = t.walk(regs, bias, true, &stack, 64);
    assert_eq!(frames, vec![bias + 0x1125, bias + 0x1010]);
    // A bound on the frames.
    assert_eq!(t.walk(regs, bias, true, &stack, 1), vec![bias + 0x1125]);
    // The same frames one at a time, over the copy borrowed in place; the walk stays ended.
    let view = stack.view();
    let mut one_by_one = t.frames(regs, bias, true, &view);
    assert_eq!(one_by_one.next(), Some(bias + 0x1125));
    assert_eq!(one_by_one.next(), Some(bias + 0x1010));
    assert_eq!(one_by_one.next(), None);
    assert_eq!(one_by_one.next(), None);
    // With no rbp, a's frame cannot be found and the walk stops before it.
    let regs = Regs { bp: None, ..regs };
    let frames = t.walk(regs, bias, true, &stack, 64);
    assert_eq!(frames, vec![bias + 0x1125, bias + 0x1010]);
    assert!(
        t.step(
            Regs {
                pc: bias + 0x1010,
                sp: b_cfa,
                bp: None,
            },
            bias,
            false,
            &stack
        )
        .is_none()
    );
}

#[test]
fn the_stack_reads_words_within_its_copy() {
    let s = Stack {
        start: 0x100,
        bytes: (0..16).collect(),
    };
    assert_eq!(s.word(0x100), Some(0x0706_0504_0302_0100));
    assert_eq!(s.word(0x108), Some(0x0f0e_0d0c_0b0a_0908));
    assert_eq!(s.word(0x109), None);
    assert_eq!(s.word(0xff), None);
    assert_eq!(s.end(), 0x110);
    let v = s.view();
    assert_eq!(v.word(0x108), s.word(0x108));
    assert_eq!(v.word(0x109), None);
}
