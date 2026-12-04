//! The parts of an ELF64 little-endian x86_64 file that the dump tool and the unwinder read:
//! the program headers, the loaded bytes by address, the GNU build-ID note and the symbol
//! table. Every read is bounded; a malformed file answers a typed error or nothing.

use snafu::ensure;

use crate::error::{ElfSnafu, Error};

/// A loaded segment.
pub const PT_LOAD: u32 = 1;
/// A segment of notes.
pub const PT_NOTE: u32 = 4;
/// The program headers themselves.
pub const PT_PHDR: u32 = 6;
/// The `.eh_frame_hdr` section.
pub const PT_GNU_EH_FRAME: u32 = 0x6474_e550;
/// A segment's execute flag.
pub const PF_X: u32 = 1;
/// A segment's write flag.
pub const PF_W: u32 = 2;
/// The bytes of one program header.
pub const PHDR_SIZE: usize = 56;

const EM_X86_64: u16 = 62;
const SHT_SYMTAB: u32 = 2;
const STT_OBJECT: u8 = 1;
const STT_FUNC: u8 = 2;
const NT_GNU_BUILD_ID: u32 = 3;

/// The little-endian integer of `N` bytes at `at`, or `None` past the end.
pub(crate) fn le(bytes: &[u8], at: usize, n: usize) -> Option<u64> {
    let piece = bytes.get(at..at.checked_add(n)?)?;
    Some(
        piece
            .iter()
            .rev()
            .fold(0u64, |v, &b| (v << 8) | u64::from(b)),
    )
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    le(bytes, at, 4).and_then(|v| u32::try_from(v).ok())
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    le(bytes, at, 2).and_then(|v| u16::try_from(v).ok())
}

/// One program header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProgramHeader {
    pub kind: u32,
    pub flags: u32,
    pub offset: u64,
    pub vaddr: u64,
    pub filesz: u64,
    pub memsz: u64,
}

/// Parses `count` program headers from `bytes`; a header cut short ends the list.
pub fn parse_program_headers(bytes: &[u8], count: usize) -> Vec<ProgramHeader> {
    (0..count)
        .map_while(|i| {
            let at = i.checked_mul(PHDR_SIZE)?;
            Some(ProgramHeader {
                kind: le32(bytes, at)?,
                flags: le32(bytes, at + 4)?,
                offset: le(bytes, at + 8, 8)?,
                vaddr: le(bytes, at + 16, 8)?,
                filesz: le(bytes, at + 32, 8)?,
                memsz: le(bytes, at + 40, 8)?,
            })
        })
        .collect()
}

/// The lowest address of the loaded segments, rounded down to its page: the address the image's
/// first mapping (the one of file offset 0) holds.
pub fn first_load(headers: &[ProgramHeader]) -> u64 {
    headers
        .iter()
        .filter(|h| h.kind == PT_LOAD)
        .map(|h| h.vaddr & !0xfff)
        .min()
        .unwrap_or(0)
}

/// The bytes of one segment at its address.
#[derive(Clone, Copy, Debug)]
pub struct Segment<'a> {
    pub vaddr: u64,
    pub bytes: &'a [u8],
}

/// The loaded bytes of an image, by address: the file's segments or the process's own memory.
#[derive(Clone, Debug, Default)]
pub struct Image<'a> {
    segments: Vec<Segment<'a>>,
}

impl<'a> Image<'a> {
    pub fn new(mut segments: Vec<Segment<'a>>) -> Image<'a> {
        segments.sort_unstable_by_key(|s| s.vaddr);
        Image { segments }
    }

    /// The bytes from `vaddr` to the end of its segment.
    pub fn at(&self, vaddr: u64) -> Option<&'a [u8]> {
        let i = self.segments.partition_point(|s| s.vaddr <= vaddr);
        let s = self.segments.get(i.checked_sub(1)?)?;
        let skip = usize::try_from(vaddr - s.vaddr).ok()?;
        s.bytes.get(skip..)
    }

    /// The `len` bytes at `vaddr`, all within one segment.
    pub fn bytes(&self, vaddr: u64, len: usize) -> Option<&'a [u8]> {
        self.at(vaddr)?.get(..len)
    }
}

/// A function or a static of the symbol table, by its address in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Symbol<'a> {
    pub start: u64,
    pub size: u64,
    /// The name as the table holds it (mangled).
    pub name: &'a [u8],
}

/// The functions and statics of a symbol table, by address.
#[derive(Clone, Debug, Default)]
pub struct Symbols<'a> {
    sorted: Vec<Symbol<'a>>,
}

impl<'a> Symbols<'a> {
    pub fn new(mut list: Vec<Symbol<'a>>) -> Symbols<'a> {
        list.sort_unstable_by(|a, b| a.start.cmp(&b.start).then(b.size.cmp(&a.size)));
        list.dedup_by_key(|s| s.start);
        Symbols { sorted: list }
    }

    pub fn is_empty(&self) -> bool {
        self.sorted.is_empty()
    }

    /// The symbol that holds `vaddr`, and the offset within it. A symbol of size 0 holds only
    /// its own address.
    pub fn lookup(&self, vaddr: u64) -> Option<(Symbol<'a>, u64)> {
        let i = self.sorted.partition_point(|s| s.start <= vaddr);
        let s = *self.sorted.get(i.checked_sub(1)?)?;
        let within = vaddr - s.start;
        (within < s.size.max(1)).then_some((s, within))
    }
}

/// The GNU build ID of a run of notes.
pub fn build_id_from_notes(mut notes: &[u8]) -> Option<&[u8]> {
    let align = |n: u64| usize::try_from((n + 3) & !3).ok();
    while notes.len() >= 12 {
        let namesz = le(notes, 0, 4)?;
        let descsz = le(notes, 4, 4)?;
        let kind = le32(notes, 8)?;
        let name_end = 12usize.checked_add(align(namesz)?)?;
        let desc_end = name_end.checked_add(align(descsz)?)?;
        let name = notes.get(12..12 + usize::try_from(namesz).ok()?)?;
        if kind == NT_GNU_BUILD_ID && name == b"GNU\0" {
            return notes.get(name_end..name_end + usize::try_from(descsz).ok()?);
        }
        notes = notes.get(desc_end..)?;
    }
    None
}

/// Lower-case hexadecimal of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// An ELF64 little-endian x86_64 file.
#[derive(Clone, Debug)]
pub struct ElfFile<'a> {
    bytes: &'a [u8],
    pub headers: Vec<ProgramHeader>,
}

impl<'a> ElfFile<'a> {
    /// Parses the file's header and program headers; `what` names it in an error.
    pub fn parse(bytes: &'a [u8], what: &str) -> Result<ElfFile<'a>, Error> {
        let fail = |why| ElfSnafu { what, why };
        ensure!(bytes.get(..4) == Some(b"\x7fELF"), fail("no ELF magic"));
        ensure!(
            bytes.get(4) == Some(&2) && bytes.get(5) == Some(&1),
            fail("not 64-bit little-endian")
        );
        ensure!(le16(bytes, 18) == Some(EM_X86_64), fail("not x86_64"));
        let phoff = le(bytes, 32, 8).and_then(|v| usize::try_from(v).ok());
        let phnum = le16(bytes, 56).map(usize::from);
        let (Some(phoff), Some(phnum)) = (phoff, phnum) else {
            return fail("the header is cut short").fail();
        };
        let table = bytes
            .get(phoff..)
            .ok_or_else(|| fail("no program headers").build())?;
        let headers = parse_program_headers(table, phnum);
        ensure!(
            headers.len() == phnum,
            fail("the program headers are cut short")
        );
        Ok(ElfFile { bytes, headers })
    }

    /// The file's loaded segments at their addresses.
    pub fn image(&self) -> Image<'a> {
        Image::new(
            self.headers
                .iter()
                .filter(|h| h.kind == PT_LOAD)
                .filter_map(|h| {
                    let start = usize::try_from(h.offset).ok()?;
                    let len = usize::try_from(h.filesz).ok()?;
                    Some(Segment {
                        vaddr: h.vaddr,
                        bytes: self.bytes.get(start..start.checked_add(len)?)?,
                    })
                })
                .collect(),
        )
    }

    /// The GNU build ID of the note segments.
    pub fn build_id(&self) -> Option<&'a [u8]> {
        self.headers
            .iter()
            .filter(|h| h.kind == PT_NOTE)
            .find_map(|h| {
                let start = usize::try_from(h.offset).ok()?;
                let len = usize::try_from(h.filesz).ok()?;
                build_id_from_notes(self.bytes.get(start..start.checked_add(len)?)?)
            })
    }

    /// The address of `.eh_frame_hdr`.
    pub fn eh_frame_hdr(&self) -> Option<u64> {
        self.headers
            .iter()
            .find(|h| h.kind == PT_GNU_EH_FRAME)
            .map(|h| h.vaddr)
    }

    /// The functions and statics of the symbol table; empty where the file has none.
    pub fn symbols(&self) -> Symbols<'a> {
        Symbols::new(self.symbol_list().unwrap_or_default())
    }

    fn symbol_list(&self) -> Option<Vec<Symbol<'a>>> {
        let b = self.bytes;
        let shoff = usize::try_from(le(b, 40, 8)?).ok()?;
        let shnum = usize::from(le16(b, 60)?);
        let section = |i: usize| -> Option<(u32, &'a [u8], u32)> {
            let at = shoff.checked_add(i.checked_mul(64)?)?;
            let kind = le32(b, at + 4)?;
            let offset = usize::try_from(le(b, at + 24, 8)?).ok()?;
            let size = usize::try_from(le(b, at + 32, 8)?).ok()?;
            let link = le32(b, at + 40)?;
            Some((kind, b.get(offset..offset.checked_add(size)?)?, link))
        };
        let (_, table, link) = (0..shnum)
            .filter_map(section)
            .find(|(kind, _, _)| *kind == SHT_SYMTAB)?;
        let (_, names, _) = section(usize::try_from(link).ok()?)?;
        let list = table
            .chunks_exact(24)
            .filter_map(|e| {
                let kind = e[4] & 0xf;
                let shndx = le16(e, 6)?;
                if !(kind == STT_FUNC || kind == STT_OBJECT) || shndx == 0 {
                    return None;
                }
                let at = usize::try_from(le32(e, 0)?).ok()?;
                let rest = names.get(at..)?;
                let name = &rest[..rest.iter().position(|&c| c == 0)?];
                (!name.is_empty()).then_some(Symbol {
                    start: le(e, 8, 8)?,
                    size: le(e, 16, 8)?,
                    name,
                })
            })
            .collect();
        Some(list)
    }
}

#[cfg(test)]
#[path = "elf.test.rs"]
mod tests;
