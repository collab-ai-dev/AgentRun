use super::*;

/// The head of a little-endian ELF64 program with the given program headers at `table`, each
/// `(type, offset, file size)`, in entries of `entry_size` bytes.
fn elf(table: u64, entry_size: u16, headers: &[(u32, u64, u64)]) -> Vec<u8> {
    let mut head = vec![0u8; HEAD_BYTES];
    head[..4].copy_from_slice(&[0x7f, b'E', b'L', b'F']);
    head[4] = 2;
    head[5] = 1;
    head[0x20..0x28].copy_from_slice(&table.to_le_bytes());
    head[0x36..0x38].copy_from_slice(&entry_size.to_le_bytes());
    head[0x38..0x3a].copy_from_slice(&(headers.len() as u16).to_le_bytes());
    for (index, (kind, offset, size)) in headers.iter().enumerate() {
        let at = table as usize + index * usize::from(entry_size);
        if at + 40 > head.len() {
            continue;
        }
        head[at..at + 4].copy_from_slice(&kind.to_le_bytes());
        head[at + 8..at + 16].copy_from_slice(&offset.to_le_bytes());
        head[at + 32..at + 40].copy_from_slice(&size.to_le_bytes());
    }
    head
}

fn ranges(plan: ReadAheadPlan<'_>) -> Option<Vec<(u64, u64)>> {
    match plan {
        ReadAheadPlan::Whole => None,
        ReadAheadPlan::Segments(segments) => Some(segments.collect()),
    }
}

#[test]
fn only_the_loadable_segments_of_a_program_are_read_ahead() {
    let head = elf(
        64,
        56,
        &[
            (6, 64, 0x2a0),        // PT_PHDR
            (1, 0, 0x1000),        // PT_LOAD
            (1, 0x1000, 0x20_000), // PT_LOAD
            (4, 0x300, 0x40),      // PT_NOTE
            (1, 0x30_000, 0),      // PT_LOAD with no file bytes (bss only)
            (1, 0x21_000, 0x800),  // PT_LOAD
        ],
    );
    assert_eq!(
        ranges(read_ahead_plan(&head)),
        Some(vec![(0, 0x1000), (0x1000, 0x20_000), (0x21_000, 0x800)])
    );
}

#[test]
fn another_file_is_read_whole() {
    assert_eq!(ranges(read_ahead_plan(b"#!/bin/sh\necho hi\n")), None);
    assert_eq!(ranges(read_ahead_plan(&[])), None);
    // ELF32 and big-endian ELF64 are no little-endian ELF64.
    let mut elf32 = elf(64, 56, &[(1, 0, 10)]);
    elf32[4] = 1;
    assert_eq!(ranges(read_ahead_plan(&elf32)), None);
    let mut big = elf(64, 56, &[(1, 0, 10)]);
    big[5] = 2;
    assert_eq!(ranges(read_ahead_plan(&big)), None);
}

#[test]
fn a_header_size_below_40_counts_as_no_elf64_file() {
    let head = elf(64, 39, &[(1, 0, 10)]);
    assert_eq!(ranges(read_ahead_plan(&head)), None);
    let head = elf(64, 40, &[(1, 0, 10)]);
    assert_eq!(ranges(read_ahead_plan(&head)), Some(vec![(0, 10)]));
}

#[test]
fn headers_past_the_head_read_the_whole_file() {
    let head = elf(4000, 56, &[(1, 0, 10), (1, 10, 10)]);
    assert_eq!(ranges(read_ahead_plan(&head)), None);
    // The same table, cut short: the head holds fewer bytes than the headers need.
    let head = elf(64, 56, &[(1, 0, 10), (1, 10, 10)]);
    assert_eq!(ranges(read_ahead_plan(&head[..100])), None);
    let mut overflow = elf(64, 56, &[(1, 0, 10)]);
    overflow[0x20..0x28].copy_from_slice(&u64::MAX.to_le_bytes());
    assert_eq!(ranges(read_ahead_plan(&overflow)), None);
}

#[test]
fn the_pieces_of_a_segment_cover_it_without_a_gap() {
    const KIB: u64 = 1 << 10;
    assert_eq!(pieces(4 * KIB, 0).count(), 0);
    assert_eq!(pieces(0, 1).collect::<Vec<_>>(), [(0, 1)]);
    for length in [128 * KIB, 128 * KIB + 1, 12 << 20] {
        let mut at = 4 * KIB;
        for (offset, piece) in pieces(4 * KIB, length) {
            assert_eq!(offset, at);
            assert!(piece > 0 && piece <= 128 * KIB);
            at += piece;
        }
        assert_eq!(at, 4 * KIB + length);
    }
    assert_eq!(pieces(u64::MAX - 1, u64::MAX).count(), 1);
}

#[cfg(target_os = "linux")]
#[test]
fn a_read_ahead_advises_a_real_file() {
    // Linux only: posix_fadvise has no macOS counterpart.
    let dir = std::env::temp_dir().join(format!("sentry-memory-read-ahead-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("program");
    std::fs::write(&path, elf(64, 56, &[(1, 0, 4096)])).unwrap();
    read_ahead(&path).unwrap();
    std::fs::write(&path, b"plain text").unwrap();
    read_ahead(&path).unwrap();
    assert!(read_ahead(&dir.join("missing")).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(not(target_os = "linux"))]
#[test]
fn a_read_ahead_is_unsupported_off_linux() {
    assert!(matches!(
        read_ahead(Path::new("/bin/sh")),
        Err(Error::Unsupported { .. })
    ));
}
