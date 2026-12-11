#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn a_filled_unit_holds_its_value_and_a_changed_word_tears_it() {
    let mut unit = vec![0u8; UNIT];
    let written = value(DISK_WRITER, 7);
    fill(&mut unit, written);
    assert_eq!(held(&unit), written);
    assert_eq!(written >> 48, DISK_WRITER);
    assert_eq!(written & ((1 << 48) - 1), 7);
    unit[UNIT - 1] ^= 1;
    assert_eq!(held(&unit), TORN);
}

#[test]
fn an_aligned_buffer_starts_on_a_unit() {
    for len in [UNIT, 3 * UNIT, SCAN_UNITS * UNIT] {
        let mut buffer = Aligned::new(len);
        assert_eq!(buffer.as_slice().as_ptr() as usize % UNIT, 0);
        assert_eq!(buffer.as_mut_slice().len(), len);
    }
}

#[test]
fn the_picker_stays_below_its_bound() {
    let mut picker = Picker::new(42);
    let mut seen = [false; 5];
    for _ in 0..1000 {
        let at = picker.below(5);
        assert!(at < 5);
        seen[at] = true;
    }
    assert!(seen.iter().all(|&hit| hit), "the picker skipped a unit");
}

#[test]
fn a_writer_of_no_unit_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let plan = Plan {
        dir: dir.path().to_path_buf(),
        disk: dir.path().join("disk"),
        disk_units: 0,
        memory_units: 3,
        pace: Duration::from_millis(1),
    };
    assert!(run(&plan, |_| Ok(())).is_err());
    assert!(!dir.path().join("disk").exists());
}

// Direct I/O is Linux's; elsewhere the writer refuses to start.
#[cfg(target_os = "linux")]
#[test]
fn a_writer_fills_dumps_and_stops() {
    // The temporary directory takes direct I/O: a disk filesystem, or tmpfs since Linux 6.6.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("dump.1"), b"").unwrap();
    std::fs::write(dir.path().join("stop"), b"").unwrap();
    let plan = Plan {
        dir: dir.path().to_path_buf(),
        disk: dir.path().join("disk"),
        disk_units: 4,
        memory_units: 3,
        pace: Duration::from_millis(1),
    };
    let mut lines = Vec::new();
    run(&plan, |line| {
        lines.push(line.to_owned());
        Ok(())
    })
    .unwrap();
    assert_eq!(
        lines,
        [
            "1 0 1", "1 1 2", "1 2 3", "1 3 4", "3 0 1", "3 1 2", "3 2 3", "R", "D 1"
        ]
    );
    let scan = std::fs::read(dir.path().join("scan.1")).unwrap();
    let values: Vec<u64> = scan
        .chunks_exact(8)
        .map(|word| u64::from_le_bytes(word.try_into().unwrap()))
        .collect();
    let mut wanted: Vec<u64> = (1..=4).map(|s| value(DISK_WRITER, s)).collect();
    wanted.extend((1..=3).map(|s| value(MEMORY_WRITER, s)));
    assert_eq!(values, wanted);
}
