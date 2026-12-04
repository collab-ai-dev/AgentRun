use std::sync::Arc;

use super::*;
use crate::mm::record::{Layout, Named};
use crate::platform::{HostFd, SpaceCore};
use crate::testhost::mm::{Seg, elf_image, static_program};
use crate::testhost::{TestHost, TestSpace};

fn reader(bytes: &[u8]) -> impl FnMut(u64, &mut [u8]) -> SysResult<usize> + '_ {
    move |off, buf| {
        let off = off as usize;
        if off >= bytes.len() {
            return Ok(0);
        }
        let n = buf.len().min(bytes.len() - off);
        buf[..n].copy_from_slice(&bytes[off..off + n]);
        Ok(n)
    }
}

fn parse_bytes(bytes: &[u8], interp: bool) -> SysResult<Elf> {
    parse(&mut reader(bytes), interp)
}

fn map_file() -> Arc<MapFile> {
    let host: Arc<dyn crate::platform::Host> = Arc::new(TestHost::new());
    Arc::new(MapFile {
        fd: HostFd::new(3000, host),
        path: b"/bin/prog".as_slice().into(),
        dev: 8,
        ino: 1,
        sysv: None,
    })
}

fn load_into(
    space: &TestSpace,
    map: &mut AddressMap,
    elf: &Elf,
    interp: bool,
) -> SysResult<Loaded> {
    let write = |a: u64, b: &[u8]| space.write(a, b);
    load(space, &write, map, elf, &map_file(), interp)
}

#[test]
fn another_machine_or_class_is_no_program() {
    let mut b = static_program();
    b[18] = 3;
    assert_eq!(parse_bytes(&b, false).map(|_| ()), Err(Errno::ENOEXEC));
    assert_eq!(parse_bytes(&b, true).map(|_| ()), Err(Errno::ELIBBAD));
    let mut b = static_program();
    b[4] = 1;
    assert_eq!(parse_bytes(&b, false).map(|_| ()), Err(Errno::ENOEXEC));
    // A program's type other than EXEC or DYN; an interpreter's is checked at load.
    let mut b = static_program();
    b[16] = 4;
    assert_eq!(parse_bytes(&b, false).map(|_| ()), Err(Errno::ENOEXEC));
    let interp = parse_bytes(&b, true).unwrap_or_else(|e| panic!("{e}"));
    let space = TestSpace::new();
    let mut map = AddressMap::new(Vec::new());
    assert_eq!(
        load_into(&space, &mut map, &interp, true).map(|_| ()),
        Err(Errno::ELIBBAD)
    );
}

#[test]
fn truncated_headers() {
    let b = static_program();
    assert_eq!(
        parse_bytes(&b[..40], false).map(|_| ()),
        Err(Errno::ENOEXEC)
    );
    // An interpreter shorter than 64 bytes that starts with the magic.
    assert_eq!(parse_bytes(&b[..40], true).map(|_| ()), Err(Errno::EIO));
    // Program headers cut short.
    assert_eq!(
        parse_bytes(&b[..100], false).map(|_| ()),
        Err(Errno::ENOEXEC)
    );
    assert_eq!(
        parse_bytes(&b[..100], true).map(|_| ()),
        Err(Errno::ELIBBAD)
    );
    // A header size other than 56.
    let mut c = b.clone();
    c[54] = 32;
    assert_eq!(parse_bytes(&c, false).map(|_| ()), Err(Errno::ENOEXEC));
}

#[test]
fn interpreter_checks() {
    let interp_at = 0x200u64;
    let with = |path: &[u8], size: u64| {
        let segs = [
            Seg {
                kind: PT_INTERP,
                offset: interp_at,
                filesz: size,
                ..Seg::default()
            },
            Seg {
                kind: PT_LOAD,
                flags: 5,
                vaddr: 0x40_0000,
                filesz: 0x300,
                memsz: 0x300,
                align: 0x1000,
                ..Seg::default()
            },
        ];
        elf_image(ET_EXEC, 0x40_0000, &segs, 0x300, &[(interp_at, path)])
    };
    let ok = parse_bytes(&with(b"/lib/ld.so\0", 11), false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ok.interp.as_deref(), Some(&b"/lib/ld.so"[..]));
    // Cut at the first NUL.
    let cut = parse_bytes(&with(b"/lib/a\0bc\0", 10), false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(cut.interp.as_deref(), Some(&b"/lib/a"[..]));
    // Not NUL-terminated; too short.
    assert_eq!(
        parse_bytes(&with(b"/lib/ld.so", 10), false).map(|_| ()),
        Err(Errno::ENOEXEC)
    );
    assert_eq!(
        parse_bytes(&with(b"/", 1), false).map(|_| ()),
        Err(Errno::ENOEXEC)
    );
    // Past 4,096 bytes; a short read of it.
    assert_eq!(
        parse_bytes(&with(b"/x\0", 0x2000), false).map(|_| ()),
        Err(Errno::ENOEXEC)
    );
    assert_eq!(
        parse_bytes(&with(b"/x\0", 0x400), false).map(|_| ()),
        Err(Errno::EIO)
    );
    let mut long = with(b"/x\0", 3);
    long.truncate(0x201);
    let segs_only = parse_bytes(&long, false);
    assert_eq!(segs_only.map(|_| ()), Err(Errno::EIO));
    // An interpreter's own PT_INTERP is ignored.
    let own = parse_bytes(&with(b"/lib/ld.so\0", 11), true).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(own.interp, None);
}

#[test]
fn the_last_gnu_stack_decides() {
    let gnu = |flags: u32| Seg {
        kind: PT_GNU_STACK,
        flags,
        ..Seg::default()
    };
    let load = Seg {
        kind: PT_LOAD,
        flags: 5,
        vaddr: 0x40_0000,
        filesz: 0x200,
        memsz: 0x200,
        align: 0x1000,
        ..Seg::default()
    };
    let none = parse_bytes(&elf_image(ET_EXEC, 0, &[load], 0x200, &[]), false);
    assert_eq!(none.map(|e| e.exec_stack), Ok(false));
    let x_then_not = parse_bytes(
        &elf_image(ET_EXEC, 0, &[load, gnu(PF_X | PF_R), gnu(PF_R)], 0x200, &[]),
        false,
    );
    assert_eq!(x_then_not.map(|e| e.exec_stack), Ok(false));
    let not_then_x = parse_bytes(
        &elf_image(ET_EXEC, 0, &[load, gnu(PF_R), gnu(PF_X)], 0x200, &[]),
        false,
    );
    assert_eq!(not_then_x.map(|e| e.exec_stack), Ok(true));
}

#[test]
fn a_static_program_loads_where_it_names_with_its_bss() {
    let bytes = static_program();
    let elf = parse_bytes(&bytes, false).unwrap_or_else(|e| panic!("{e}"));
    let space = TestSpace::new();
    space.poke(0x40_2200, &[0xaa; 16]);
    let mut map = AddressMap::new(Vec::new());
    let l = load_into(&space, &mut map, &elf, false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(l.bias, 0);
    assert_eq!(l.entry, 0x40_0080);
    // The headers lie in the first PT_LOAD.
    assert_eq!(l.phdr, 0x40_0040);
    assert_eq!(l.phnum, 2);
    assert_eq!(l.brk, 0x40_4100);
    assert_eq!(l.data_len, 0x40_2200 - 0x40_2100);
    let spans: Vec<(u64, u64, u32)> = map.iter().map(|m| (m.start, m.end, m.prot)).collect();
    assert_eq!(
        spans,
        [
            (0x40_0000, 0x40_1000, PROT_READ | PROT_EXEC),
            (0x40_2000, 0x40_3000, PROT_READ | PROT_WRITE),
            (0x40_3000, 0x40_5000, PROT_READ | PROT_WRITE),
        ]
    );
    // The rest of the last file page is zeroed.
    let mut tail = [0xffu8; 16];
    space
        .read(0x40_2200, &mut tail)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(tail, [0; 16]);
    // The space holds what the record holds.
    let pages = space.pages();
    assert_eq!(pages.len(), 4);
    assert_eq!(pages.get(&0x40_0000), Some(&(PROT_READ | PROT_EXEC)));
}

#[test]
fn no_zeroing_at_a_page_end() {
    let segs = [Seg {
        kind: PT_LOAD,
        flags: 6,
        offset: 0,
        vaddr: 0x40_0000,
        filesz: 0x1000,
        memsz: 0x3000,
        align: 0x1000,
    }];
    let bytes = elf_image(ET_EXEC, 0x40_0000, &segs, 0x1000, &[]);
    let elf = parse_bytes(&bytes, false).unwrap_or_else(|e| panic!("{e}"));
    let space = TestSpace::new();
    let mut map = AddressMap::new(Vec::new());
    load_into(&space, &mut map, &elf, false).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        space
            .log()
            .iter()
            .all(|l| !matches!(l, crate::testhost::SpaceLog::Write(..)))
    );
}

#[test]
fn a_pie_aligns_to_its_largest_power_of_two() {
    let segs = [
        Seg {
            kind: PT_LOAD,
            flags: 5,
            offset: 0,
            vaddr: 0,
            filesz: 0x1000,
            memsz: 0x1000,
            align: 0x20_0000,
        },
        // Not a power of two: counts for nothing.
        Seg {
            kind: PT_LOAD,
            flags: 6,
            offset: 0x1000,
            vaddr: 0x40_1000,
            filesz: 0x10,
            memsz: 0x10,
            align: 0x30_0000,
        },
    ];
    let bytes = elf_image(ET_DYN, 0x80, &segs, 0x1010, &[]);
    let elf = parse_bytes(&bytes, false).unwrap_or_else(|e| panic!("{e}"));
    let space = TestSpace::new();
    let mut map = AddressMap::new(Vec::new());
    map.layout = Layout {
        pie_base: 0x5555_5555_4000,
        ..Layout::default()
    };
    let l = load_into(&space, &mut map, &elf, false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(l.bias, 0x5555_5540_0000);
    assert_eq!(l.entry, 0x5555_5540_0080);
    // An interpreter goes top-down from the mmap top.
    let i = load_into(&space, &mut map, &elf, true).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(i.base + 0x40_2000, map.layout.mmap_top);
    assert!(map.iter().all(|m| m.named_as() != Some(Named::Stack)));
}

#[test]
fn segment_refusals() {
    let check = |s: Seg| {
        let bytes = elf_image(ET_EXEC, 0, &[s], 0x100, &[]);
        let elf = parse_bytes(&bytes, false).unwrap_or_else(|e| panic!("{e}"));
        let space = TestSpace::new();
        let mut map = AddressMap::new(Vec::new());
        load_into(&space, &mut map, &elf, false).map(|_| ())
    };
    let base = Seg {
        kind: PT_LOAD,
        flags: 4,
        offset: 0,
        vaddr: 0x40_0000,
        filesz: 0x10,
        memsz: 0x10,
        align: 0x1000,
    };
    assert_eq!(
        check(Seg {
            filesz: 0x20,
            ..base
        }),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        check(Seg {
            vaddr: 0x40_0010,
            ..base
        }),
        Err(Errno::EINVAL)
    );
    // An empty segment past the top of user space.
    assert_eq!(
        check(Seg {
            vaddr: 0x7fff_ffff_f000,
            filesz: 0,
            memsz: 0x2000,
            ..base
        }),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        check(Seg {
            memsz: u64::MAX,
            ..base
        }),
        Err(Errno::EINVAL)
    );
    // No PT_LOAD.
    assert_eq!(check(Seg { kind: 4, ..base }), Err(Errno::ENOEXEC));
    assert_eq!(check(base), Ok(()));
}
