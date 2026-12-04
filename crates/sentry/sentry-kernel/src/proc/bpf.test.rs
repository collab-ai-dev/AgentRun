use super::insn::{alu, jeq, load, ret, ret_a};
use super::*;

const ALLOW: u32 = 0x7fff_0000;
const KILL: u32 = 0;

fn checked(mut p: Vec<Insn>) -> Vec<Insn> {
    check(&mut p).unwrap_or_else(|e| panic!("a good program refused: {e}"));
    p
}

fn refused(mut p: Vec<Insn>) {
    assert_eq!(check(&mut p), Err(Errno::EINVAL), "{p:?}");
}

fn call(nr: u32, args: [u64; 6]) -> [u32; DATA_WORDS] {
    data(nr, 0x7f00_1234_5678, &args)
}

#[test]
fn bytes_decode_little_endian() {
    let i = Insn::new(0x15, 3, 4, 0x1122_3344);
    assert_eq!(decode(&i.to_bytes()), vec![i]);
    assert_eq!(decode(&[0u8; 12]).len(), 1);
}

#[test]
fn good_programs_pass_the_checker() {
    checked(vec![ret(ALLOW)]);
    checked(vec![load(0), jeq(39, 0, 1), ret(KILL), ret(ALLOW)]);
    // Every word of the data may be loaded.
    for k in (0..64).step_by(4) {
        checked(vec![load(k), ret_a()]);
    }
    // A store before a load on every path.
    checked(vec![
        Insn::new(0x00, 0, 0, 5),
        Insn::new(0x02, 0, 0, 3),
        Insn::new(0x60, 0, 0, 3),
        ret_a(),
    ]);
    checked(vec![ret(ALLOW); MAX_INSNS]);
}

#[test]
fn the_length_loads_become_the_constant_64() {
    let p = checked(vec![
        Insn::new(0x80, 0, 0, 0),
        Insn::new(0x81, 0, 0, 0),
        ret_a(),
    ]);
    assert_eq!(p[0], Insn::new(0x00, 0, 0, 64));
    assert_eq!(p[1], Insn::new(0x01, 0, 0, 64));
    assert_eq!(run(&p, &call(0, [0; 6])), 64);
}

#[test]
fn bad_programs_are_refused() {
    refused(Vec::new());
    refused(vec![ret(ALLOW); MAX_INSNS + 1]);
    // MOD, packet loads, an indexed load, `RET X`.
    refused(vec![alu(0x90, 3), ret(ALLOW)]);
    refused(vec![Insn::new(0x28, 0, 0, 0), ret(ALLOW)]);
    refused(vec![Insn::new(0x30, 0, 0, 0), ret(ALLOW)]);
    refused(vec![Insn::new(0x40, 0, 0, 0), ret(ALLOW)]);
    refused(vec![Insn::new(0x0e, 0, 0, 0)]);
    // A data load past the data or not a multiple of 4.
    refused(vec![load(64), ret(ALLOW)]);
    refused(vec![load(2), ret(ALLOW)]);
    // A division by the constant 0; shifts by 32 or more.
    refused(vec![alu(0x30, 0), ret(ALLOW)]);
    refused(vec![alu(0x60, 32), ret(ALLOW)]);
    refused(vec![alu(0x70, 33), ret(ALLOW)]);
    // A scratch word past 15.
    refused(vec![Insn::new(0x02, 0, 0, 16), ret(ALLOW)]);
    // Jumps past the end.
    refused(vec![Insn::new(0x05, 0, 0, 1), ret(ALLOW)]);
    refused(vec![jeq(1, 1, 0), ret(ALLOW)]);
    refused(vec![jeq(1, 0, 1), ret(ALLOW)]);
    // The last instruction is no return.
    refused(vec![ret(ALLOW), load(0)]);
    // A load of a scratch word no path stored, and one only one path stored.
    refused(vec![Insn::new(0x60, 0, 0, 0), ret_a()]);
    refused(vec![
        load(0),
        jeq(1, 0, 1),
        Insn::new(0x02, 0, 0, 2),
        Insn::new(0x61, 0, 0, 2),
        ret_a(),
    ]);
}

#[test]
fn a_shift_by_a_constant_of_32_or_more_is_refused_below_it_taken() {
    refused(vec![alu(0x60, 32), ret(ALLOW)]);
    let p = checked(vec![Insn::new(0x00, 0, 0, 1), alu(0x60, 31), ret_a()]);
    assert_eq!(run(&p, &call(0, [0; 6])), 1 << 31);
}

#[test]
fn the_data_words() {
    let d = call(59, [0x1_0000_0002, 3, 4, 5, 6, 0xffff_ffff_0000_0007]);
    assert_eq!(d[0], 59);
    assert_eq!(d[1], ARCH_X86_64);
    assert_eq!((d[2], d[3]), (0x1234_5678, 0x7f00));
    assert_eq!((d[4], d[5]), (2, 1));
    assert_eq!((d[14], d[15]), (7, 0xffff_ffff));
    // Each word through a load.
    for k in 0..16u32 {
        let p = checked(vec![load(k * 4), ret_a()]);
        assert_eq!(run(&p, &d), d[k as usize]);
    }
}

#[test]
fn an_architecture_and_number_denial() {
    let p = checked(vec![
        load(4),
        jeq(ARCH_X86_64, 1, 0),
        ret(0x8000_0000),
        load(0),
        jeq(101, 0, 1),
        ret(0x0005_0000 | 1),
        ret(ALLOW),
    ]);
    assert_eq!(run(&p, &call(101, [0; 6])), 0x0005_0001);
    assert_eq!(run(&p, &call(39, [0; 6])), ALLOW);
    assert_eq!(constant_answer(&p, 101), Some(0x0005_0001));
    assert_eq!(constant_answer(&p, 39), Some(ALLOW));
}

#[test]
fn arithmetic_and_jumps() {
    // A = arg0 low; X = 3; A = A * X + 1; RET A.
    let p = checked(vec![
        load(16),
        Insn::new(0x01, 0, 0, 3),
        Insn::new(0x2c, 0, 0, 0),
        alu(0x00, 1),
        ret_a(),
    ]);
    assert_eq!(run(&p, &call(0, [5, 0, 0, 0, 0, 0])), 16);
    // SUB, AND, OR, XOR, NEG, RSH by a constant; TAX and TXA.
    let p = checked(vec![
        Insn::new(0x00, 0, 0, 0xf0),
        alu(0x10, 0x10),
        alu(0x50, 0x60),
        alu(0x40, 0x01),
        alu(0xa0, 0x03),
        Insn::new(0x07, 0, 0, 0),
        Insn::new(0x00, 0, 0, 0),
        Insn::new(0x87, 0, 0, 0),
        Insn::new(0x84, 0, 0, 0),
        alu(0x70, 28),
        ret_a(),
    ]);
    // ((0xf0 - 0x10) & 0x60 | 1) ^ 3 = 0x62; negated is 0xffff_ff9e; shifted right 28 is 0xf.
    assert_eq!(run(&p, &call(0, [0; 6])), 0xf);
    // JGT, JGE and JSET with a constant and with `X`.
    let p = checked(vec![
        load(16),
        Insn::new(0x25, 0, 1, 10),
        ret(1),
        Insn::new(0x35, 0, 1, 10),
        ret(2),
        Insn::new(0x45, 0, 1, 4),
        ret(3),
        Insn::new(0x01, 0, 0, 1),
        Insn::new(0x4d, 0, 1, 0),
        ret(4),
        ret(5),
    ]);
    assert_eq!(run(&p, &call(0, [11, 0, 0, 0, 0, 0])), 1);
    assert_eq!(run(&p, &call(0, [10, 0, 0, 0, 0, 0])), 2);
    assert_eq!(run(&p, &call(0, [4, 0, 0, 0, 0, 0])), 3);
    assert_eq!(run(&p, &call(0, [1, 0, 0, 0, 0, 0])), 4);
    assert_eq!(run(&p, &call(0, [2, 0, 0, 0, 0, 0])), 5);
    // JA over a return.
    let p = checked(vec![Insn::new(0x05, 0, 0, 1), ret(1), ret(2)]);
    assert_eq!(run(&p, &call(0, [0; 6])), 2);
}

#[test]
fn a_division_by_an_x_of_0_answers_0() {
    let p = checked(vec![
        Insn::new(0x00, 0, 0, 7),
        Insn::new(0x01, 0, 0, 0),
        Insn::new(0x3c, 0, 0, 0),
        ret(ALLOW),
    ]);
    assert_eq!(run(&p, &call(0, [0; 6])), 0);
    let p = checked(vec![
        Insn::new(0x00, 0, 0, 7),
        Insn::new(0x01, 0, 0, 2),
        Insn::new(0x3c, 0, 0, 0),
        ret_a(),
    ]);
    assert_eq!(run(&p, &call(0, [0; 6])), 3);
}

#[test]
fn a_shift_by_x_uses_5_bits() {
    let p = checked(vec![
        Insn::new(0x00, 0, 0, 1),
        Insn::new(0x01, 0, 0, 33),
        Insn::new(0x6c, 0, 0, 0),
        ret_a(),
    ]);
    assert_eq!(run(&p, &call(0, [0; 6])), 2);
    let p = checked(vec![
        Insn::new(0x00, 0, 0, 8),
        Insn::new(0x01, 0, 0, 35),
        Insn::new(0x7c, 0, 0, 0),
        ret_a(),
    ]);
    assert_eq!(run(&p, &call(0, [0; 6])), 1);
}

#[test]
fn scratch_memory_holds_its_words() {
    let p = checked(vec![
        load(16),
        Insn::new(0x02, 0, 0, 15),
        Insn::new(0x01, 0, 0, 9),
        Insn::new(0x03, 0, 0, 0),
        Insn::new(0x60, 0, 0, 0),
        Insn::new(0x61, 0, 0, 15),
        Insn::new(0x0c, 0, 0, 0),
        ret_a(),
    ]);
    assert_eq!(run(&p, &call(0, [100, 0, 0, 0, 0, 0])), 109);
}

#[test]
fn the_constant_answer_knows_the_number_and_the_architecture_alone() {
    // Reads an argument for 59 only.
    let p = checked(vec![
        load(0),
        jeq(59, 0, 3),
        load(16),
        jeq(0, 1, 0),
        ret(KILL),
        ret(ALLOW),
    ]);
    assert_eq!(constant_answer(&p, 59), None);
    assert_eq!(constant_answer(&p, 0), Some(ALLOW));
    // The instruction pointer, `X` and scratch memory are unknown.
    let rip = checked(vec![load(8), ret_a()]);
    assert_eq!(constant_answer(&rip, 0), None);
    let x = checked(vec![Insn::new(0x01, 0, 0, 0), ret(ALLOW)]);
    assert_eq!(constant_answer(&x, 0), None);
    let mem = checked(vec![Insn::new(0x02, 0, 0, 0), ret(ALLOW)]);
    assert_eq!(constant_answer(&mem, 0), None);
    // Arithmetic on the number is known.
    let p = checked(vec![
        load(0),
        alu(0x50, 1),
        jeq(1, 0, 1),
        ret(KILL),
        ret(ALLOW),
    ]);
    assert_eq!(constant_answer(&p, 3), Some(KILL));
    assert_eq!(constant_answer(&p, 4), Some(ALLOW));
}
