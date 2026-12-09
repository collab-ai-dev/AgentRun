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

/// A step a proof took on its VM.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Run(Duration),
    Harvest,
}

/// A VM whose harvests answer `sets` in order, then sets with no written page.
struct FakeVm {
    sets: std::collections::VecDeque<DirtySet>,
    steps: Vec<Step>,
}

impl FakeVm {
    /// Harvests that find `written` pages each, in order.
    fn finding(written: &[u64]) -> FakeVm {
        let sets = written
            .iter()
            .map(|&count| {
                let pages: Vec<(usize, u64)> = (0..count).map(|page| (0, page)).collect();
                set(&[(0, 0, 128 * MIB)], &pages)
            })
            .collect();
        FakeVm {
            sets,
            steps: Vec::new(),
        }
    }

    /// The windows of [`ROUND_RUN`] the guest ran after its first harvest.
    fn windows(&self) -> usize {
        let first = self
            .steps
            .iter()
            .position(|step| *step == Step::Harvest)
            .unwrap_or(self.steps.len());
        self.steps[first..]
            .iter()
            .filter(|step| **step == Step::Run(ROUND_RUN))
            .count()
    }
}

impl HarvestedVm for FakeVm {
    fn run(&mut self, time: Duration) {
        self.steps.push(Step::Run(time));
    }

    fn harvest(&mut self) -> Result<DirtySet, String> {
        self.steps.push(Step::Harvest);
        Ok(self
            .sets
            .pop_front()
            .unwrap_or_else(|| set(&[(0, 0, 128 * MIB)], &[])))
    }
}

#[test]
fn a_harvest_with_written_pages_over_the_guest_s_memory_holds() {
    let one = set(&[(0, 0, 128 * MIB)], &[(0, 1), (0, 2), (0, 300)]);
    let found = harvest_verdict(&one, 128 * MIB).unwrap();
    assert!(found.ends_with("over 1 slots: 3 pages written"), "{found}");
    // Memory split into slots is covered whole.
    let split = set(&[(0, 0, 64 * MIB), (1, 4 << 30, 64 * MIB)], &[(1, 0)]);
    assert!(harvest_verdict(&split, 128 * MIB).is_ok());
}

#[test]
fn a_harvest_without_written_pages_or_short_of_the_memory_fails_the_proof() {
    let empty = set(&[(0, 0, 128 * MIB)], &[]);
    let why = harvest_verdict(&empty, 128 * MIB).unwrap_err();
    assert!(why.contains("holds no written page"), "{why}");
    let short = set(&[(0, 0, 64 * MIB)], &[(0, 1)]);
    let why = harvest_verdict(&short, 128 * MIB).unwrap_err();
    assert!(why.contains("cover"), "{why}");
}

#[test]
fn a_started_guest_is_harvested_once_at_once() {
    let mut vm = FakeVm::finding(&[3]);
    let found = one_harvest_of(&mut vm, Duration::ZERO, 128 * MIB).unwrap();
    assert!(found.ends_with("3 pages written"), "{found}");
    assert_eq!(vm.steps, vec![Step::Run(Duration::ZERO), Step::Harvest]);
}

#[test]
fn a_guest_whose_harvest_names_nothing_is_harvested_again_until_its_writes_show() {
    let mut vm = FakeVm::finding(&[0, 0, 5]);
    let found = one_harvest_of(&mut vm, ROUND_RUN, 128 * MIB).unwrap();
    assert!(found.contains("5 pages written"), "{found}");
    assert!(found.ends_with("after 2 more windows of 100 ms"), "{found}");
    assert_eq!(
        vm.steps,
        vec![
            Step::Run(ROUND_RUN),
            Step::Harvest,
            Step::Run(ROUND_RUN),
            Step::Harvest,
            Step::Run(ROUND_RUN),
            Step::Harvest,
        ]
    );
}

#[test]
fn a_guest_that_never_writes_fails_the_proof_within_its_windows() {
    let mut vm = FakeVm::finding(&[]);
    let why = one_harvest_of(&mut vm, Duration::ZERO, 128 * MIB).unwrap_err();
    assert!(why.contains("holds no written page"), "{why}");
    assert_eq!(vm.windows(), WRITE_WINDOWS as usize);
    assert_eq!(vm.steps.last(), Some(&Step::Harvest));
    // About 2 s of windows at most.
    assert!(ROUND_RUN * WRITE_WINDOWS <= Duration::from_secs(2));
}

#[test]
fn a_harvest_is_taken_again_only_without_writes_and_within_the_windows() {
    let empty = set(&[(0, 0, 128 * MIB)], &[]);
    let written = set(&[(0, 0, 128 * MIB)], &[(0, 9)]);
    assert!(harvest_again(&empty, 0));
    assert!(harvest_again(&empty, WRITE_WINDOWS - 1));
    assert!(!harvest_again(&empty, WRITE_WINDOWS));
    assert!(!harvest_again(&written, 0));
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
