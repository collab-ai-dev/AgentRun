use super::*;

#[test]
fn every_request_has_its_value() {
    let expected: [(&str, u32); 28] = [
        ("CREATE", 0xC010_AE01),
        ("MMAP", 0xC028_AE02),
        ("MPROTECT", 0x4018_AE03),
        ("MUNMAP", 0x4010_AE04),
        ("READ", 0x4018_AE05),
        ("WRITE", 0x4018_AE06),
        ("CLONE", 0xAE08),
        ("STAT", 0x8030_AE09),
        ("KICK", 0x4008_AE0A),
        ("MADVISE", 0x4018_AE0B),
        ("MREMAP", 0x4028_AE0C),
        ("FPU_GET", 0xC010_AE0D),
        ("FPU_SET", 0x4010_AE0E),
        ("IO", 0xC040_AE0F),
        ("ATOMIC", 0xC018_AE10),
        ("SET_EXE", 0x4008_AE11),
        ("HANDLE", 0xAE12),
        ("PATH_STATX", 0x4028_AE13),
        ("ATTACH", 0x4018_AE14),
        ("BIND", 0xAE15),
        ("FUTEX_TABLE", 0xAE16),
        ("REVISION", 0xAE17),
        ("OPEN_STATX", 0x4030_AE18),
        ("PATH_ACCESS", 0xC028_AE19),
        ("PATH_READLINK", 0x4020_AE1A),
        ("PATH_LISTXATTR", 0x4028_AE1B),
        ("PLACEHOLDER", 0xAE1E),
        ("TASK_STATE", 0xC008_AE20),
    ];
    for (row, (name, value)) in REQUESTS.iter().zip(expected) {
        assert_eq!(row.name, name);
        assert_eq!(row.value, value, "{name}");
        assert_eq!(info(value), Some(row));
    }
    assert_eq!(TASK_STATE, 0xC008_AE20);
}

#[test]
fn rows_decode_their_fields() {
    let mmap = info(MMAP).copied();
    assert_eq!(
        mmap,
        Some(RequestInfo {
            name: "MMAP",
            nr: 0x02,
            dir: Dir::WR,
            size: 40,
            value: 0xC028_AE02,
            target: Target::Space,
            page: true,
        })
    );
    assert_eq!(Dir::of(CLONE), Dir::None);
    assert_eq!(Dir::of(STAT), Dir::R);
    assert_eq!(Dir::of(KICK), Dir::W);
    assert_eq!(size_of_request(IO), 64);
    assert_eq!(nr_of(PATH_LISTXATTR), 0x1b);
}

#[test]
fn numbers_rise_and_skip_the_removed_ones() {
    let mut last = 0;
    for row in &REQUESTS {
        assert!(row.nr > last, "{} out of order", row.name);
        assert!(
            !REMOVED.contains(&row.nr),
            "{} uses a removed number",
            row.name
        );
        last = row.nr;
    }
    assert!(!REMOVED.contains(&nr_of(TASK_STATE)));
    assert_eq!(REMOVED, [0x07, 0x1c, 0x1d, 0x1f]);
}

#[test]
fn the_page_serves_its_fourteen_requests() {
    let marked: Vec<u32> = REQUESTS
        .iter()
        .filter(|r| r.page)
        .map(|r| r.value)
        .collect();
    assert_eq!(marked.len(), 14);
    for value in PAGE_REQUESTS {
        assert!(marked.contains(&value), "{value:#x}");
    }
    for row in REQUESTS.iter().filter(|r| r.target == Target::Device) {
        assert!(!row.page);
    }
    let devices: Vec<&str> = REQUESTS
        .iter()
        .filter(|r| r.target == Target::Device)
        .map(|r| r.name)
        .collect();
    assert_eq!(devices, ["CREATE", "REVISION", "PLACEHOLDER", "TASK_STATE"]);
}

#[test]
fn calls_and_answers() {
    assert_eq!(REVISION, 30);
    assert_eq!(ENTER_SYSCALL, 0x2153_5001);
    assert_eq!(REQUEST_SYSCALL, 0x2153_5002);
    assert_eq!(answer(0), Ok(0));
    assert_eq!(answer(ENTER_CALL), Ok(1));
    assert_eq!(answer(-38), Err(crate::Errno::ENOSYS));
    assert_eq!(answer(-4095), Err(crate::Errno(4095)));
    assert_eq!(answer(-4096), Ok(-4096));
}
