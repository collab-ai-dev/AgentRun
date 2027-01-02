use super::*;
use crate::elf::{ElfFile, Segment};
use crate::testelf::{EH_AT, Func, Spec, build};

#[test]
fn every_call_form() {
    let calls: &[&[u8]] = &[
        &[0xe8, 1, 2, 3, 4],                         // call rel32
        &[0xff, 0xd0],                               // call rax
        &[0x41, 0xff, 0xd3],                         // call r11
        &[0xff, 0x10],                               // call [rax]
        &[0xff, 0x14, 0x24],                         // call [rsp]
        &[0xff, 0x14, 0x25, 1, 2, 3, 4],             // call [disp32] (SIB, no base)
        &[0xff, 0x15, 1, 2, 3, 4],                   // call [rip+disp32]
        &[0xff, 0x50, 0x08],                         // call [rax+8]
        &[0xff, 0x54, 0x24, 0x08],                   // call [rsp+8]
        &[0x41, 0xff, 0x55, 0x00],                   // call [r13+0]
        &[0xff, 0x90, 1, 2, 3, 4],                   // call [rax+disp32]
        &[0xff, 0x94, 0x24, 1, 2, 3, 4],             // call [rsp+disp32]
        &[0x42, 0xff, 0x94, 0xc8, 1, 2, 3, 4],       // call [rax+r9*8+disp32]
        &[0x3e, 0xff, 0xd0],                         // notrack call rax
        &[0x3e, 0x41, 0xff, 0x94, 0x24, 1, 2, 3, 4], // notrack call [r12+disp32]
    ];
    for c in calls {
        let mut before = vec![0x90; 4];
        before.extend_from_slice(c);
        assert!(follows_call(&before), "{c:02x?}");
    }
    let not_calls: &[&[u8]] = &[
        &[0x90, 0x90, 0x90],
        &[0xff, 0xe0],       // jmp rax
        &[0xff, 0x20],       // jmp [rax]
        &[0xff, 0xd8],       // call far (ff /3)
        &[0xe8, 1, 2, 3],    // a cut rel32
        &[0xff, 0x15, 1, 2], // a cut rip-relative call
    ];
    for c in not_calls {
        let mut before = vec![0x90; 4];
        before.extend_from_slice(c);
        assert!(!follows_call(&before), "{c:02x?}");
    }
    assert!(!follows_call(&[]));
}

fn code_bytes() -> Vec<u8> {
    let mut code = vec![0x90; 0x40];
    // A call at 0x1010 returns to 0x1015; an indirect call at 0x1020 returns to 0x1022.
    code[0x10..0x15].copy_from_slice(&[0xe8, 0, 0, 0, 0]);
    code[0x20..0x22].copy_from_slice(&[0xff, 0xd0]);
    code
}

#[test]
fn the_code_tells_a_return_address() {
    let bytes = code_bytes();
    let image = Image::new(vec![Segment {
        vaddr: 0x1000,
        bytes: &bytes,
    }]);
    let bias = 0x4000_0000;
    let code = Code::new(image, bias, vec![(bias + 0x1000, bias + 0x1040)]);
    assert!(code.after_call(bias + 0x1015));
    assert!(code.after_call(bias + 0x1022));
    assert!(!code.after_call(bias + 0x1016));
    assert!(!code.after_call(bias + 0x1001));
    // Outside the code, even where the bytes would read.
    assert!(!code.after_call(0x1015));
    assert!(!code.after_call(bias + 0x1040));
}

#[test]
fn the_scan_takes_aligned_words_after_a_call() {
    let bytes = code_bytes();
    let image = Image::new(vec![Segment {
        vaddr: 0x1000,
        bytes: &bytes,
    }]);
    let code = Code::new(image, 0, vec![(0x1000, 0x1040)]);
    let mut stack = Stack {
        start: 0x7004,
        bytes: vec![0; 0x44],
    };
    // An unaligned copy start: the scan begins at 0x7008.
    for (at, v) in [
        (0x7008u64, 0x1015u64),
        (0x7010, 0x1016),
        (0x7020, 0x1022),
        (0x7040, 0x1015),
    ] {
        let i = (at - 0x7004) as usize;
        stack.bytes[i..i + 8].copy_from_slice(&v.to_le_bytes());
    }
    assert_eq!(
        scan(&stack, &code, 64),
        vec![(0x7008, 0x1015), (0x7020, 0x1022), (0x7040, 0x1015)]
    );
    assert_eq!(scan(&stack, &code, 1), vec![(0x7008, 0x1015)]);
}

#[test]
fn a_chain_from_registers_or_from_the_first_scanned_word() {
    let mut code = vec![0x90; 0x200];
    code[0x10..0x15].copy_from_slice(&[0xe8, 0, 0, 0, 0]); // in a: returns to 0x1015
    code[0x120..0x125].copy_from_slice(&[0xe8, 0, 0, 0, 0]); // in b: returns to 0x1125
    let bytes = build(&Spec {
        code: vec![(0x1000, code)],
        funcs: vec![
            Func {
                name: "a",
                start: 0x1000,
                len: 0x40,
                program: vec![0x44, 0x0e, 0x10],
            },
            Func {
                name: "b",
                start: 0x1100,
                len: 0x40,
                program: vec![0x44, 0x0e, 0x10],
            },
            Func {
                name: "leaf",
                start: 0x1180,
                len: 0x10,
                program: vec![],
            },
        ],
        symtab: true,
        ..Spec::default()
    });
    let elf = ElfFile::parse(&bytes, "t").unwrap();
    let tables = Tables::new(elf.image(), EH_AT as u64).unwrap();
    let code = Code::new(elf.image(), 0, vec![(0x1000, 0x2000)]);
    let sp = 0x8000u64;
    let mut stack = Stack {
        start: sp,
        bytes: vec![0; 0x40],
    };
    let mut put = |at: u64, v: u64| {
        let i = (at - sp) as usize;
        stack.bytes[i..i + 8].copy_from_slice(&v.to_le_bytes());
    };
    // leaf returns into b; b's cfa is sp+8+0x10, its return into a at cfa-8; a's return is 0.
    put(sp, 0x1125);
    put(sp + 0x10, 0x1015);
    let regs = Regs {
        pc: 0x1182,
        sp,
        bp: None,
    };
    let c = chain(Some(&tables), &code, &stack, Some(regs), 64, 64);
    assert_eq!(c.frames, vec![0x1125, 0x1015]);
    assert_eq!(c.scanned, vec![0x1125, 0x1015]);
    // A pc the tables do not cover: the walk starts from the first scanned word.
    let lost = Regs { pc: 0x1500, ..regs };
    let c = chain(Some(&tables), &code, &stack, Some(lost), 64, 64);
    assert_eq!(c.frames, vec![0x1125, 0x1015]);
    // No tables: the first scanned word alone, and the scan is the best report.
    let c = chain(None, &code, &stack, Some(regs), 64, 64);
    assert_eq!(c.frames, vec![0x1125]);
    assert_eq!(c.best(), &[0x1125, 0x1015]);
    // A bound on the frames.
    let c = chain(Some(&tables), &code, &stack, Some(lost), 1, 64);
    assert_eq!(c.frames, vec![0x1125]);
}

/// A wait for a contended lock: a C function with no tables, that pushed `rbp` and uses it, was
/// called by one whose frame is found by `rbp` alone.
#[test]
fn a_caller_found_by_rbp_is_walked_past_a_function_with_no_tables() {
    let mut code = vec![0x90; 0x200];
    code[0x10..0x15].copy_from_slice(&[0xe8, 0, 0, 0, 0]); // in a: returns to 0x1015
    code[0x120..0x125].copy_from_slice(&[0xe8, 0, 0, 0, 0]); // in b: returns to 0x1125
    let func = |name, start, program| Func {
        name,
        start,
        len: 0x40,
        program,
    };
    let bytes = build(&Spec {
        code: vec![(0x1000, code)],
        funcs: vec![
            func("a", 0x1000, vec![0x44, 0x0e, 0x10]),
            // Past its `push rbp` and `mov rbp, rsp`: the CFA is rbp + 16, the caller's rbp below.
            func("b", 0x1100, vec![0x44, 0x0e, 0x10, 0x86, 0x02, 0x0d, 0x06]),
        ],
        symtab: true,
        ..Spec::default()
    });
    let elf = ElfFile::parse(&bytes, "t").unwrap();
    let tables = Tables::new(elf.image(), EH_AT as u64).unwrap();
    let code = Code::new(elf.image(), 0, vec![(0x1000, 0x2000)]);
    let sp = 0x8000u64;
    let stack_of = |saved: u64| {
        let mut stack = Stack {
            start: sp,
            bytes: vec![0; 0x80],
        };
        for (at, v) in [
            // The function with no tables: 16 bytes of its own, then what it pushed.
            (0x10, saved),
            (0x18, 0x1125),
            // b's frame, and its return into a.
            (0x40, 0),
            (0x48, 0x1015),
        ] {
            stack.bytes[at..at + 8].copy_from_slice(&u64::to_le_bytes(v));
        }
        stack
    };
    let regs = Regs {
        pc: 0x1500,
        sp,
        // Its own use of the register, which is no frame.
        bp: Some(0xca),
    };
    let walked = |stack: &Stack| {
        let c = chain(Some(&tables), &code, stack, Some(regs), 64, 64);
        let best = c.best().to_vec();
        assert_eq!(best_of(Some(&tables), &code, stack, Some(regs), 64), best);
        c.frames
    };
    assert_eq!(walked(&stack_of(sp + 0x40)), vec![0x1125, 0x1015]);
    // What lies there is no frame of this stack: a number, an address out of it, one that is not
    // aligned, one below the caller, and one whose return address follows no call.
    for saved in [0xca, 0x9000, sp + 0x41, sp + 0x10, sp + 0x50, u64::MAX - 7] {
        assert_eq!(walked(&stack_of(saved)), vec![0x1125], "{saved:#x}");
    }
}

#[test]
fn the_offsets_field_stays_within_its_bound() {
    let frames = [0x5000_1234, 0x5000_0010, 0x5003_f2a1];
    assert_eq!(
        offsets_field(&frames, 0x5000_0000, 512),
        "0x1234,0x10,0x3f2a1"
    );
    assert_eq!(offsets_field(&frames, 0x5000_0000, 11), "0x1234,0x10");
    assert_eq!(offsets_field(&frames, 0x5000_0000, 5), "");
    assert_eq!(offsets_field(&[], 0, 512), "");
}

/// The frames `best_into` writes to a buffer of `max`.
fn best_of(
    tables: Option<&Tables<'_>>,
    code: &Code<'_>,
    stack: &Stack,
    regs: Option<Regs>,
    max: usize,
) -> Vec<u64> {
    let mut out = vec![0; max];
    let n = best_into(tables, code, stack.view(), regs, &mut out);
    out.truncate(n);
    out
}

#[test]
fn the_best_frames_written_in_place_are_the_chains() {
    let mut code = vec![0x90; 0x200];
    code[0x10..0x15].copy_from_slice(&[0xe8, 0, 0, 0, 0]);
    code[0x120..0x125].copy_from_slice(&[0xe8, 0, 0, 0, 0]);
    let bytes = build(&Spec {
        code: vec![(0x1000, code)],
        funcs: vec![
            Func {
                name: "a",
                start: 0x1000,
                len: 0x40,
                program: vec![0x44, 0x0e, 0x10],
            },
            Func {
                name: "b",
                start: 0x1100,
                len: 0x40,
                program: vec![0x44, 0x0e, 0x10],
            },
            Func {
                name: "leaf",
                start: 0x1180,
                len: 0x10,
                program: vec![],
            },
        ],
        symtab: true,
        ..Spec::default()
    });
    let elf = ElfFile::parse(&bytes, "t").unwrap();
    let tables = Tables::new(elf.image(), EH_AT as u64).unwrap();
    let code = Code::new(elf.image(), 0, vec![(0x1000, 0x2000)]);
    let sp = 0x8000u64;
    let mut stack = Stack {
        start: sp,
        bytes: vec![0; 0x60],
    };
    let mut put = |at: u64, v: u64| {
        let i = (at - sp) as usize;
        stack.bytes[i..i + 8].copy_from_slice(&v.to_le_bytes());
    };
    put(sp, 0x1125);
    put(sp + 0x10, 0x1015);
    // Words past the walk's end that the scan alone finds.
    put(sp + 0x30, 0x1015);
    put(sp + 0x40, 0x1125);
    let regs = Regs {
        pc: 0x1182,
        sp,
        bp: None,
    };
    let lost = Regs { pc: 0x1500, ..regs };
    let empty = Stack {
        start: sp,
        bytes: Vec::new(),
    };
    for (t, s, r) in [
        (Some(&tables), &stack, Some(regs)),
        (Some(&tables), &stack, Some(lost)),
        (Some(&tables), &stack, None),
        (None, &stack, Some(regs)),
        (Some(&tables), &empty, Some(regs)),
    ] {
        for max in [0, 1, 2, 3, 40] {
            let want = chain(t, &code, s, r, max, max).best().to_vec();
            assert_eq!(best_of(t, &code, s, r, max), want, "{r:?} {max}");
        }
    }
    // Two walked frames say less than the four scanned words.
    assert_eq!(
        best_of(Some(&tables), &code, &stack, Some(regs), 40),
        vec![0x1125, 0x1015, 0x1015, 0x1125]
    );
}

#[test]
fn the_offsets_field_written_in_place_is_the_same() {
    let frames = [0x5000_1234, 0x5000_0000, 0x5003_f2a1, u64::MAX];
    for bound in [0, 5, 6, 11, 12, 30, 512] {
        let mut buf = vec![0u8; bound];
        let n = offsets_into(&frames, 0x5000_0000, &mut buf);
        assert_eq!(
            std::str::from_utf8(&buf[..n]).unwrap(),
            offsets_field(&frames, 0x5000_0000, bound),
            "{bound}"
        );
    }
    let mut buf = [0u8; 64];
    let n = offsets_into(&frames, 0x5000_0000, &mut buf);
    assert_eq!(&buf[..n], b"0x1234,0x0,0x3f2a1,0xffffffffafffffff");
}
