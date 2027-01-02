//! Return addresses on a stack: the words that point into the code right after a `call`
//! instruction, and the chain of frames a walk by the unwind tables makes from a thread's
//! registers or, where the tables do not cover them, from the first such word. [`best_into`]
//! and [`offsets_into`] answer a chain's best frames and their field in caller buffers, with no
//! allocation and no lock, for a signal handler.

use crate::elf::Image;
use crate::unwind::{Memory as _, Regs, Stack, StackView, Tables};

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
    return_words(stack.view(), code).take(max).collect()
}

/// The words of `stack` (from its start, 8-byte aligned, up) that point into the code right
/// after a `call`, each with its address, found one at a time with no allocation.
pub fn return_words<'s>(
    stack: StackView<'s>,
    code: &'s Code<'_>,
) -> impl Iterator<Item = (u64, u64)> + 's {
    let skip = usize::try_from(stack.start.wrapping_neg() & 7).unwrap_or(0);
    stack
        .bytes
        .get(skip..)
        .unwrap_or_default()
        .chunks_exact(8)
        .enumerate()
        .filter_map(move |(i, w)| {
            let word = u64::from_le_bytes(w.try_into().ok()?);
            let at = stack.start + (skip + i * 8) as u64;
            code.after_call(word).then_some((at, word))
        })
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

/// The registers of the caller that the first scanned word of `stack` returns to. No table says
/// what the function below did with its caller's `rbp`: one that has a use for the register pushes
/// it first, right below the return address. The word there is taken where it names a frame of this
/// stack above the caller's `rsp` whose return address follows a `call`.
fn first_caller(stack: StackView<'_>, code: &Code<'_>) -> Option<Regs> {
    let (at, pc) = return_words(stack, code).next()?;
    let sp = at + 8;
    let is_frame = |bp: &u64| {
        let back = stack.word(bp.wrapping_add(8));
        *bp >= sp && bp.is_multiple_of(8) && back.is_some_and(|back| code.after_call(back))
    };
    let below = at.checked_sub(8).and_then(|below| stack.word(below));
    Some(Regs {
        pc,
        sp,
        bp: below.filter(is_frame),
    })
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
            if let Some(from) = first_caller(stack.view(), code)
                && max_frames > 0
            {
                frames.push(from.pc);
                if let Some(t) = tables {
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

/// The frames [`Chain::best`] answers for the chain [`chain`] makes with `out.len()` as both of
/// its bounds, written to `out` with no allocation; answers how many.
pub fn best_into(
    tables: Option<&Tables<'_>>,
    code: &Code<'_>,
    stack: StackView<'_>,
    regs: Option<Regs>,
    out: &mut [u64],
) -> usize {
    let covered = |pc: u64| tables.is_some_and(|t| t.row(pc.wrapping_sub(code.bias)).is_ok());
    let n = match (tables, regs) {
        (Some(t), Some(r)) if covered(r.pc) => fill(out, t.frames(r, code.bias, true, &stack)),
        _ => match (first_caller(stack, code), out.split_first_mut()) {
            (Some(from), Some((first, rest))) => {
                *first = from.pc;
                1 + tables.map_or(0, |t| fill(rest, t.frames(from, code.bias, false, &stack)))
            }
            _ => 0,
        },
    };
    // A chain of fewer than 3 frames says too little where the scan finds more.
    if n < 3 {
        let scanned = return_words(stack, code).take(out.len()).count();
        if n < scanned {
            return fill(out, return_words(stack, code).map(|(_, w)| w));
        }
    }
    n
}

/// Writes `frames` to `out` until either ends; answers how many.
fn fill(out: &mut [u64], frames: impl Iterator<Item = u64>) -> usize {
    let mut n = 0;
    for (slot, f) in out.iter_mut().zip(frames) {
        *slot = f;
        n += 1;
    }
    n
}

/// Return addresses as offsets of the image from `base`, each `0x` and lower-case hexadecimal,
/// joined by `,` within `bound` bytes.
pub fn offsets_field(frames: &[u64], base: u64, bound: usize) -> String {
    let mut buf = vec![0u8; bound];
    let n = offsets_into(frames, base, &mut buf);
    buf.truncate(n);
    String::from_utf8(buf).unwrap_or_default()
}

/// The field [`offsets_field`] makes, within `buf.len()` bytes, written to `buf` with no
/// allocation; answers its length.
pub fn offsets_into(frames: &[u64], base: u64, buf: &mut [u8]) -> usize {
    let mut len = 0;
    for f in frames {
        let mut item = [0u8; 18];
        let n = hex_into(f.wrapping_sub(base), &mut item);
        let comma = usize::from(len > 0);
        let Some(room) = buf.get_mut(len..len + comma + n) else {
            break;
        };
        room[..comma].copy_from_slice(&b","[..comma]);
        room[comma..].copy_from_slice(&item[..n]);
        len += comma + n;
    }
    len
}

/// `v` as `0x` and lower-case hexadecimal with no padding (`{:#x}`); answers its length.
fn hex_into(v: u64, out: &mut [u8; 18]) -> usize {
    let digits = (64 - v.leading_zeros()).div_ceil(4).max(1) as usize;
    out[0] = b'0';
    out[1] = b'x';
    for i in 0..digits {
        let nibble = (v >> (4 * (digits - 1 - i))) & 0xf;
        out[2 + i] = b"0123456789abcdef"[nibble as usize];
    }
    2 + digits
}

#[cfg(test)]
#[path = "scan.test.rs"]
mod tests;
