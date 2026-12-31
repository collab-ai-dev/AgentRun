#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use super::{CpuAverage, CpuTicks, parse_cpu_ticks};

#[test]
fn a_guest_s_time_is_counted_once_and_a_wait_for_a_disk_is_idle() {
    // 100 user, 90 of which guests ran, 5 nice, 20 system, 800 idle, 50 waiting for a disk, 1 and
    // 2 of interrupts, 3 stolen.
    let text = "cpu  100 5 20 800 50 1 2 3 90 4\n\
                cpu0 50 5 10 400 25 1 1 2 45 2\n\
                cpu1 50 0 10 400 25 0 1 1 45 2\n\
                intr 12345 0 9\n\
                cpufreq 7\n";
    let ticks = parse_cpu_ticks(text).unwrap();
    assert_eq!(
        ticks,
        CpuTicks {
            busy: 131,
            all: 981,
            cpus: 2
        }
    );
    for broken in [
        "",
        "intr 5\n",
        "cpu  1 2 3\ncpu0 1 2 3\n",
        "cpu  1 2 3 4 5 6 7 x\ncpu0 1\n",
        "cpu  1 2 3 4 5 6 7 8\n",
    ] {
        assert_eq!(parse_cpu_ticks(broken), None, "{broken:?}");
    }
}

/// Counts of two CPUs at 100 ticks a second, of which `busy` in a hundred ran something.
fn after(ticks: CpuTicks, seconds: u64, busy: u64) -> CpuTicks {
    CpuTicks {
        busy: ticks.busy + 2 * seconds * busy,
        all: ticks.all + 2 * seconds * 100,
        cpus: 2,
    }
}

#[test]
fn a_burst_moves_the_average_little_and_a_lasting_load_moves_it_all_the_way() {
    let start = Instant::now();
    let at = |second: u64| start + Duration::from_secs(second);
    let mut average = CpuAverage::default();
    let mut ticks = CpuTicks {
        busy: 7_000,
        all: 90_000,
        cpus: 2,
    };
    assert_eq!(
        average.observe(ticks, at(0)),
        None,
        "one reading is no share"
    );
    ticks = after(ticks, 1, 20);
    assert_eq!(
        average.observe(ticks, at(1)),
        Some(200_000),
        "the first as it is"
    );
    // One second of a full host.
    ticks = after(ticks, 1, 100);
    let burst = average.observe(ticks, at(2)).unwrap();
    assert_eq!(burst, 200_000 + 800_000 / 11);
    let mut last = burst;
    for second in 3..=60 {
        ticks = after(ticks, 1, 100);
        let share = average.observe(ticks, at(second)).unwrap();
        assert!(share >= last && share <= 1_000_000);
        last = share;
    }
    assert!(last > 990_000, "{last}");
    // Readings that came late count for the time that passed.
    ticks = after(ticks, 90, 0);
    let rested = average.observe(ticks, at(150)).unwrap();
    assert!(rested < 110_000, "{rested}");
}

#[test]
fn counts_that_stand_or_fall_keep_the_average() {
    let start = Instant::now();
    let mut average = CpuAverage::default();
    let ticks = CpuTicks {
        busy: 1_000,
        all: 10_000,
        cpus: 2,
    };
    average.observe(ticks, start);
    let half = average.observe(after(ticks, 1, 50), start).unwrap();
    assert_eq!(half, 500_000);
    // The same counts again, then those of a host with a CPU less.
    let same = average.observe(after(ticks, 1, 50), start);
    assert_eq!(same, Some(half));
    assert_eq!(average.observe(ticks, start), Some(half));
}
