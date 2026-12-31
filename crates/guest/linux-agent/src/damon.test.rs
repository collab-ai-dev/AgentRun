#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::io;

use super::*;

const IOMEM: &str = "\
00000000-00000fff : Reserved
00001000-0009fbff : System RAM
000a0000-000fffff : Reserved
00100000-bfffffff : System RAM
  01000000-01ffffff : Kernel code
100000000-13fffffff : System RAM
";

const MIB: u64 = 1 << 20;

/// A kernel's files: a read of a missing file fails, a write lands where the fake allows.
#[derive(Default)]
struct Fake {
    files: Mutex<HashMap<PathBuf, String>>,
    writes: Mutex<Vec<(PathBuf, String)>>,
    /// Writes of these texts fail.
    refuse: Mutex<Vec<&'static str>>,
    /// A write of `on` or `off` to the state moves it, `update_schemes_stats` leaves it.
    damon: bool,
}

impl Fake {
    fn set(&self, path: impl Into<PathBuf>, text: &str) {
        self.files.lock().insert(path.into(), text.to_owned());
    }

    fn get(&self, path: impl AsRef<Path>) -> Option<String> {
        self.files.lock().get(path.as_ref()).cloned()
    }

    fn file_pages(&self, bytes: u64) {
        let kib = bytes / 1024;
        self.set(
            "/proc/meminfo",
            &format!("MemTotal: 4194304 kB\nActive(file): {kib} kB\nInactive(file): 0 kB\n"),
        );
    }

    fn written(&self, path: impl AsRef<Path>) -> Vec<String> {
        self.writes
            .lock()
            .iter()
            .filter(|(at, _)| at == path.as_ref())
            .map(|(_, text)| text.clone())
            .collect()
    }
}

impl ReclaimSystem for Fake {
    fn sync(&self) -> io::Result<()> {
        Ok(())
    }

    fn read(&self, path: &Path) -> io::Result<String> {
        self.get(path).ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn write(&self, path: &Path, text: &str) -> io::Result<()> {
        if self.refuse.lock().contains(&text) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.writes
            .lock()
            .push((path.to_path_buf(), text.to_owned()));
        let keeps = !(self.damon && path.ends_with("state") && !matches!(text, "on" | "off"));
        if keeps {
            self.set(path, text);
        }
        Ok(())
    }

    fn mount_table(&self) -> io::Result<String> {
        Ok(String::new())
    }

    fn size(&self, _point: &str) -> io::Result<u64> {
        Ok(0)
    }

    fn trim(&self, _point: &str, _start: u64, _length: u64, _minimum: u64) -> io::Result<u64> {
        Ok(0)
    }
}

fn paths() -> ReclaimPaths {
    ReclaimPaths {
        drop_caches: "/proc/sys/vm/drop_caches".into(),
        compact_memory: "/proc/sys/vm/compact_memory".into(),
        meminfo: "/proc/meminfo".into(),
        damon: "/damon".into(),
        module: "/module".into(),
    }
}

struct Paced {
    fake: Arc<Fake>,
    hold: Arc<ReclaimHold>,
    age: Arc<Mutex<Option<u64>>>,
    pacer: Pacer,
}

fn paced(fake: Fake, age: Option<u64>) -> Paced {
    let fake = Arc::new(fake);
    fake.set("/proc/iomem", IOMEM);
    let hold = Arc::new(ReclaimHold::default());
    let age = Arc::new(Mutex::new(age));
    let pacer = Pacer::new(
        Arc::clone(&fake) as Arc<dyn ReclaimSystem>,
        paths(),
        "/proc/iomem".into(),
        Arc::clone(&hold),
        Arc::clone(&age),
    );
    Paced {
        fake,
        hold,
        age,
        pacer,
    }
}

fn with_damon() -> Fake {
    let fake = Fake {
        damon: true,
        ..Fake::default()
    };
    fake.set("/damon/kdamonds/nr_kdamonds", "0\n");
    fake
}

const STATE: &str = "/damon/kdamonds/0/state";
const APPLIED: &str = "/damon/kdamonds/0/contexts/0/schemes/0/stats/sz_applied";
const AGE: &str = "/damon/kdamonds/0/contexts/0/schemes/0/access_pattern/age/min";

#[test]
fn the_context_pages_out_old_file_pages_over_the_joined_ram_ranges() {
    let run = paced(with_damon(), Some(30_000));
    assert!(run.pacer.start());
    let fake = &run.fake;
    let scheme = Path::new("/damon/kdamonds/0/contexts/0/schemes/0");
    let regions = Path::new("/damon/kdamonds/0/contexts/0/targets/0/regions");
    assert_eq!(
        fake.get("/damon/kdamonds/0/contexts/0/operations").unwrap(),
        "paddr"
    );
    // The ranges under 1 GiB apart are one.
    assert_eq!(fake.get(regions.join("nr_regions")).unwrap(), "1");
    assert_eq!(fake.get(regions.join("0/start")).unwrap(), "4096");
    assert_eq!(
        fake.get(regions.join("0/end")).unwrap(),
        0x1_4000_0000u64.to_string()
    );
    let intervals = Path::new("/damon/kdamonds/0/contexts/0/monitoring_attrs/intervals");
    assert_eq!(fake.get(intervals.join("sample_us")).unwrap(), "5000");
    assert_eq!(fake.get(intervals.join("aggr_us")).unwrap(), "100000");
    assert_eq!(fake.get(intervals.join("update_us")).unwrap(), "1000000");
    assert_eq!(fake.get(scheme.join("action")).unwrap(), "pageout");
    // 30 s is 300 aggregation intervals.
    assert_eq!(fake.get(AGE).unwrap(), "300");
    // Every size of a region: a scheme that states none matches nothing.
    let pattern = scheme.join("access_pattern");
    assert_eq!(fake.get(pattern.join("sz/min")).unwrap(), "4096");
    assert_eq!(
        fake.get(pattern.join("sz/max")).unwrap(),
        "18446744073709551615"
    );
    let weights = ["sz_permil", "nr_accesses_permil", "age_permil"]
        .map(|name| fake.get(scheme.join("quotas/weights").join(name)).unwrap());
    assert_eq!(weights, ["0", "0", "1"]);
    assert_eq!(fake.get(scheme.join("quotas/ms")).unwrap(), "20");
    assert_eq!(fake.get(scheme.join("quotas/bytes")).unwrap(), "1073741824");
    assert_eq!(fake.get(scheme.join("watermarks/low")).unwrap(), "200");
    assert_eq!(fake.get(scheme.join("filters/0/type")).unwrap(), "anon");
    assert_eq!(fake.get(scheme.join("filters/0/matching")).unwrap(), "Y");
    assert_eq!(fake.get(STATE).unwrap(), "on");
    // Once only.
    assert!(!run.pacer.start());
    assert_eq!(fake.written(STATE), vec!["on"]);
}

#[test]
fn a_kernel_without_damon_or_a_boot_without_an_age_runs_no_context() {
    let run = paced(Fake::default(), Some(30_000));
    assert!(!run.pacer.start());
    assert!(run.fake.writes.lock().is_empty());
    let run = paced(with_damon(), None);
    assert!(!run.pacer.start());
    run.pacer.look();
    assert!(run.fake.writes.lock().is_empty());
}

#[test]
fn a_context_the_kernel_refuses_in_the_middle_leaves_none_behind() {
    let run = paced(with_damon(), Some(30_000));
    run.fake.refuse.lock().push("anon");
    assert!(!run.pacer.start());
    assert_eq!(run.fake.get("/damon/kdamonds/nr_kdamonds").unwrap(), "0");
    assert!(run.fake.written(STATE).is_empty());
}

#[test]
fn an_age_below_one_interval_is_one_interval() {
    // An age of none would match the pages in use.
    assert_eq!([0, 99, 100, 250].map(age_intervals), [1, 1, 1, 2]);
}

#[test]
fn a_reclaim_that_gives_back_little_stops_after_two_ages_and_two_quiet_looks() {
    // A 30 s age: the stop comes at the fourth look at the soonest.
    let run = paced(with_damon(), Some(30_000));
    assert!(run.pacer.start());
    let fake = &run.fake;
    fake.file_pages(200 * MIB);
    for applied in [0, 100 * MIB] {
        fake.set(APPLIED, &applied.to_string());
        run.pacer.look();
    }
    assert_eq!(fake.get(STATE).unwrap(), "on");
    // Quiet once, then twice: stopped, at four looks run.
    for applied in [101 * MIB, 102 * MIB] {
        fake.set(APPLIED, &applied.to_string());
        run.pacer.look();
    }
    assert_eq!(fake.get(STATE).unwrap(), "off");
    assert_eq!(run.hold.floor.load(Ordering::Relaxed), 200 * MIB);
    assert!(
        fake.written(STATE)
            .iter()
            .any(|written| written == "update_schemes_stats")
    );
}

#[test]
fn a_quiet_reclaim_runs_at_least_two_ages_and_two_looks() {
    // A 60 s age: two quiet looks are not enough before six looks.
    let run = paced(with_damon(), Some(60_000));
    assert!(run.pacer.start());
    let fake = &run.fake;
    fake.file_pages(200 * MIB);
    for look in 1..=6 {
        fake.set(APPLIED, &look.to_string());
        run.pacer.look();
        let state = fake.get(STATE).unwrap();
        assert_eq!(state == "off", look == 6, "look {look}");
    }
}

/// The agent's own pages turn cold between two looks, go, and are read again.
#[test]
fn a_reclaim_that_takes_the_same_few_pages_again_and_again_stops() {
    let run = paced(with_damon(), Some(5_000));
    assert!(run.pacer.start());
    let fake = &run.fake;
    fake.file_pages(4 * MIB);
    for look in 1..=3 {
        fake.set(APPLIED, &(look * 11 * MIB).to_string());
        run.pacer.look();
    }
    assert_eq!(fake.get(STATE).unwrap(), "off");
    assert_eq!(run.hold.floor.load(Ordering::Relaxed), 4 * MIB);
}

#[test]
fn a_stopped_reclaim_starts_again_above_its_lowest_floor_unless_held() {
    let run = paced(with_damon(), Some(0));
    assert!(run.pacer.start());
    let fake = &run.fake;
    fake.file_pages(100 * MIB);
    for applied in [0, 0, 0] {
        fake.set(APPLIED, &applied.to_string());
        run.pacer.look();
    }
    assert_eq!(fake.get(STATE).unwrap(), "off");
    // The floor follows file pages down.
    fake.file_pages(80 * MIB);
    run.pacer.look();
    assert_eq!(run.hold.floor.load(Ordering::Relaxed), 80 * MIB);
    fake.file_pages(95 * MIB);
    run.pacer.look();
    assert_eq!(fake.get(STATE).unwrap(), "off");
    // Held by a capture's stop: no start until a seed releases it.
    run.hold.held.store(true, Ordering::Relaxed);
    fake.file_pages(97 * MIB);
    run.pacer.look();
    assert_eq!(fake.get(STATE).unwrap(), "off");
    run.hold.held.store(false, Ordering::Relaxed);
    run.pacer.look();
    assert_eq!(fake.get(STATE).unwrap(), "on");
}

#[test]
fn a_failed_stop_changes_nothing_and_the_next_look_tries_again() {
    let run = paced(with_damon(), Some(0));
    assert!(run.pacer.start());
    let fake = &run.fake;
    fake.file_pages(100 * MIB);
    fake.refuse.lock().push("off");
    for _ in 0..4 {
        fake.set(APPLIED, "0");
        run.pacer.look();
    }
    assert_eq!(fake.get(STATE).unwrap(), "on");
    fake.refuse.lock().clear();
    run.pacer.look();
    assert_eq!(fake.get(STATE).unwrap(), "off");
}

#[test]
fn a_seed_s_age_is_written_to_the_context_and_committed_while_it_runs() {
    let run = paced(with_damon(), Some(30_000));
    assert!(run.pacer.start());
    *run.age.lock() = Some(5_000);
    run.fake.set(APPLIED, "0");
    run.pacer.look();
    assert_eq!(run.fake.get(AGE).unwrap(), "50");
    assert!(
        run.fake
            .written(STATE)
            .iter()
            .any(|written| written == "commit")
    );
}

#[test]
fn a_seed_s_age_starts_the_context_where_no_reclaim_runs() {
    let run = paced(with_damon(), None);
    run.pacer.look();
    assert!(run.fake.writes.lock().is_empty());
    *run.age.lock() = Some(5_000);
    run.pacer.look();
    assert_eq!(run.fake.get(STATE).unwrap(), "on");
    assert_eq!(run.fake.get(AGE).unwrap(), "50");
}

#[test]
fn the_module_is_paced_where_it_is_enabled_and_no_context_runs() {
    let fake = Fake::default();
    fake.set("/module/enabled", "Y\n");
    fake.set("/module/min_age", "0\n");
    let run = paced(fake, None);
    let fake = &run.fake;
    fake.file_pages(100 * MIB);
    for reclaimed in [0, MIB, 2 * MIB] {
        fake.set("/module/bytes_reclaimed_regions", &reclaimed.to_string());
        run.pacer.look();
    }
    assert_eq!(fake.get("/module/enabled").unwrap(), "N");
    // A capture that comes now finds nothing to stop, and holds what the pacer stopped.
    assert!(run.hold.module.load(Ordering::Relaxed));
    // This kernel runs no context, and the module never starts a second time.
    for _ in 0..2 {
        fake.file_pages(117 * MIB);
        run.pacer.look();
        assert_eq!(fake.get("/module/enabled").unwrap(), "N");
    }
}

#[test]
fn a_module_that_is_off_is_not_paced() {
    let fake = Fake::default();
    fake.set("/module/enabled", "N\n");
    let run = paced(fake, None);
    run.fake.file_pages(500 * MIB);
    run.pacer.look();
    assert_eq!(run.fake.get("/module/enabled").unwrap(), "N\n");
    assert!(run.fake.writes.lock().is_empty());
}

/// A module a capture's stop stopped before the pacer's first look, in a kernel that could run
/// a context too.
fn stopped_module() -> Paced {
    let fake = with_damon();
    fake.set("/module/enabled", "N\n");
    fake.set("/module/min_age", "30000000\n");
    fake.set("/module/monitor_region_start", "1048576\n");
    fake.set("/module/monitor_region_end", "3221225472\n");
    let run = paced(fake, None);
    run.hold.module.store(true, Ordering::Relaxed);
    run.hold.floor.store(100 * MIB, Ordering::Relaxed);
    run.fake.file_pages(100 * MIB);
    run
}

#[test]
fn a_context_takes_the_place_of_a_module_a_capture_stopped_above_its_floor() {
    let run = stopped_module();
    let fake = &run.fake;
    fake.file_pages(110 * MIB);
    run.pacer.look();
    assert!(fake.written(STATE).is_empty());
    fake.file_pages(116 * MIB);
    run.pacer.look();
    assert_eq!(fake.get(STATE).unwrap(), "on");
    // The module's one range and its age; the module itself stays off for good.
    let regions = Path::new("/damon/kdamonds/0/contexts/0/targets/0/regions");
    assert_eq!(fake.get(regions.join("nr_regions")).unwrap(), "1");
    assert_eq!(fake.get(regions.join("0/start")).unwrap(), "1048576");
    assert_eq!(fake.get(regions.join("0/end")).unwrap(), "3221225472");
    assert_eq!(fake.get(AGE).unwrap(), "300");
    assert!(fake.written("/module/enabled").is_empty());
    // From here on it is the context that stops, and that a seed's age goes to.
    *run.age.lock() = Some(5_000);
    for _ in 0..4 {
        fake.set(APPLIED, "0");
        run.pacer.look();
    }
    assert_eq!(fake.get(AGE).unwrap(), "50");
    assert_eq!(fake.get(STATE).unwrap(), "off");
    assert!(fake.written("/module/enabled").is_empty());
}

#[test]
fn a_module_of_no_range_gives_its_place_to_a_context_over_the_guest_s_memory() {
    let run = stopped_module();
    run.fake.set("/module/monitor_region_start", "0\n");
    run.fake.set("/module/monitor_region_end", "0\n");
    run.fake.file_pages(116 * MIB);
    run.pacer.look();
    let regions = Path::new("/damon/kdamonds/0/contexts/0/targets/0/regions");
    assert_eq!(run.fake.get(regions.join("0/start")).unwrap(), "4096");
    assert_eq!(run.fake.get(STATE).unwrap(), "on");
}

#[test]
fn a_module_a_capture_stopped_stays_stopped_while_the_stop_holds_it() {
    let run = stopped_module();
    run.hold.held.store(true, Ordering::Relaxed);
    run.fake.file_pages(500 * MIB);
    run.pacer.look();
    assert_eq!(run.fake.get("/module/enabled").unwrap(), "N\n");
    assert!(run.fake.written(STATE).is_empty());
}

#[test]
fn a_seed_s_age_is_written_to_a_stopped_module_and_starts_no_context() {
    let run = stopped_module();
    *run.age.lock() = Some(5_000);
    run.pacer.look();
    // Microseconds, and no commit: the module reads its parameters when it starts.
    assert_eq!(run.fake.get("/module/min_age").unwrap(), "5000000");
    assert!(run.fake.written("/module/commit_inputs").is_empty());
    assert!(run.fake.written(STATE).is_empty());
    assert_eq!(run.fake.get("/module/enabled").unwrap(), "N\n");
    // Written once.
    run.pacer.look();
    assert_eq!(run.fake.written("/module/min_age").len(), 1);
}

#[test]
fn a_seed_s_age_is_committed_to_a_module_that_runs() {
    let fake = Fake::default();
    fake.set("/module/enabled", "Y\n");
    fake.set("/module/min_age", "30000000\n");
    fake.set("/module/bytes_reclaimed_regions", "0");
    let run = paced(fake, None);
    run.fake.file_pages(100 * MIB);
    *run.age.lock() = Some(5_000);
    run.pacer.look();
    assert_eq!(run.fake.get("/module/min_age").unwrap(), "5000000");
    assert_eq!(run.fake.written("/module/commit_inputs"), ["Y"]);
}
