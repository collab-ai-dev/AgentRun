//! The ELF parse and the load of a program's or an interpreter's segments into a new image.

use std::sync::Arc;

use crate::mm::record::{
    AddressMap, Backing, MapFile, Mapping, PAGE, PROT_EXEC, PROT_READ, PROT_WRITE, USER_TOP,
    page_down, page_up,
};
use crate::mm::{SpaceMap, SpaceMm};
use crate::platform::{Errno, SysResult};

pub const ELF_MAGIC: [u8; 4] = *b"\x7fELF";
pub const ET_EXEC: u16 = 2;
pub const ET_DYN: u16 = 3;
pub const EM_X86_64: u16 = 62;
pub const PT_LOAD: u32 = 1;
pub const PT_INTERP: u32 = 3;
pub const PT_GNU_STACK: u32 = 0x6474_e551;
pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;
/// The size of one program header.
pub const PHENT: u64 = 56;
/// The most bytes of program headers.
pub const PH_MAX: u64 = 4096;

/// One program header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Phdr {
    pub kind: u32,
    pub flags: u32,
    pub offset: u64,
    pub vaddr: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub align: u64,
}

impl Phdr {
    /// The protection of a segment.
    pub const fn prot(&self) -> u32 {
        let mut p = 0;
        if self.flags & PF_R != 0 {
            p |= PROT_READ;
        }
        if self.flags & PF_W != 0 {
            p |= PROT_WRITE;
        }
        if self.flags & PF_X != 0 {
            p |= PROT_EXEC;
        }
        p
    }

    fn parse(b: &[u8]) -> Phdr {
        Phdr {
            kind: le32(b, 0),
            flags: le32(b, 4),
            offset: le64(b, 8),
            vaddr: le64(b, 16),
            filesz: le64(b, 32),
            memsz: le64(b, 40),
            align: le64(b, 48),
        }
    }
}

/// A parsed ELF file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Elf {
    pub kind: u16,
    pub entry: u64,
    pub phoff: u64,
    pub phdrs: Vec<Phdr>,
    /// The program's interpreter, cut at its first NUL.
    pub interp: Option<Vec<u8>>,
    /// The last `PT_GNU_STACK` asks an executable stack.
    pub exec_stack: bool,
}

fn le16(b: &[u8], at: usize) -> u16 {
    let mut w = [0u8; 2];
    w.copy_from_slice(&b[at..at + 2]);
    u16::from_le_bytes(w)
}

fn le32(b: &[u8], at: usize) -> u32 {
    let mut w = [0u8; 4];
    w.copy_from_slice(&b[at..at + 4]);
    u32::from_le_bytes(w)
}

fn le64(b: &[u8], at: usize) -> u64 {
    let mut w = [0u8; 8];
    w.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(w)
}

/// Reads all of `buf` at `offset`, as far as the file goes; answers the bytes read.
fn read_full(
    read: &mut dyn FnMut(u64, &mut [u8]) -> SysResult<usize>,
    offset: u64,
    buf: &mut [u8],
) -> SysResult<usize> {
    let mut done = 0;
    while done < buf.len() {
        let n = read(offset + done as u64, &mut buf[done..])?;
        if n == 0 {
            break;
        }
        done += n;
    }
    Ok(done)
}

/// Parses a program (`interp` false) or an interpreter. A bad file answers `ENOEXEC` for a
/// program and `ELIBBAD` for an interpreter.
pub fn parse(
    read: &mut dyn FnMut(u64, &mut [u8]) -> SysResult<usize>,
    interp: bool,
) -> SysResult<Elf> {
    let bad = if interp {
        Errno::ELIBBAD
    } else {
        Errno::ENOEXEC
    };
    // 1.
    let mut head = [0u8; 64];
    let n = read_full(read, 0, &mut head)?;
    if interp && (4..64).contains(&n) && head[..4] == ELF_MAGIC {
        return Err(Errno::EIO);
    }
    // 2.
    if n < 64 || head[..4] != ELF_MAGIC || head[4] != 2 || head[5] != 1 {
        return Err(bad);
    }
    if le16(&head, 18) != EM_X86_64 {
        return Err(bad);
    }
    // 3.
    let kind = le16(&head, 16);
    if !interp && kind != ET_EXEC && kind != ET_DYN {
        return Err(Errno::ENOEXEC);
    }
    // 4.
    let phoff = le64(&head, 32);
    let phentsize = u64::from(le16(&head, 54));
    let phnum = u64::from(le16(&head, 56));
    if phentsize != PHENT || phnum == 0 || phnum * PHENT > PH_MAX {
        return Err(bad);
    }
    let mut table = vec![0u8; (phnum * PHENT) as usize];
    if read_full(read, phoff, &mut table)? != table.len() {
        return Err(bad);
    }
    let phdrs: Vec<Phdr> = table
        .chunks_exact(PHENT as usize)
        .map(Phdr::parse)
        .collect();
    let exec_stack = phdrs
        .iter()
        .rev()
        .find(|p| p.kind == PT_GNU_STACK)
        .is_some_and(|p| p.flags & PF_X != 0);
    // 5. The program's first `PT_INTERP`.
    let mut interp_path = None;
    if !interp && let Some(p) = phdrs.iter().find(|p| p.kind == PT_INTERP) {
        if p.filesz < 2 || p.filesz > PH_MAX {
            return Err(Errno::ENOEXEC);
        }
        let mut path = vec![0u8; p.filesz as usize];
        if read_full(read, p.offset, &mut path)? != path.len() {
            return Err(Errno::EIO);
        }
        if path.last() != Some(&0) {
            return Err(Errno::ENOEXEC);
        }
        let nul = path.iter().position(|&b| b == 0).unwrap_or(path.len());
        path.truncate(nul);
        interp_path = Some(path);
    }
    Ok(Elf {
        kind,
        entry: le64(&head, 24),
        phoff,
        phdrs,
        interp: interp_path,
        exec_stack,
    })
}

/// What a load of one ELF file answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// The distance from the file's addresses to the loaded ones.
    pub bias: u64,
    /// The lowest loaded address (`AT_BASE` of an interpreter).
    pub base: u64,
    pub entry: u64,
    /// The address of the program headers inside the first `PT_LOAD` that holds them, or 0.
    pub phdr: u64,
    pub phnum: u64,
    /// The highest end of `memsz`: where `brk` starts.
    pub brk: u64,
    /// The highest end of file bytes less the highest segment start.
    pub data_len: u64,
    pub code: (u64, u64),
    pub data: (u64, u64),
}

/// The largest power-of-two `p_align`, at least a page.
fn alignment(loads: &[&Phdr]) -> u64 {
    loads
        .iter()
        .map(|p| p.align)
        .filter(|a| a.is_power_of_two())
        .fold(PAGE, u64::max)
}

/// Chooses the bias of an `ET_DYN` file: an interpreter goes top-down from the mmap top; a
/// program at the PIE base lowered to its alignment when the span fits there, else a top-down
/// search of `span + alignment - 4096` rounded up to the alignment.
fn dyn_bias(map: &AddressMap, loads: &[&Phdr], interp: bool) -> SysResult<u64> {
    let lowest = loads.iter().map(|p| page_down(p.vaddr)).min().unwrap_or(0);
    let mut highest = 0u64;
    for p in loads {
        let end = p.vaddr.checked_add(p.memsz).ok_or(Errno::EINVAL)?;
        highest = highest.max(end);
    }
    let span = page_up(highest).ok_or(Errno::EINVAL)? - lowest;
    let span = span.max(PAGE);
    if interp {
        let base = map
            .find_free(span, map.layout.mmap_top)
            .ok_or(Errno::ENOMEM)?;
        return Ok(base.wrapping_sub(lowest));
    }
    let align = alignment(loads);
    let base = map.layout.pie_base & !(align - 1);
    if base.checked_add(span).is_some_and(|e| e <= USER_TOP) && map.free(base, base + span) {
        return Ok(base.wrapping_sub(lowest));
    }
    let wide = span.checked_add(align - PAGE).ok_or(Errno::ENOMEM)?;
    let low = map
        .find_free(wide, map.layout.mmap_top)
        .ok_or(Errno::ENOMEM)?;
    let base = low.checked_add(align - 1).ok_or(Errno::ENOMEM)? & !(align - 1);
    Ok(base.wrapping_sub(lowest))
}

/// Loads the segments of `elf` from `file` into `space` and its record `map`.
pub fn load(
    space: &dyn SpaceMm,
    write: &dyn Fn(u64, &[u8]) -> SysResult<()>,
    map: &mut AddressMap,
    elf: &Elf,
    file: &Arc<MapFile>,
    interp: bool,
) -> SysResult<Loaded> {
    // 1.
    if elf.kind != ET_EXEC && elf.kind != ET_DYN {
        return Err(Errno::ELIBBAD);
    }
    let loads: Vec<&Phdr> = elf.phdrs.iter().filter(|p| p.kind == PT_LOAD).collect();
    if loads.is_empty() {
        return Err(Errno::ENOEXEC);
    }
    // 2.
    let bias = if elf.kind == ET_DYN {
        dyn_bias(map, &loads, interp)?
    } else {
        0
    };
    let mut out = Loaded {
        bias,
        base: u64::MAX,
        entry: elf.entry.wrapping_add(bias),
        phnum: elf.phdrs.len() as u64,
        ..Loaded::default()
    };
    let mut file_end = 0u64;
    let mut top_start = 0u64;
    let (mut code, mut data) = ((u64::MAX, 0u64), (u64::MAX, 0u64));
    // 3.
    for p in &loads {
        // An anonymous-only segment maps nothing of the file: its offset may be anything.
        if p.filesz > p.memsz || (p.filesz > 0 && p.vaddr % PAGE != p.offset % PAGE) {
            return Err(Errno::EINVAL);
        }
        let addr = p.vaddr.checked_add(bias).ok_or(Errno::EINVAL)?;
        if p.memsz > USER_TOP || addr.checked_add(p.memsz).is_none_or(|e| e > USER_TOP) {
            return Err(Errno::EINVAL);
        }
        let mem_end = addr + p.memsz;
        let file_part_end = addr + p.filesz;
        let prot = p.prot();
        out.base = out.base.min(page_down(addr));
        if p.memsz == 0 {
            continue;
        }
        if p.filesz > 0 {
            let start = page_down(addr);
            let end = page_up(file_part_end).ok_or(Errno::EINVAL)?;
            let offset = page_down(p.offset);
            space.map(&SpaceMap {
                addr: start,
                len: end - start,
                offset,
                prot,
                fd: Some(file.fd.raw()),
                ..SpaceMap::default()
            })?;
            map.cut(start, end);
            map.insert(Mapping {
                backing: Backing::File(Arc::clone(file)),
                offset,
                ..Mapping::anon(start, end, prot)
            });
            if p.memsz > p.filesz && prot & PROT_WRITE != 0 && file_part_end % PAGE != 0 {
                let zeros = vec![0u8; (end - file_part_end) as usize];
                write(file_part_end, &zeros)?;
            }
        }
        let anon_start = if p.filesz > 0 {
            page_up(file_part_end).ok_or(Errno::EINVAL)?
        } else {
            page_down(addr)
        };
        let anon_end = page_up(mem_end).ok_or(Errno::EINVAL)?;
        if anon_end > anon_start {
            let aprot = PROT_READ | PROT_WRITE | (prot & PROT_EXEC);
            space.map(&SpaceMap {
                addr: anon_start,
                len: anon_end - anon_start,
                prot: aprot,
                ..SpaceMap::default()
            })?;
            map.cut(anon_start, anon_end);
            map.insert(Mapping::anon(anon_start, anon_end, aprot));
        }
        // 4. The program headers' address.
        if out.phdr == 0
            && p.offset <= elf.phoff
            && elf
                .phoff
                .checked_add(out.phnum * PHENT)
                .is_some_and(|e| e <= p.offset + p.filesz)
        {
            out.phdr = addr + (elf.phoff - p.offset);
        }
        // 5.
        out.brk = out.brk.max(mem_end);
        file_end = file_end.max(file_part_end);
        top_start = top_start.max(addr);
        let range = if prot & PROT_EXEC != 0 {
            &mut code
        } else {
            &mut data
        };
        range.0 = range.0.min(addr);
        range.1 = range.1.max(file_part_end);
    }
    if out.base == u64::MAX {
        out.base = 0;
    }
    out.data_len = file_end.saturating_sub(top_start);
    out.code = if code.0 == u64::MAX { (0, 0) } else { code };
    out.data = if data.0 == u64::MAX { (0, 0) } else { data };
    Ok(out)
}

#[cfg(test)]
#[path = "elf.test.rs"]
mod tests;
