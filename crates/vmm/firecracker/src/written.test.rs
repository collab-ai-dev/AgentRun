use super::*;

const MAPS: &str = "\
7f0000000000-7f0000200000 r--p 00000000 fd:01 1234 /data/memory.base
7f0000200000-7f0000400000 rw-p 00000000 00:00 0
7f0000400000-7f0000600000 r--p 00400000 fd:01 1234 /data/memory.base
7f0000600000-7f0000601000 rw-p 00000000 fd:01 99 /data/other
";

fn base() -> MappedSource {
    // st_dev of 253:1 as Linux encodes it.
    MappedSource {
        identity: FileIdentity {
            dev: (253 << 8) | 1,
            ino: 1234,
        },
        shift: 0,
        holds_data: true,
    }
}

#[test]
fn maps_lines_of_files_parse() {
    let lines = parse_maps(MAPS).unwrap();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].major, 0xfd);
    assert_eq!(lines[0].minor, 1);
    assert_eq!(lines[1].file_range(), 0x400000..0x600000);
    assert!(parse_maps("garbage").is_err());
}

#[test]
fn dev_numbers_split_as_linux_encodes_them() {
    assert_eq!(split_dev((253 << 8) | 1), (253, 1));
    assert_eq!(split_dev((259 << 8) | 0x05 | (0x10 << 20)), (259, 0x1005));
}

#[test]
fn given_back_is_unmapped_less_written() {
    let lines = parse_maps(MAPS).unwrap();
    let image = 0x800000;
    let back = given_back(&lines, &[base()], image, &[]).unwrap();
    assert_eq!(back, vec![0x200000..0x400000, 0x600000..0x800000]);
    let back = given_back(&lines, &[base()], image, &one(0x300000..0x301000)).unwrap();
    assert_eq!(
        back,
        vec![0x200000..0x300000, 0x301000..0x400000, 0x600000..0x800000]
    );
}

#[test]
fn the_pages_a_lent_layer_maps_are_not_given_back() {
    // The base maps [0, 2 MiB) and [4, 6 MiB); layer 7 maps image [2 MiB, 2 MiB + 8 KiB) from
    // its payload at file offset 0x3000 + image offset.
    let maps = format!("{MAPS}7f0000700000-7f0000702000 r--p 00203000 fd:01 7 /d/x.m.cow\n");
    let lines = parse_maps(&maps).unwrap();
    let layer = MappedSource {
        identity: FileIdentity {
            dev: (253 << 8) | 1,
            ino: 7,
        },
        shift: 0x3000,
        holds_data: true,
    };
    let image = 0x800000;
    let sources = mapped_sources(base().identity, Some(&[layer])).unwrap();
    assert_eq!(sources, vec![base(), layer]);
    let back = given_back(&lines, &sources, image, &[]).unwrap();
    assert_eq!(back, vec![0x202000..0x400000, 0x600000..0x800000]);
    // The base alone reads the layer's pages as given back.
    let base_only = given_back(&lines, &[base()], image, &[]).unwrap();
    assert_eq!(base_only[0], 0x200000..0x400000);
}

#[test]
fn a_vm_whose_lent_layers_are_not_known_reads_no_sources() {
    assert_eq!(mapped_sources(base().identity, None), None);
    assert_eq!(
        mapped_sources(base().identity, Some(&[])),
        Some(vec![base()])
    );
}

#[test]
fn a_layer_shifts_by_its_payload_offset() {
    let lines = parse_maps("7f0000000000-7f0000001000 r--p 00003000 fd:01 7 /d/x.m.cow\n").unwrap();
    let layer = MappedSource {
        identity: FileIdentity {
            dev: (253 << 8) | 1,
            ino: 7,
        },
        shift: 0x2000,
        holds_data: false,
    };
    let back = given_back(&lines, &[layer], 0x4000, &[]).unwrap();
    assert_eq!(back, vec![0..0x1000, 0x2000..0x4000]);
}

#[test]
fn a_base_with_data_mapped_nowhere_refuses() {
    assert!(given_back(&[], &[base()], 0x1000, &[]).is_err());
}

#[test]
fn subtract_keeps_order() {
    assert_eq!(
        subtract(&one(0..10), &[2..3, 5..7]),
        vec![0..2, 3..5, 7..10]
    );
    assert_eq!(subtract(&one(0..10), &one(0..10)), Vec::<Range<u64>>::new());
    assert_eq!(subtract(&one(0..10), &[]), one(0..10));
}

fn one(range: Range<u64>) -> Vec<Range<u64>> {
    vec![range]
}
