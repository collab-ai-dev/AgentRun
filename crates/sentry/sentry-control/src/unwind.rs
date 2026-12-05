//! An `.eh_frame` unwinder for x86_64: `.eh_frame_hdr` version 1 with its binary search table,
//! CIEs and FDEs of the `z` augmentations (`R`, `P`, `L`, `S`), and the CFA operations that set
//! the CFA from `rsp` or `rbp` and the rules of `rbp` and the return address. Any expression
//! ends the walk. The tables are read in the file's addresses; registers and the stack are the
//! process's, `bias` apart. A row and a step allocate nothing and take no lock, so a signal
//! handler walks its own thread's stack with them ([`Tables::frames`] over a [`StackView`]).

use crate::elf::{Image, le};

/// DWARF's number of `rbp`.
pub const RBP: u64 = 6;
/// DWARF's number of `rsp`.
pub const RSP: u64 = 7;
/// DWARF's number of the return address.
pub const RA: u64 = 16;

const DW_EH_PE_OMIT: u8 = 0xff;
const DW_EH_PE_INDIRECT: u8 = 0x80;
/// The table encoding a binary search needs: data-relative signed 4 bytes.
const TABLE_ENCODING: u8 = 0x3b;
/// Operations a row runs at most: a bound on a looping or malformed program.
const MAX_OPS: usize = 4096;
/// Remembered states at most: a bound on a malformed program, and on the stack a row takes (a
/// signal handler on a small alternate stack finds rows).
const MAX_REMEMBERED: usize = 16;

/// An unsigned LEB128 number at `*pos`, which moves past it.
pub fn uleb(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    let mut shift = 0u32;
    loop {
        let b = *bytes.get(*pos)?;
        *pos += 1;
        if shift < 64 {
            v |= u64::from(b & 0x7f) << shift;
        }
        shift += 7;
        if b & 0x80 == 0 {
            return Some(v);
        }
        if shift > 70 {
            return None;
        }
    }
}

/// A signed LEB128 number at `*pos`, which moves past it.
pub fn sleb(bytes: &[u8], pos: &mut usize) -> Option<i64> {
    let mut v = 0i64;
    let mut shift = 0u32;
    loop {
        let b = *bytes.get(*pos)?;
        *pos += 1;
        if shift < 64 {
            v |= i64::from(b & 0x7f) << shift;
        }
        shift += 7;
        if b & 0x80 == 0 {
            if shift < 64 && b & 0x40 != 0 {
                v |= -1i64 << shift;
            }
            return Some(v);
        }
        if shift > 70 {
            return None;
        }
    }
}

/// A cursor over bytes that sit at `vaddr`.
#[derive(Clone, Copy, Debug)]
pub struct Cursor<'a> {
    pub bytes: &'a [u8],
    pub vaddr: u64,
    pub pos: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(bytes: &'a [u8], vaddr: u64) -> Cursor<'a> {
        Cursor {
            bytes,
            vaddr,
            pos: 0,
        }
    }

    fn here(&self) -> u64 {
        self.vaddr.wrapping_add(self.pos as u64)
    }

    fn int(&mut self, n: usize) -> Option<u64> {
        let v = le(self.bytes, self.pos, n)?;
        self.pos += n;
        Some(v)
    }

    fn u8(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn uleb(&mut self) -> Option<u64> {
        uleb(self.bytes, &mut self.pos)
    }

    fn sleb(&mut self) -> Option<i64> {
        sleb(self.bytes, &mut self.pos)
    }

    fn cstr(&mut self) -> Option<&'a [u8]> {
        let rest = self.bytes.get(self.pos..)?;
        let n = rest.iter().position(|&c| c == 0)?;
        self.pos += n + 1;
        Some(&rest[..n])
    }

    /// A pointer of encoding `enc`: its format in the low four bits, what it is relative to in
    /// the next three (`pcrel` to the field itself, `datarel` to `data`), and an indirection in
    /// the top bit read through `image`. Text- and function-relative and aligned pointers are
    /// not read.
    pub fn pointer(&mut self, enc: u8, data: u64, image: Option<&Image<'_>>) -> Option<u64> {
        if enc == DW_EH_PE_OMIT {
            return None;
        }
        let field = self.here();
        let raw = match enc & 0x0f {
            0x00 | 0x04 => self.int(8)?,
            0x01 => self.uleb()?,
            0x02 => self.int(2)?,
            0x03 => self.int(4)?,
            0x09 => self.sleb()? as u64,
            0x0a => self.int(2)? as u16 as i16 as i64 as u64,
            0x0b => self.int(4)? as u32 as i32 as i64 as u64,
            0x0c => self.int(8)?,
            _ => return None,
        };
        let v = match enc & 0x70 {
            0x00 => raw,
            0x10 => field.wrapping_add(raw),
            0x30 => data.wrapping_add(raw),
            _ => return None,
        };
        if enc & DW_EH_PE_INDIRECT != 0 {
            return le(image?.bytes(v, 8)?, 0, 8);
        }
        Some(v)
    }
}

/// How a register of the caller is found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rule {
    /// It keeps the callee's value.
    #[default]
    Same,
    /// It has no value.
    Undefined,
    /// It is saved at the CFA plus this.
    Offset(i64),
    /// It is the CFA plus this.
    ValOffset(i64),
    /// It is in this register of the callee.
    Register(u64),
}

/// The CFA: a register plus an offset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cfa {
    pub register: u64,
    pub offset: i64,
}

/// The row of one address: the CFA and the rules of `rbp` and the return address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub cfa: Cfa,
    pub rbp: Rule,
    pub ra: Rule,
}

impl Row {
    fn set(&mut self, register: u64, rule: Rule) {
        match register {
            RBP => self.rbp = rule,
            RA => self.ra = rule,
            _ => {}
        }
    }
}

/// Why a row was not found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// No FDE covers the address.
    NotCovered,
    /// The FDE or its CIE does not parse, or its program uses an operation this unwinder does
    /// not run.
    Malformed,
    /// The program uses a DWARF expression.
    Expression,
}

/// A common information entry.
#[derive(Clone, Copy, Debug)]
struct Cie<'a> {
    code_align: u64,
    data_align: i64,
    ra_register: u64,
    pointer_encoding: u8,
    augmented: bool,
    instructions: Cursor<'a>,
}

/// A frame description entry.
#[derive(Clone, Copy, Debug)]
struct Fde<'a> {
    cie: Cie<'a>,
    start: u64,
    end: u64,
    instructions: Cursor<'a>,
}

/// The process's registers for one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Regs {
    pub pc: u64,
    pub sp: u64,
    pub bp: Option<u64>,
}

/// The process's memory as the walk reads it: one word at an address.
pub trait Memory {
    fn word(&self, addr: u64) -> Option<u64>;
}

/// A copy of part of a stack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stack {
    pub start: u64,
    pub bytes: Vec<u8>,
}

impl Stack {
    /// The address past the copy.
    pub fn end(&self) -> u64 {
        self.start.saturating_add(self.bytes.len() as u64)
    }

    /// The copy, borrowed.
    pub fn view(&self) -> StackView<'_> {
        StackView {
            start: self.start,
            bytes: &self.bytes,
        }
    }
}

impl Memory for Stack {
    fn word(&self, addr: u64) -> Option<u64> {
        self.view().word(addr)
    }
}

/// Part of a stack as borrowed bytes: a copy, or a thread's own stack read in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackView<'a> {
    pub start: u64,
    pub bytes: &'a [u8],
}

impl Memory for StackView<'_> {
    fn word(&self, addr: u64) -> Option<u64> {
        let at = usize::try_from(addr.checked_sub(self.start)?).ok()?;
        le(self.bytes, at, 8)
    }
}

/// The return addresses of a walk, innermost first, found one step at a time with no
/// allocation.
pub struct Frames<'t, 'a, 'm> {
    tables: &'t Tables<'a>,
    regs: Regs,
    bias: u64,
    exact: bool,
    mem: &'m dyn Memory,
    ended: bool,
}

impl std::fmt::Debug for Frames<'_, '_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frames")
            .field("regs", &self.regs)
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

impl Iterator for Frames<'_, '_, '_> {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        if self.ended {
            return None;
        }
        match self.tables.step(self.regs, self.bias, self.exact, self.mem) {
            Some(next) => {
                self.regs = next;
                self.exact = false;
                Some(next.pc)
            }
            None => {
                self.ended = true;
                None
            }
        }
    }
}

/// The unwind tables of one image.
#[derive(Clone, Debug)]
pub struct Tables<'a> {
    image: Image<'a>,
    hdr: u64,
    table: Cursor<'a>,
    count: usize,
}

impl<'a> Tables<'a> {
    /// The tables whose `.eh_frame_hdr` is at `hdr` of `image`: version 1 with a binary search
    /// table of data-relative signed 4-byte entries.
    pub fn new(image: Image<'a>, hdr: u64) -> Option<Tables<'a>> {
        let mut c = Cursor::new(image.at(hdr)?, hdr);
        let version = c.u8()?;
        let frame_enc = c.u8()?;
        let count_enc = c.u8()?;
        let table_enc = c.u8()?;
        if version != 1 || table_enc != TABLE_ENCODING || count_enc == DW_EH_PE_OMIT {
            return None;
        }
        c.pointer(frame_enc, hdr, Some(&image))?;
        let count = usize::try_from(c.pointer(count_enc, hdr, Some(&image))?).ok()?;
        let table = Cursor::new(c.bytes.get(c.pos..)?, c.here());
        (table.bytes.len() / 8 >= count).then_some(Tables {
            image,
            hdr,
            table,
            count,
        })
    }

    /// The image the tables read.
    pub fn image(&self) -> &Image<'a> {
        &self.image
    }

    fn entry(&self, i: usize) -> Option<(u64, u64)> {
        let at = i.checked_mul(8)?;
        let start = le(self.table.bytes, at, 4)? as u32 as i32 as i64 as u64;
        let fde = le(self.table.bytes, at + 4, 4)? as u32 as i32 as i64 as u64;
        Some((self.hdr.wrapping_add(start), self.hdr.wrapping_add(fde)))
    }

    fn find(&self, vaddr: u64) -> Result<Fde<'a>, Stop> {
        let (mut lo, mut hi) = (0usize, self.count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let (start, _) = self.entry(mid).ok_or(Stop::Malformed)?;
            if start <= vaddr {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let i = lo.checked_sub(1).ok_or(Stop::NotCovered)?;
        let (_, at) = self.entry(i).ok_or(Stop::Malformed)?;
        let fde = self.fde(at).ok_or(Stop::Malformed)?;
        if vaddr >= fde.start && vaddr < fde.end {
            Ok(fde)
        } else {
            Err(Stop::NotCovered)
        }
    }

    /// The entry's length and the cursor of its body (past the length).
    fn entry_at(&self, vaddr: u64) -> Option<Cursor<'a>> {
        let mut c = Cursor::new(self.image.at(vaddr)?, vaddr);
        let mut len = c.int(4)?;
        if len == 0xffff_ffff {
            len = c.int(8)?;
        }
        let len = usize::try_from(len).ok()?;
        let body = c.bytes.get(c.pos..c.pos.checked_add(len)?)?;
        Some(Cursor::new(body, c.here()))
    }

    fn fde(&self, vaddr: u64) -> Option<Fde<'a>> {
        let mut c = self.entry_at(vaddr)?;
        let id_field = c.here();
        let id = c.int(4)?;
        if id == 0 {
            return None;
        }
        let cie = self.cie(id_field.wrapping_sub(id))?;
        let enc = cie.pointer_encoding;
        let start = c.pointer(enc, 0, Some(&self.image))?;
        let range = c.pointer(enc & 0x0f, 0, None)?;
        if cie.augmented {
            let skip = usize::try_from(c.uleb()?).ok()?;
            c.pos = c.pos.checked_add(skip)?;
        }
        let instructions = Cursor::new(c.bytes.get(c.pos..)?, c.here());
        Some(Fde {
            cie,
            start,
            end: start.checked_add(range)?,
            instructions,
        })
    }

    fn cie(&self, vaddr: u64) -> Option<Cie<'a>> {
        let mut c = self.entry_at(vaddr)?;
        if c.int(4)? != 0 {
            return None;
        }
        let version = c.u8()?;
        if !matches!(version, 1 | 3 | 4) {
            return None;
        }
        let augmentation = c.cstr()?;
        if version == 4 {
            // The address and segment selector sizes.
            c.pos += 2;
        }
        let code_align = c.uleb()?;
        let data_align = c.sleb()?;
        let ra_register = if version == 1 {
            u64::from(c.u8()?)
        } else {
            c.uleb()?
        };
        let mut pointer_encoding = 0u8;
        let augmented = augmentation.first() == Some(&b'z');
        if augmented {
            let len = usize::try_from(c.uleb()?).ok()?;
            let data_end = c.pos.checked_add(len)?;
            for &a in &augmentation[1..] {
                match a {
                    b'R' => pointer_encoding = c.u8()?,
                    b'L' => {
                        c.u8()?;
                    }
                    b'P' => {
                        // The personality routine: only its size matters here.
                        let enc = c.u8()?;
                        c.pointer(enc & 0x0f, 0, None)?;
                    }
                    b'S' => {}
                    _ => return None,
                }
            }
            c.pos = data_end;
        } else if !augmentation.is_empty() {
            return None;
        }
        Some(Cie {
            code_align,
            data_align,
            ra_register,
            pointer_encoding,
            augmented,
            instructions: Cursor::new(c.bytes.get(c.pos..)?, c.here()),
        })
    }

    /// The row that holds at `vaddr`.
    pub fn row(&self, vaddr: u64) -> Result<Row, Stop> {
        let fde = self.find(vaddr)?;
        let mut initial = Row::default();
        run(
            &fde.cie,
            fde.cie.instructions,
            u64::MAX,
            fde.start,
            None,
            &mut initial,
        )?;
        let mut row = initial;
        run(
            &fde.cie,
            fde.instructions,
            vaddr,
            fde.start,
            Some(&initial),
            &mut row,
        )?;
        if fde.cie.ra_register != RA {
            return Err(Stop::Malformed);
        }
        Ok(row)
    }

    /// Up to `max` return addresses of the callers of `regs`, outermost last. `exact` says
    /// whether `regs.pc` is the frame's own address (an interrupted instruction) rather than a
    /// return address, whose call is the byte before it. The walk ends where no row is found, a
    /// register it needs has no value, a word does not read, the return address is 0 or the
    /// stack does not grow.
    pub fn walk(
        &self,
        regs: Regs,
        bias: u64,
        exact: bool,
        mem: &dyn Memory,
        max: usize,
    ) -> Vec<u64> {
        self.frames(regs, bias, exact, mem).take(max).collect()
    }

    /// The return addresses [`Tables::walk`] finds, one at a time, with no allocation.
    pub fn frames<'t, 'm>(
        &'t self,
        regs: Regs,
        bias: u64,
        exact: bool,
        mem: &'m dyn Memory,
    ) -> Frames<'t, 'a, 'm> {
        Frames {
            tables: self,
            regs,
            bias,
            exact,
            mem,
            ended: false,
        }
    }

    /// The caller's registers of one frame.
    pub fn step(&self, regs: Regs, bias: u64, exact: bool, mem: &dyn Memory) -> Option<Regs> {
        let at = regs.pc.wrapping_sub(bias).wrapping_sub(u64::from(!exact));
        let row = self.row(at).ok()?;
        let base = match row.cfa.register {
            RSP => regs.sp,
            RBP => regs.bp?,
            _ => return None,
        };
        let cfa = base.wrapping_add(row.cfa.offset as u64);
        let read = |rule: Rule, now: Option<u64>| -> Option<Option<u64>> {
            Some(match rule {
                Rule::Same => now,
                Rule::Undefined => None,
                Rule::Offset(n) => Some(mem.word(cfa.wrapping_add(n as u64))?),
                Rule::ValOffset(n) => Some(cfa.wrapping_add(n as u64)),
                Rule::Register(RSP) => Some(regs.sp),
                Rule::Register(RBP) => regs.bp,
                Rule::Register(_) => None,
            })
        };
        let pc = match row.ra {
            Rule::Offset(_) => read(row.ra, None)??,
            _ => return None,
        };
        let bp = read(row.rbp, regs.bp)?;
        (pc != 0 && cfa > regs.sp).then_some(Regs { pc, sp: cfa, bp })
    }
}

/// Runs the CFA program `c` into `row` until the location passes `target`. `initial` is the
/// CIE's row, for the restore operations (`None` while the CIE's own program runs).
fn run(
    cie: &Cie<'_>,
    mut c: Cursor<'_>,
    target: u64,
    start: u64,
    initial: Option<&Row>,
    row: &mut Row,
) -> Result<(), Stop> {
    let bad = Stop::Malformed;
    let mut loc = start;
    // A fixed stack of remembered rows: a row allocates nothing.
    let mut remembered = [Row::default(); MAX_REMEMBERED];
    let mut depth = 0usize;
    let restore = |row: &mut Row, register: u64| {
        let back = initial.copied().unwrap_or_default();
        match register {
            RBP => row.rbp = back.rbp,
            RA => row.ra = back.ra,
            _ => {}
        }
    };
    let factored = |n: u64| -> Result<i64, Stop> {
        i64::try_from(n)
            .ok()
            .and_then(|n| n.checked_mul(cie.data_align))
            .ok_or(Stop::Malformed)
    };
    for _ in 0..MAX_OPS {
        let Some(op) = c.u8() else {
            return Ok(());
        };
        let advance = |loc: u64, delta: u64| loc.checked_add(delta.checked_mul(cie.code_align)?);
        let low = u64::from(op & 0x3f);
        match op >> 6 {
            1 => {
                loc = advance(loc, low).ok_or(bad)?;
                if loc > target {
                    return Ok(());
                }
                continue;
            }
            2 => {
                let n = c.uleb().ok_or(bad)?;
                row.set(low, Rule::Offset(factored(n)?));
                continue;
            }
            3 => {
                restore(row, low);
                continue;
            }
            _ => {}
        }
        match op {
            0x00 => {}
            0x01..=0x04 => {
                loc = match op {
                    0x01 => c.pointer(cie.pointer_encoding, 0, None).ok_or(bad)?,
                    0x02 => advance(loc, u64::from(c.u8().ok_or(bad)?)).ok_or(bad)?,
                    0x03 => advance(loc, c.int(2).ok_or(bad)?).ok_or(bad)?,
                    _ => advance(loc, c.int(4).ok_or(bad)?).ok_or(bad)?,
                };
                if loc > target {
                    return Ok(());
                }
            }
            0x05 => {
                let r = c.uleb().ok_or(bad)?;
                let n = c.uleb().ok_or(bad)?;
                row.set(r, Rule::Offset(factored(n)?));
            }
            0x06 => restore(row, c.uleb().ok_or(bad)?),
            0x07 => row.set(c.uleb().ok_or(bad)?, Rule::Undefined),
            0x08 => row.set(c.uleb().ok_or(bad)?, Rule::Same),
            0x09 => {
                let r = c.uleb().ok_or(bad)?;
                let from = c.uleb().ok_or(bad)?;
                row.set(r, Rule::Register(from));
            }
            0x0a => {
                *remembered.get_mut(depth).ok_or(bad)? = *row;
                depth += 1;
            }
            0x0b => {
                depth = depth.checked_sub(1).ok_or(bad)?;
                *row = remembered[depth];
            }
            0x0c => {
                row.cfa.register = c.uleb().ok_or(bad)?;
                row.cfa.offset = i64::try_from(c.uleb().ok_or(bad)?).map_err(|_| bad)?;
            }
            0x0d => row.cfa.register = c.uleb().ok_or(bad)?,
            0x0e => row.cfa.offset = i64::try_from(c.uleb().ok_or(bad)?).map_err(|_| bad)?,
            0x0f | 0x10 | 0x16 => return Err(Stop::Expression),
            0x11 => {
                let r = c.uleb().ok_or(bad)?;
                let n = c.sleb().ok_or(bad)?;
                row.set(r, Rule::Offset(n.checked_mul(cie.data_align).ok_or(bad)?));
            }
            0x12 => {
                row.cfa.register = c.uleb().ok_or(bad)?;
                let n = c.sleb().ok_or(bad)?;
                row.cfa.offset = n.checked_mul(cie.data_align).ok_or(bad)?;
            }
            0x13 => {
                let n = c.sleb().ok_or(bad)?;
                row.cfa.offset = n.checked_mul(cie.data_align).ok_or(bad)?;
            }
            0x14 => {
                let r = c.uleb().ok_or(bad)?;
                let n = c.uleb().ok_or(bad)?;
                row.set(r, Rule::ValOffset(factored(n)?));
            }
            0x15 => {
                let r = c.uleb().ok_or(bad)?;
                let n = c.sleb().ok_or(bad)?;
                row.set(
                    r,
                    Rule::ValOffset(n.checked_mul(cie.data_align).ok_or(bad)?),
                );
            }
            0x2e => {
                c.uleb().ok_or(bad)?;
            }
            0x2f => {
                let r = c.uleb().ok_or(bad)?;
                let n = c.uleb().ok_or(bad)?;
                row.set(r, Rule::Offset(factored(n)?.checked_neg().ok_or(bad)?));
            }
            _ => return Err(bad),
        }
    }
    Err(bad)
}

#[cfg(test)]
#[path = "unwind.test.rs"]
mod tests;
