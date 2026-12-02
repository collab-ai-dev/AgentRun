//! Classic BPF as a tenant's seccomp filter takes it: the checker with the kernel's rules, the
//! interpreter over the call's data, and the abstract run that tells, for one call number, whether
//! a program answers the same whatever the call's arguments.
//!
//! The data a filter reads are 16 words: the call number at 0, the architecture at 4, the
//! instruction pointer at 8 (low) and 12 (high), and argument `i` at `16 + 8i` (low) and
//! `20 + 8i` (high).

use crate::platform::{Errno, SysResult};

/// The most instructions a program holds.
pub const MAX_INSNS: usize = 4096;
/// The bytes of the call's data, which a load of the length answers.
pub const DATA_LEN: u32 = 64;
/// The words of the call's data.
pub const DATA_WORDS: usize = 16;
/// Scratch memory words.
pub const MEM_WORDS: usize = 16;
/// The architecture word of every call the sentry serves: `AUDIT_ARCH_X86_64`.
pub const ARCH_X86_64: u32 = 0xc000_003e;

// Instruction classes, modes, operations and sources.
const LD: u16 = 0x00;
const LDX: u16 = 0x01;
const ST: u16 = 0x02;
const STX: u16 = 0x03;
const ALU: u16 = 0x04;
const JMP: u16 = 0x05;
const RET: u16 = 0x06;
const MISC: u16 = 0x07;
const W: u16 = 0x00;
const IMM: u16 = 0x00;
const ABS: u16 = 0x20;
const MEM: u16 = 0x60;
const LEN: u16 = 0x80;
const ADD: u16 = 0x00;
const SUB: u16 = 0x10;
const MUL: u16 = 0x20;
const DIV: u16 = 0x30;
const OR: u16 = 0x40;
const AND: u16 = 0x50;
const LSH: u16 = 0x60;
const RSH: u16 = 0x70;
const NEG: u16 = 0x80;
const XOR: u16 = 0xa0;
const JA: u16 = 0x00;
const JEQ: u16 = 0x10;
const JGT: u16 = 0x20;
const JGE: u16 = 0x30;
const JSET: u16 = 0x40;
const K: u16 = 0x00;
const X: u16 = 0x08;
const RET_A: u16 = 0x10;
const TAX: u16 = 0x00;
const TXA: u16 = 0x80;

/// One instruction: `struct sock_filter`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Insn {
    pub code: u16,
    pub jt: u8,
    pub jf: u8,
    pub k: u32,
}

impl Insn {
    pub const fn new(code: u16, jt: u8, jf: u8, k: u32) -> Insn {
        Insn { code, jt, jf, k }
    }

    /// The 8 bytes of the instruction as an application lays them out.
    pub fn to_bytes(self) -> [u8; 8] {
        let mut b = [0u8; 8];
        b[..2].copy_from_slice(&self.code.to_le_bytes());
        b[2] = self.jt;
        b[3] = self.jf;
        b[4..].copy_from_slice(&self.k.to_le_bytes());
        b
    }
}

/// The instructions of `bytes`, 8 bytes each (a trailing part is left out).
pub fn decode(bytes: &[u8]) -> Vec<Insn> {
    bytes
        .chunks_exact(8)
        .map(|c| Insn {
            code: u16::from_le_bytes([c[0], c[1]]),
            jt: c[2],
            jf: c[3],
            k: u32::from_le_bytes([c[4], c[5], c[6], c[7]]),
        })
        .collect()
}

/// Whether a code is one a seccomp filter may use. Each code of an operation on `A` comes with a
/// constant or with `X`; `MOD` and every packet load are refused.
fn allowed(code: u16) -> bool {
    matches!(
        code,
        // Loads of the data, of the length, of constants and of scratch memory; stores.
        0x20 | 0x80 | 0x81 | 0x00 | 0x01 | 0x60 | 0x61 | 0x02 | 0x03
        // Returns of a constant or of `A`.
        | 0x06 | 0x16
        // ADD, SUB, MUL, DIV, OR, AND, LSH, RSH, XOR with a constant or `X`; NEG.
        | 0x04 | 0x0c | 0x14 | 0x1c | 0x24 | 0x2c | 0x34 | 0x3c | 0x44 | 0x4c | 0x54 | 0x5c
        | 0x64 | 0x6c | 0x74 | 0x7c | 0xa4 | 0xac | 0x84
        // TAX, TXA.
        | 0x07 | 0x87
        // JA; JEQ, JGT, JGE, JSET with a constant or `X`.
        | 0x05 | 0x15 | 0x1d | 0x25 | 0x2d | 0x35 | 0x3d | 0x45 | 0x4d
    )
}

/// Checks a program as the kernel checks a seccomp filter, and turns each load of the length into
/// a load of the constant 64. Any fault answers `EINVAL`: an empty program or one longer than
/// 4,096 instructions; a code no filter may use; a load of the data at an offset of 64 or more or
/// one not a multiple of 4; a division by the constant 0; a shift by a constant of 32 or more; a
/// scratch word of 16 or more; a jump past the program's end; a last instruction that is no
/// return; a scratch word loaded on a path that did not store it.
pub fn check(prog: &mut [Insn]) -> SysResult<()> {
    let len = prog.len();
    if len == 0 || len > MAX_INSNS {
        return Err(Errno::EINVAL);
    }
    for (pc, slot) in prog.iter_mut().enumerate() {
        let i = *slot;
        if !allowed(i.code) {
            return Err(Errno::EINVAL);
        }
        let class = i.code & 0x07;
        let left = (len - pc - 1) as u64;
        let bad = match i.code {
            c if c == LD | W | ABS => i.k >= DATA_LEN || i.k & 3 != 0,
            c if c == LD | W | LEN => {
                *slot = Insn::new(LD | IMM, 0, 0, DATA_LEN);
                false
            }
            c if c == LDX | W | LEN => {
                *slot = Insn::new(LDX | IMM, 0, 0, DATA_LEN);
                false
            }
            c if c == ALU | DIV | K => i.k == 0,
            c if c == ALU | LSH | K || c == ALU | RSH | K => i.k >= 32,
            c if c == LD | MEM || c == LDX | MEM || c == ST || c == STX => {
                i.k as usize >= MEM_WORDS
            }
            c if c == JMP | JA => u64::from(i.k) >= left,
            _ if class == JMP => u64::from(i.jt) >= left || u64::from(i.jf) >= left,
            _ => false,
        };
        if bad {
            return Err(Errno::EINVAL);
        }
    }
    if prog[len - 1].code & 0x07 != RET {
        return Err(Errno::EINVAL);
    }
    check_memory(prog)
}

/// A scratch word may be loaded only after every path that reaches the load stored it.
fn check_memory(prog: &[Insn]) -> SysResult<()> {
    let mut masks = vec![u16::MAX; prog.len()];
    let mut valid: u16 = 0;
    for (pc, i) in prog.iter().enumerate() {
        valid &= masks[pc];
        let class = i.code & 0x07;
        match i.code {
            c if c == ST || c == STX => valid |= 1 << i.k,
            c if c == LD | MEM || c == LDX | MEM => {
                if valid & (1 << i.k) == 0 {
                    return Err(Errno::EINVAL);
                }
            }
            c if c == JMP | JA => {
                masks[pc + 1 + i.k as usize] &= valid;
                valid = u16::MAX;
            }
            _ if class == JMP => {
                masks[pc + 1 + usize::from(i.jt)] &= valid;
                masks[pc + 1 + usize::from(i.jf)] &= valid;
                valid = u16::MAX;
            }
            _ => {}
        }
    }
    Ok(())
}

/// The data words of a call.
pub fn data(nr: u32, rip: u64, args: &[u64; 6]) -> [u32; DATA_WORDS] {
    let mut d = [0u32; DATA_WORDS];
    d[0] = nr;
    d[1] = ARCH_X86_64;
    d[2] = rip as u32;
    d[3] = (rip >> 32) as u32;
    for (i, a) in args.iter().enumerate() {
        d[4 + 2 * i] = *a as u32;
        d[5 + 2 * i] = (*a >> 32) as u32;
    }
    d
}

/// Runs a checked program over the call's data and answers its return value. A division by an
/// `X` of 0 answers 0, shifts by `X` use its low 5 bits, and running off the end answers 0.
pub fn run(prog: &[Insn], data: &[u32; DATA_WORDS]) -> u32 {
    let (mut a, mut x) = (0u32, 0u32);
    let mut mem = [0u32; MEM_WORDS];
    let mut pc = 0usize;
    while let Some(i) = prog.get(pc) {
        pc += 1;
        let class = i.code & 0x07;
        match class {
            LD => match i.code & 0xe0 {
                ABS => a = data.get(i.k as usize / 4).copied().unwrap_or(0),
                MEM => a = mem[i.k as usize % MEM_WORDS],
                _ => a = i.k,
            },
            LDX => match i.code & 0xe0 {
                MEM => x = mem[i.k as usize % MEM_WORDS],
                _ => x = i.k,
            },
            ST => mem[i.k as usize % MEM_WORDS] = a,
            STX => mem[i.k as usize % MEM_WORDS] = x,
            ALU => {
                let v = if i.code & X != 0 { x } else { i.k };
                a = match i.code & 0xf0 {
                    ADD => a.wrapping_add(v),
                    SUB => a.wrapping_sub(v),
                    MUL => a.wrapping_mul(v),
                    DIV => match a.checked_div(v) {
                        Some(q) => q,
                        None => return 0,
                    },
                    OR => a | v,
                    AND => a & v,
                    LSH => a << (v & 31),
                    RSH => a >> (v & 31),
                    NEG => a.wrapping_neg(),
                    XOR => a ^ v,
                    _ => return 0,
                };
            }
            JMP => {
                let v = if i.code & X != 0 { x } else { i.k };
                let jump = match i.code & 0xf0 {
                    JA => {
                        pc += i.k as usize;
                        continue;
                    }
                    JEQ => a == v,
                    JGT => a > v,
                    JGE => a >= v,
                    JSET => a & v != 0,
                    _ => return 0,
                };
                pc += usize::from(if jump { i.jt } else { i.jf });
            }
            RET => return if i.code & 0x18 == RET_A { a } else { i.k },
            MISC => match i.code & 0xf8 {
                TAX => x = a,
                TXA => a = x,
                _ => return 0,
            },
            _ => return 0,
        }
    }
    0
}

/// The program's answer for call `nr` whatever the call's arguments and instruction pointer, when
/// a run that knows only the number and the architecture decides it; `None` when the program
/// reads any other word, uses `X` or scratch memory, or stores.
pub fn constant_answer(prog: &[Insn], nr: u32) -> Option<u32> {
    let mut a = 0u32;
    let mut pc = 0usize;
    while let Some(i) = prog.get(pc) {
        pc += 1;
        match i.code & 0x07 {
            LD => match i.code & 0xe0 {
                ABS => {
                    a = match i.k {
                        0 => nr,
                        4 => ARCH_X86_64,
                        _ => return None,
                    }
                }
                IMM => a = i.k,
                _ => return None,
            },
            ALU => {
                if i.code & X != 0 {
                    return None;
                }
                a = match i.code & 0xf0 {
                    ADD => a.wrapping_add(i.k),
                    SUB => a.wrapping_sub(i.k),
                    MUL => a.wrapping_mul(i.k),
                    DIV => a.checked_div(i.k)?,
                    OR => a | i.k,
                    AND => a & i.k,
                    LSH => a << (i.k & 31),
                    RSH => a >> (i.k & 31),
                    NEG => a.wrapping_neg(),
                    XOR => a ^ i.k,
                    _ => return None,
                };
            }
            JMP => {
                if i.code & X != 0 {
                    return None;
                }
                let jump = match i.code & 0xf0 {
                    JA => {
                        pc += i.k as usize;
                        continue;
                    }
                    JEQ => a == i.k,
                    JGT => a > i.k,
                    JGE => a >= i.k,
                    JSET => a & i.k != 0,
                    _ => return None,
                };
                pc += usize::from(if jump { i.jt } else { i.jf });
            }
            RET => return Some(if i.code & 0x18 == RET_A { a } else { i.k }),
            _ => return None,
        }
    }
    Some(0)
}

/// Instruction makers for tests and for the sentry's own programs.
pub mod insn {
    use super::Insn;

    /// `RET` of a constant.
    pub const fn ret(k: u32) -> Insn {
        Insn::new(0x06, 0, 0, k)
    }
    /// `RET A`.
    pub const fn ret_a() -> Insn {
        Insn::new(0x16, 0, 0, 0)
    }
    /// `LD|W|ABS` of the data word at byte `k`.
    pub const fn load(k: u32) -> Insn {
        Insn::new(0x20, 0, 0, k)
    }
    /// `JEQ` with a constant.
    pub const fn jeq(k: u32, jt: u8, jf: u8) -> Insn {
        Insn::new(0x15, jt, jf, k)
    }
    /// An operation on `A` with a constant (`op` one of the `BPF_ALU` operations).
    pub const fn alu(op: u16, k: u32) -> Insn {
        Insn::new(0x04 | op, 0, 0, k)
    }
}

#[cfg(test)]
#[path = "bpf.test.rs"]
mod tests;
