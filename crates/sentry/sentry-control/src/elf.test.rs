use super::*;
use crate::testelf::{EH_AT, Func, Spec, build};

fn spec() -> Spec {
    Spec {
        code: vec![(0x1000, vec![0x55, 0xc3])],
        funcs: vec![
            Func {
                name: "_ZN3app4main17h0123456789abcdefE",
                start: 0x1000,
                len: 0x40,
                program: vec![],
            },
            Func {
                name: "helper",
                start: 0x1100,
                len: 0x10,
                program: vec![],
            },
        ],
        objects: vec![("_ZN3app5TABLE17h0123456789abcdefE", 0x3800, 0x40)],
        build_id: Some((1..=20).collect()),
        symtab: true,
        personality: false,
    }
}

#[test]
fn the_build_id_of_a_note_segment_past_another_note() {
    let bytes = build(&spec());
    let elf = ElfFile::parse(&bytes, "test").unwrap();
    let id = elf.build_id().unwrap();
    assert_eq!(id, (1..=20).collect::<Vec<u8>>().as_slice());
    assert_eq!(hex(id), "0102030405060708090a0b0c0d0e0f1011121314");
    assert_eq!(elf.eh_frame_hdr(), Some(EH_AT as u64));
    assert_eq!(first_load(&elf.headers), 0);
}

#[test]
fn a_file_with_no_note_has_no_build_id() {
    let mut s = spec();
    s.build_id = None;
    let bytes = build(&s);
    assert!(ElfFile::parse(&bytes, "test").unwrap().build_id().is_none());
}

#[test]
fn symbols_by_address() {
    let bytes = build(&spec());
    let elf = ElfFile::parse(&bytes, "test").unwrap();
    let symbols = elf.symbols();
    let (s, within) = symbols.lookup(0x1010).unwrap();
    assert_eq!(s.name, b"_ZN3app4main17h0123456789abcdefE");
    assert_eq!(within, 0x10);
    assert!(symbols.lookup(0x1040).is_none());
    assert!(symbols.lookup(0xfff).is_none());
    let (s, within) = symbols.lookup(0x3810).unwrap();
    assert_eq!(s.name, b"_ZN3app5TABLE17h0123456789abcdefE");
    assert_eq!(within, 0x10);
    // The undefined symbol is passed over.
    assert!(symbols.lookup(0).is_none());
}

#[test]
fn a_file_with_no_symbol_table_has_no_symbols() {
    let mut s = spec();
    s.symtab = false;
    let bytes = build(&s);
    assert!(ElfFile::parse(&bytes, "test").unwrap().symbols().is_empty());
}

#[test]
fn the_image_reads_the_loaded_bytes_by_address() {
    let bytes = build(&spec());
    let image = ElfFile::parse(&bytes, "test").unwrap().image();
    assert_eq!(image.bytes(0x1000, 2), Some(&[0x55, 0xc3][..]));
    assert!(image.bytes(0x3fff, 2).is_none());
    assert!(image.at(0x4000).is_none_or(<[u8]>::is_empty));
}

#[test]
fn other_files_are_refused() {
    let good = build(&spec());
    assert!(ElfFile::parse(b"#!/bin/sh", "x").is_err());
    let mut b32 = good.clone();
    b32[4] = 1;
    assert!(ElfFile::parse(&b32, "x").is_err());
    let mut arm = good.clone();
    arm[18] = 183;
    let e = ElfFile::parse(&arm, "x").unwrap_err();
    assert!(e.to_string().contains("not x86_64"));
    assert!(ElfFile::parse(&good[..100], "x").is_err());
}

#[test]
fn program_headers_cut_short_end_the_list() {
    let p = parse_program_headers(&[0u8; 100], 2);
    assert_eq!(p.len(), 1);
}

#[test]
fn notes_of_another_kind_or_name_are_no_build_id() {
    let mut n = Vec::new();
    n.extend_from_slice(&4u32.to_le_bytes());
    n.extend_from_slice(&4u32.to_le_bytes());
    n.extend_from_slice(&3u32.to_le_bytes());
    n.extend_from_slice(b"XYZ\0abcd");
    assert!(build_id_from_notes(&n).is_none());
    assert!(build_id_from_notes(&n[..10]).is_none());
}
