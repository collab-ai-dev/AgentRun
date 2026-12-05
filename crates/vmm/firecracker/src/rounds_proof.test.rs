use super::*;

const MIB: u64 = 1 << 20;

fn set(slots: &[(u32, u64, u64)], written: &[(usize, u64)]) -> DirtySet {
    let mut slots: Vec<DirtySlot> = slots
        .iter()
        .map(|&(slot, guest, size)| {
            DirtySlot::new(slot, guest, size, 0x7f00_0000_0000 + guest, 4096).unwrap()
        })
        .collect();
    for &(slot, page) in written {
        slots[slot].mark(page).unwrap();
    }
    DirtySet {
        page_size: 4096,
        slots,
    }
}

#[test]
fn two_harvests_with_written_pages_over_the_guest_s_memory_hold() {
    let first = set(&[(0, 0, 128 * MIB)], &[(0, 1), (0, 2), (0, 300)]);
    let second = set(&[(0, 0, 128 * MIB)], &[(0, 2)]);
    let found = harvests_verdict(&first, &second, 128 * MIB).unwrap();
    assert!(found.contains("3 pages written while it ran"), "{found}");
    assert!(found.contains("then 1 at its pause"), "{found}");
    // Memory split into slots is covered whole.
    let split = set(&[(0, 0, 64 * MIB), (1, 4 << 30, 64 * MIB)], &[(1, 0)]);
    assert!(harvests_verdict(&split, &split, 128 * MIB).is_ok());
}

#[test]
fn a_harvest_without_written_pages_fails_the_proof() {
    let written = set(&[(0, 0, 128 * MIB)], &[(0, 1)]);
    let empty = set(&[(0, 0, 128 * MIB)], &[]);
    let why = harvests_verdict(&empty, &written, 128 * MIB).unwrap_err();
    assert!(why.contains("first harvest"), "{why}");
    let why = harvests_verdict(&written, &empty, 128 * MIB).unwrap_err();
    assert!(why.contains("second harvest"), "{why}");
}

#[test]
fn harvests_of_other_slots_or_short_of_the_memory_fail_the_proof() {
    let one = set(&[(0, 0, 128 * MIB)], &[(0, 1)]);
    let other = set(&[(1, 0, 128 * MIB)], &[(0, 1)]);
    let why = harvests_verdict(&one, &other, 128 * MIB).unwrap_err();
    assert!(why.contains("different memory slots"), "{why}");
    let mut paged = one.clone();
    paged.page_size = 8192;
    assert!(harvests_verdict(&one, &paged, 128 * MIB).is_err());
    let short = set(&[(0, 0, 64 * MIB)], &[(0, 1)]);
    let why = harvests_verdict(&short, &short, 128 * MIB).unwrap_err();
    assert!(why.contains("cover"), "{why}");
}

#[test]
fn a_proof_whose_binary_is_missing_fails_and_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let missing = dir.path().join("no-such-binary");
    let kernel = dir.path().join("vmlinux");
    let proof = dir.path().join("rounds");
    let why = rounds(&missing, &kernel, None, &proof, runtime.handle()).unwrap_err();
    assert!(why.contains("did not start"), "{why}");
    let why = pagemap(&missing, &kernel, None, &proof, runtime.handle()).unwrap_err();
    assert!(why.contains("did not start"), "{why}");
    assert!(!proof.join("round-set").exists());
    assert!(!proof.join("proof.vmstate").exists());
}
