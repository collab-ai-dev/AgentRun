//! Return addresses on a stack: the words that point into the code right after a `call`
//! instruction, and the chain of frames a walk by the unwind tables makes from a thread's
//! registers or, where the tables do not cover them, from the first such word.

use crate::elf::Image;
use crate::unwind::{Regs, Stack, Tables};

/// The longest `call` form with its prefixes: a notrack prefix, a REX prefix, `ff`, a ModRM, a
/// SIB and a 4-byte displacement.
const LONGEST_CALL: usize = 9;

/// The length after the `ff` opcode of an indirect `call` (`ff /2`) whose ModRM is `modrm` and
/// whose SIB, where one follows, is `sib`; `None` where the ModRM is no `call`.
fn indirect_length(modrm: u8, sib: Option<u8>) -> Option<usize> {
    if (modrm >> 3) & 7 != 2 {
        return None;
    }
    let mode = modrm >> 6;
    let rm = modrm & 7;
    if mode == 3 {
        return Some(1);
    }
    let has_sib = rm == 4;
    let disp = match mode {
        0 if rm == 5 => 4,
        0 if has_sib && sib? & 7 == 5 => 4,
        0 => 0,
        1 => 1,
        _ => 4,
    };
    Some(1 + usize::from(has_sib) + disp)
}

/// Whether the bytes `before` (those that end right before a return address) end with a
/// `call`: `e8` with a 4-byte displacement, or `ff /2` in each ModRM form (a register, a memory
/// operand with or without SIB, 0, 1 or 4 bytes of displacement, `rip`-relative), after an
/// optional notrack (`3e`) and an optional REX prefix.
pub fn follows_call(before: &[u8]) -> bool {
    let n = before.len();
    if n >= 5 && before[n - 5] == 0xe8 {
        return true;
    }
    (2..=n.min(LONGEST_CALL)).any(|len| {
        let ins = &before[n - len..];
        let mut i = 0;
        if ins.get(i) == Some(&0x3e) {
            i += 1;
        }
        if ins.get(i).is_some_and(|b| b & 0xf0 == 0x40) {
            i += 1;
        }
        if ins.get(i) != Some(&0xff) {
            return false;
        }
        let Some(&modrm) = ins.get(i + 1) else {
            return false;
        };
        indirect_length(modrm, ins.get(i + 2).copied()) == Some(len - i - 1)
    })
}

/// An image's code as the process maps it.
#[derive(Clone, Debug)]
pub struct Code<'a> {
    image: Image<'a>,
    /// The process's address minus the file's.
    pub bias: u64,
    /// The executable ranges, in the process's addresses.
    ranges: Vec<(u64, u64)>,
}

impl<'a> Code<'a> {
    pub fn new(image: Image<'a>, bias: u64, mut ranges: Vec<(u64, u64)>) -> Code<'a> {
        ranges.sort_unstable();
        Code {
            image,
            bias,
            ranges,
        }
    }

    /// Whether `addr` lies in the code.
    pub fn holds(&self, addr: u64) -> bool {
        self.ranges.iter().any(|&(s, e)| s <= addr && addr < e)
    }

    /// Whether `addr` points into the code right after a `call` instruction.
    pub fn after_call(&self, addr: u64) -> bool {
        if !self.holds(addr) {
            return false;
        }
        let vaddr = addr.wrapping_sub(self.bias);
        (1..=LONGEST_CALL as u64).rev().any(|n| {
            vaddr
                .checked_sub(n)
                .and_then(|from| self.image.bytes(from, n as usize))
                .is_some_and(follows_call)
        })
    }
}

/// Up to `max` words of `stack` (from its start, 8-byte aligned, up) that point into the code
/// right after a `call`, each with its address.
pub fn scan(stack: &Stack, code: &Code<'_>, max: usize) -> Vec<(u64, u64)> {
    let skip = usize::try_from(stack.start.wrapping_neg() & 7).unwrap_or(0);
    stack
        .bytes
        .get(skip..)
        .unwrap_or_default()
        .chunks_exact(8)
        .enumerate()
        .filter_map(|(i, w)| {
            let word = u64::from_le_bytes(w.try_into().ok()?);
            let at = stack.start + (skip + i * 8) as u64;
            code.after_call(word).then_some((at, word))
        })
        .take(max)
        .collect()
}

/// A thread's frames: those of the walk, and the scanned words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chain {
    /// The return addresses of the walk, innermost first (with the first scanned word first
    /// where the walk started from it).
    pub frames: Vec<u64>,
    /// The scanned words.
    pub scanned: Vec<u64>,
}

impl Chain {
    /// The frames to report where a chain of fewer than 3 frames says too little: the walk's,
    /// else the scanned words.
    pub fn best(&self) -> &[u64] {
        if self.frames.len() < 3 && self.frames.len() < self.scanned.len() {
            &self.scanned
        } else {
            &self.frames
        }
    }
}

/// The chain of a thread whose stack is `stack`: a walk by `tables` from `regs` (where the
/// tables cover its `pc`), else from the first scanned word; at most `max_frames` frames and
/// `max_scan` scanned words.
pub fn chain(
    tables: Option<&Tables<'_>>,
    code: &Code<'_>,
    stack: &Stack,
    regs: Option<Regs>,
    max_frames: usize,
    max_scan: usize,
) -> Chain {
    let scanned = scan(stack, code, max_scan);
    let covered = |pc: u64| tables.is_some_and(|t| t.row(pc.wrapping_sub(code.bias)).is_ok());
    let mut frames = Vec::new();
    match (tables, regs) {
        (Some(t), Some(r)) if covered(r.pc) => {
            frames = t.walk(r, code.bias, true, stack, max_frames);
        }
        _ => {
            if let Some(&(at, word)) = scanned.first()
                && max_frames > 0
            {
                frames.push(word);
                if let Some(t) = tables {
                    // The thread's `rbp` belongs to its innermost frame, not to this one.
                    let from = Regs {
                        pc: word,
                        sp: at + 8,
                        bp: None,
                    };
                    frames.extend(t.walk(from, code.bias, false, stack, max_frames - 1));
                }
            }
        }
    }
    Chain {
        frames,
        scanned: scanned.into_iter().map(|(_, w)| w).collect(),
    }
}

/// Return addresses as offsets of the image from `base`, each `0x` and lower-case hexadecimal,
/// joined by `,` within `bound` bytes.
pub fn offsets_field(frames: &[u64], base: u64, bound: usize) -> String {
    let mut out = String::new();
    for f in frames {
        let item = format!("{:#x}", f.wrapping_sub(base));
        let extra = item.len() + usize::from(!out.is_empty());
        if out.len() + extra > bound {
            break;
        }
        if !out.is_empty() {
            out.push(',');
        }
        out.push_str(&item);
    }
    out
}

#[cfg(test)]
#[path = "scan.test.rs"]
mod tests;
