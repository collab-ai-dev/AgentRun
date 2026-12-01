//! Classic BPF as seccomp runs it: the instructions the sentry's programs use, a builder with
//! forward labels whose every jump is checked to fit, and an interpreter over `seccomp_data`
//! that the tests and the start's own check run.

use std::fmt;

/// One `sock_filter` entry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Insn {
    pub code: u16,
    pub jt: u8,
    pub jf: u8,
    pub k: u32,
}

impl fmt::Debug for Insn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{{{:#06x}, {}, {}, {:#x}}}",
            self.code, self.jt, self.jf, self.k
        )
    }
}

impl Insn {
    /// The 8 bytes of the entry, as the kernel reads it.
    pub fn to_bytes(self) -> [u8; 8] {
        let mut b = [0u8; 8];
        b[..2].copy_from_slice(&self.code.to_ne_bytes());
        b[2] = self.jt;
        b[3] = self.jf;
        b[4..].copy_from_slice(&self.k.to_ne_bytes());
        b
    }
}

/// `BPF_LD | BPF_W | BPF_ABS`.
pub const LD_ABS: u16 = 0x20;
/// `BPF_JMP | BPF_JA`.
pub const JA: u16 = 0x05;
/// `BPF_JMP | BPF_JEQ | BPF_K`.
pub const JEQ: u16 = 0x15;
/// `BPF_JMP | BPF_JGT | BPF_K`.
pub const JGT: u16 = 0x25;
/// `BPF_JMP | BPF_JGE | BPF_K`.
pub const JGE: u16 = 0x35;
/// `BPF_JMP | BPF_JSET | BPF_K`.
pub const JSET: u16 = 0x45;
/// `BPF_ALU | BPF_AND | BPF_K`.
pub const AND: u16 = 0x54;
/// `BPF_RET | BPF_K`.
pub const RET: u16 = 0x06;

/// `SECCOMP_RET_ALLOW`.
pub const ALLOW: u32 = 0x7fff_0000;
/// `SECCOMP_RET_KILL_PROCESS`.
pub const KILL_PROCESS: u32 = 0x8000_0000;
/// `SECCOMP_RET_TRAP`.
pub const TRAP: u32 = 0x0003_0000;
/// `SECCOMP_RET_ERRNO`.
pub const ERRNO: u32 = 0x0005_0000;
/// `ENOSYS`.
pub const ENOSYS: u32 = 38;
/// `AUDIT_ARCH_X86_64`.
pub const ARCH_X86_64: u32 = 0xC000_003E;
/// The x32 bit of a call number.
pub const X32_BIT: u32 = 0x4000_0000;

/// Offsets of `seccomp_data`.
pub const OFF_NR: u32 = 0;
pub const OFF_ARCH: u32 = 4;
pub const OFF_IP_LO: u32 = 8;
pub const OFF_IP_HI: u32 = 12;

/// The offset of argument `i`'s low word.
pub const fn off_arg(i: u32) -> u32 {
    16 + 8 * i
}

/// A place in a program a jump may name before it is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label(usize);

/// Where a conditional jump goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// The next instruction.
    Next,
    Label(Label),
}

#[derive(Clone, Copy, Debug)]
enum Pending {
    Done(Insn),
    Cond { code: u16, k: u32, jt: To, jf: To },
    Ja(Label),
}

/// A jump that does not fit its field: the program cannot be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooFar {
    /// The instruction's index.
    pub at: usize,
    /// The distance it needed.
    pub distance: usize,
}

/// A program under construction.
#[derive(Debug, Default)]
pub struct Builder {
    insns: Vec<Pending>,
    labels: Vec<Option<usize>>,
}

impl Builder {
    pub fn new() -> Builder {
        Builder::default()
    }

    /// The index of the next instruction.
    pub fn here(&self) -> usize {
        self.insns.len()
    }

    /// A new label, placed later with [`Builder::place`].
    pub fn label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() - 1)
    }

    /// Places a label at the next instruction.
    pub fn place(&mut self, l: Label) {
        if let Some(slot) = self.labels.get_mut(l.0) {
            *slot = Some(self.insns.len());
        }
    }

    pub fn load(&mut self, offset: u32) {
        self.insns.push(Pending::Done(Insn {
            code: LD_ABS,
            jt: 0,
            jf: 0,
            k: offset,
        }));
    }

    pub fn and(&mut self, mask: u32) {
        self.insns.push(Pending::Done(Insn {
            code: AND,
            jt: 0,
            jf: 0,
            k: mask,
        }));
    }

    pub fn ret(&mut self, verdict: u32) {
        self.insns.push(Pending::Done(Insn {
            code: RET,
            jt: 0,
            jf: 0,
            k: verdict,
        }));
    }

    /// A conditional jump: `code` one of `JEQ`, `JGT`, `JGE`, `JSET`.
    pub fn jump(&mut self, code: u16, k: u32, jt: To, jf: To) {
        self.insns.push(Pending::Cond { code, k, jt, jf });
    }

    /// An unconditional jump, whose 32-bit offset reaches any label.
    pub fn ja(&mut self, to: Label) {
        self.insns.push(Pending::Ja(to));
    }

    /// The program, with every label resolved; a conditional jump past 255 instructions, a
    /// label never placed or a backward jump is refused.
    pub fn build(self) -> Result<Vec<Insn>, TooFar> {
        let resolve = |at: usize, to: To| -> Result<u8, TooFar> {
            match to {
                To::Next => Ok(0),
                To::Label(l) => {
                    let target = self
                        .labels
                        .get(l.0)
                        .copied()
                        .flatten()
                        .ok_or(TooFar { at, distance: 0 })?;
                    let distance = target
                        .checked_sub(at + 1)
                        .ok_or(TooFar { at, distance: 0 })?;
                    u8::try_from(distance).map_err(|_| TooFar { at, distance })
                }
            }
        };
        let mut out = Vec::with_capacity(self.insns.len());
        for (at, p) in self.insns.iter().enumerate() {
            out.push(match *p {
                Pending::Done(i) => i,
                Pending::Cond { code, k, jt, jf } => Insn {
                    code,
                    jt: resolve(at, jt)?,
                    jf: resolve(at, jf)?,
                    k,
                },
                Pending::Ja(l) => {
                    let target = self
                        .labels
                        .get(l.0)
                        .copied()
                        .flatten()
                        .ok_or(TooFar { at, distance: 0 })?;
                    let distance = target
                        .checked_sub(at + 1)
                        .ok_or(TooFar { at, distance: 0 })?;
                    Insn {
                        code: JA,
                        jt: 0,
                        jf: 0,
                        k: u32::try_from(distance).map_err(|_| TooFar { at, distance })?,
                    }
                }
            });
        }
        Ok(out)
    }
}

/// The bytes of a program, as `sock_fprog` points to them.
pub fn to_bytes(program: &[Insn]) -> Vec<u8> {
    program.iter().flat_map(|i| i.to_bytes()).collect()
}

/// One `seccomp_data`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Data {
    pub nr: u32,
    pub arch: u32,
    pub ip: u64,
    pub args: [u64; 6],
}

impl Data {
    /// A call of x86_64 from `ip`.
    pub fn call(nr: u32, ip: u64, args: [u64; 6]) -> Data {
        Data {
            nr,
            arch: ARCH_X86_64,
            ip,
            args,
        }
    }

    fn word(&self, offset: u32) -> Option<u32> {
        let w = |v: u64, hi: bool| if hi { (v >> 32) as u32 } else { v as u32 };
        match offset {
            OFF_NR => Some(self.nr),
            OFF_ARCH => Some(self.arch),
            OFF_IP_LO => Some(w(self.ip, false)),
            OFF_IP_HI => Some(w(self.ip, true)),
            16..=63 if offset.is_multiple_of(4) => {
                let i = ((offset - 16) / 8) as usize;
                Some(w(self.args[i], (offset - 16) % 8 == 4))
            }
            _ => None,
        }
    }
}

/// What a run of a program found: its verdict and the instructions it executed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub verdict: u32,
    pub steps: usize,
}

/// Runs a program over `data` as the kernel does; `None` for a program that falls off its end,
/// jumps out of it or loads outside `seccomp_data`.
pub fn run(program: &[Insn], data: &Data) -> Option<Run> {
    let mut pc = 0usize;
    let mut acc = 0u32;
    let mut steps = 0usize;
    loop {
        let insn = program.get(pc)?;
        steps += 1;
        let mut next = pc + 1;
        match insn.code {
            LD_ABS => acc = data.word(insn.k)?,
            AND => acc &= insn.k,
            RET => {
                return Some(Run {
                    verdict: insn.k,
                    steps,
                });
            }
            JA => next = pc + 1 + insn.k as usize,
            JEQ | JGT | JGE | JSET => {
                let taken = match insn.code {
                    JEQ => acc == insn.k,
                    JGT => acc > insn.k,
                    JGE => acc >= insn.k,
                    _ => acc & insn.k != 0,
                };
                next = pc + 1 + usize::from(if taken { insn.jt } else { insn.jf });
            }
            _ => return None,
        }
        pc = next;
    }
}

/// Whether every jump of a program lands inside it and the program ends in a return.
pub fn jumps_land_inside(program: &[Insn]) -> bool {
    let n = program.len();
    program.iter().enumerate().all(|(at, i)| match i.code {
        JA => at + 1 + (i.k as usize) < n,
        JEQ | JGT | JGE | JSET => at + 1 + usize::from(i.jt) < n && at + 1 + usize::from(i.jf) < n,
        _ => true,
    }) && program.last().is_some_and(|i| i.code == RET)
}

#[cfg(test)]
#[path = "bpf.test.rs"]
mod tests;
