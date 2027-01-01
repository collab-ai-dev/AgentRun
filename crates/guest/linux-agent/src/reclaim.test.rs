use std::collections::HashMap;

use super::*;

const TABLE: &str = "\
22 1 0:20 / / rw,relatime - overlay overlay rw,lowerdir=/run/agentrun-storage/lower
24 22 0:22 / /run rw,nosuid - tmpfs tmpfs rw
25 24 254:0 / /run/agentrun-storage/root rw,relatime - ext4 /dev/vda rw
26 24 254:16 / /run/agentrun-storage/lower ro,relatime - erofs /dev/vdb ro
27 22 254:32 / /mnt/scratch rw,relatime - xfs /dev/vdc rw
28 22 254:0 /upper/home /home rw,relatime - ext4 /dev/vda rw
29 22 254:48 / /data rw,relatime - xfs /dev/vdd rw
30 22 0:40 / /mnt/share rw - virtiofs share rw
";

#[derive(Default)]
struct Fake {
    files: Mutex<HashMap<PathBuf, String>>,
    writes: Mutex<Vec<(PathBuf, String)>>,
    trims: Mutex<Vec<(String, u64, u64, u64)>>,
    sizes: HashMap<String, u64>,
    /// Each trim call takes this long.
    trim_time: Duration,
    /// The reclaim's thread ends this many reads of its pid after the stop.
    pid_reads: Mutex<u32>,
    sync_time: Duration,
}

impl ReclaimSystem for Fake {
    fn sync(&self) -> io::Result<()> {
        std::thread::sleep(self.sync_time);
        Ok(())
    }

    fn read(&self, path: &Path) -> io::Result<String> {
        if path.ends_with("pid") || path.ends_with("kdamond_pid") {
            let mut reads = self.pid_reads.lock();
            if *reads == 0 {
                return Ok("-1\n".to_string());
            }
            *reads -= 1;
            return Ok("42\n".to_string());
        }
        self.files
            .lock()
            .get(path)
            .cloned()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn write(&self, path: &Path, text: &str) -> io::Result<()> {
        if !self.files.lock().contains_key(path) {
            return Err(io::ErrorKind::NotFound.into());
        }
        self.files
            .lock()
            .insert(path.to_path_buf(), text.to_string());
        self.writes
            .lock()
            .push((path.to_path_buf(), text.to_string()));
        Ok(())
    }

    fn mount_table(&self) -> io::Result<String> {
        Ok(TABLE.to_string())
    }

    fn size(&self, point: &str) -> io::Result<u64> {
        self.sizes
            .get(point)
            .copied()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn trim(&self, point: &str, start: u64, length: u64, minimum: u64) -> io::Result<u64> {
        std::thread::sleep(self.trim_time);
        self.trims
            .lock()
            .push((point.to_string(), start, length, minimum));
        Ok(length / 2)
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

fn fake() -> Fake {
    let fake = Fake {
        sizes: HashMap::from([
            ("/run/agentrun-storage/root".to_string(), 300 << 20),
            ("/data".to_string(), 128 << 20),
        ]),
        ..Fake::default()
    };
    for path in ["/proc/sys/vm/drop_caches", "/proc/sys/vm/compact_memory"] {
        fake.files.lock().insert(path.into(), String::new());
    }
    fake.files.lock().insert(
        "/proc/meminfo".into(),
        "MemTotal: 1000 kB\nActive(file): 100 kB\nInactive(file): 28 kB\n".to_string(),
    );
    fake
}

fn reclaim(fake: Fake) -> (Reclaim, Arc<Fake>) {
    let fake = Arc::new(fake);
    let system: Arc<dyn ReclaimSystem> = Arc::clone(&fake) as Arc<dyn ReclaimSystem>;
    (
        Reclaim::new(system, paths(), Arc::new(ReclaimHold::default())),
        fake,
    )
}

fn request(steps: &[ReclaimStep], budget_ms: u32, round: Option<&str>) -> ReclaimGuestRequest {
    ReclaimGuestRequest {
        generation: 1,
        steps: steps.to_vec(),
        step_budget_ms: budget_ms,
        trim_round: round.map(str::to_string),
    }
}

fn outcomes(response: &ReclaimGuestResponse) -> Vec<(ReclaimStep, ReclaimResult)> {
    response
        .steps
        .iter()
        .map(|step| (step.step, step.outcome))
        .collect()
}

#[test]
fn the_trim_takes_writable_devices_once_and_not_the_scratch_disks() {
    let points = trim_points(&parse_mountinfo(TABLE), &["/dev/vdc".to_string()]);
    assert_eq!(points, vec!["/data", "/run/agentrun-storage/root"]);
}

#[test]
fn the_file_pages_are_active_and_inactive_file() {
    assert_eq!(
        file_pages("Active(file): 100 kB\nInactive(file): 28 kB\n"),
        128 * 1024
    );
}

#[test]
fn the_steps_run_in_order_and_each_answers() {
    let (reclaim, fake) = reclaim(fake());
    let response = reclaim.run(
        &request(
            &[
                ReclaimStep::Sync,
                ReclaimStep::DropCaches,
                ReclaimStep::CompactMemory,
            ],
            1000,
            None,
        ),
        &[],
    );
    assert_eq!(
        outcomes(&response),
        vec![
            (ReclaimStep::Sync, ReclaimResult::Ran),
            (ReclaimStep::DropCaches, ReclaimResult::Ran),
            (ReclaimStep::CompactMemory, ReclaimResult::Ran),
        ]
    );
    assert!(response.steps.iter().all(|step| step.bytes.is_none()));
    assert_eq!(
        *fake.writes.lock(),
        vec![
            (PathBuf::from("/proc/sys/vm/drop_caches"), "3".to_string()),
            (
                PathBuf::from("/proc/sys/vm/compact_memory"),
                "1".to_string()
            ),
        ]
    );
}

#[test]
fn a_step_past_its_budget_times_out_and_the_chain_goes_on() {
    let mut slow = fake();
    slow.sync_time = Duration::from_millis(300);
    let (reclaim, _) = reclaim(slow);
    let response = reclaim.run(
        &request(&[ReclaimStep::Sync, ReclaimStep::DropCaches], 20, None),
        &[],
    );
    assert_eq!(
        outcomes(&response),
        vec![
            (ReclaimStep::Sync, ReclaimResult::TimedOut),
            (ReclaimStep::DropCaches, ReclaimResult::Ran),
        ]
    );
}

#[test]
fn a_knob_the_kernel_lacks_is_unsupported() {
    let fake = fake();
    fake.files
        .lock()
        .remove(Path::new("/proc/sys/vm/compact_memory"));
    let (reclaim, _) = reclaim(fake);
    let response = reclaim.run(&request(&[ReclaimStep::CompactMemory], 1000, None), &[]);
    assert_eq!(
        outcomes(&response),
        vec![(ReclaimStep::CompactMemory, ReclaimResult::Unsupported)]
    );
}

#[test]
fn a_trim_outside_a_round_laps_the_larger_extents() {
    let (reclaim, fake) = reclaim(fake());
    let response = reclaim.run(&request(&[ReclaimStep::Fstrim], 10_000, None), &[]);
    assert_eq!(response.steps[0].outcome, ReclaimResult::Ran);
    let trims = fake.trims.lock().clone();
    // /data (128 MiB) in one range, then the root's 300 MiB in three.
    assert_eq!(trims.len(), 4);
    assert!(trims.iter().all(|trim| trim.3 == TRIM_LARGE_EXTENT));
    assert_eq!(
        trims[0],
        ("/data".to_string(), 0, 128 << 20, TRIM_LARGE_EXTENT)
    );
    assert_eq!(trims[3].1 + trims[3].2, 300 << 20);
    assert_eq!(response.steps[0].bytes, Some(214 << 20));
}

#[test]
fn a_trim_stopped_at_its_budget_goes_on_from_its_cursor() {
    let mut slow = fake();
    slow.trim_time = Duration::from_millis(30);
    let (reclaim, fake) = reclaim(slow);
    let first = reclaim.run(&request(&[ReclaimStep::Fstrim], 5, None), &[]);
    assert_eq!(first.steps[0].outcome, ReclaimResult::TimedOut);
    let done = fake.trims.lock().len();
    assert_eq!(done, 1, "it overruns by one range at most");
    let second = reclaim.run(&request(&[ReclaimStep::Fstrim], 10_000, None), &[]);
    assert_eq!(second.steps[0].outcome, ReclaimResult::Ran);
    let trims = fake.trims.lock().clone();
    // The second goes on at the root, and its lap ends at /data's end.
    assert_eq!(trims[1].0, "/run/agentrun-storage/root");
    assert_eq!(trims[1].1, 0);
    assert_eq!(trims.last().unwrap().0, "/data");
    assert_eq!(trims.len(), 1 + 4);
}

#[test]
fn a_round_sweeps_every_extent_once() {
    let mut slow = fake();
    slow.trim_time = Duration::from_millis(30);
    let (reclaim, fake) = reclaim(slow);
    let first = reclaim.run(&request(&[ReclaimStep::Fstrim], 5, Some("r1")), &[]);
    assert_eq!(first.steps[0].outcome, ReclaimResult::TimedOut);
    let second = reclaim.run(&request(&[ReclaimStep::Fstrim], 10_000, Some("r1")), &[]);
    assert_eq!(second.steps[0].outcome, ReclaimResult::Ran);
    let trims = fake.trims.lock().clone();
    assert_eq!(trims.len(), 4);
    assert!(trims.iter().all(|trim| trim.3 == 0));
    // A swept round answers at once; another name starts again.
    let third = reclaim.run(&request(&[ReclaimStep::Fstrim], 10_000, Some("r1")), &[]);
    assert_eq!(third.steps[0].outcome, ReclaimResult::Ran);
    assert_eq!(third.steps[0].bytes, Some(0));
    assert_eq!(fake.trims.lock().len(), 4);
    reclaim.run(&request(&[ReclaimStep::Fstrim], 10_000, Some("r2")), &[]);
    assert_eq!(fake.trims.lock().len(), 8);
}

#[test]
fn a_stop_of_the_context_waits_for_its_thread_and_holds_it() {
    let fake = fake();
    fake.files
        .lock()
        .insert("/damon/kdamonds/nr_kdamonds".into(), "1\n".to_string());
    fake.files
        .lock()
        .insert("/damon/kdamonds/0/state".into(), "on\n".to_string());
    *fake.pid_reads.lock() = 3;
    let (reclaim, fake) = reclaim(fake);
    let response = reclaim.run(&request(&[ReclaimStep::StopReclaim], 1000, None), &[]);
    assert_eq!(response.steps[0].outcome, ReclaimResult::Ran);
    assert_eq!(
        fake.writes.lock().last().cloned(),
        Some((PathBuf::from("/damon/kdamonds/0/state"), "off".to_string()))
    );
    assert!(reclaim.hold().held.load(Ordering::Relaxed));
    assert_eq!(reclaim.hold().floor.load(Ordering::Relaxed), 128 * 1024);
}

#[test]
fn a_stop_of_the_module_writes_n() {
    let fake = fake();
    fake.files
        .lock()
        .insert("/module/enabled".into(), "Y\n".to_string());
    let (reclaim, fake) = reclaim(fake);
    let response = reclaim.run(&request(&[ReclaimStep::StopReclaim], 1000, None), &[]);
    assert_eq!(response.steps[0].outcome, ReclaimResult::Ran);
    assert_eq!(
        fake.writes.lock().last().cloned(),
        Some((PathBuf::from("/module/enabled"), "N".to_string()))
    );
    // The pacer of a guest restored from this stop goes on in the module's place.
    assert!(reclaim.hold().module.load(Ordering::Relaxed));
    assert!(reclaim.hold().held.load(Ordering::Relaxed));
}

/// A capture may come after the pacer stopped the reclaim: without the hold the pacer could start
/// one between the stop and the cut.
#[test]
fn a_module_the_pacer_stopped_is_held_for_the_capture_too() {
    let fake = fake();
    fake.files
        .lock()
        .insert("/module/enabled".into(), "N\n".to_string());
    let (reclaim, fake) = reclaim(fake);
    reclaim.hold().module.store(true, Ordering::Relaxed);
    let response = reclaim.run(&request(&[ReclaimStep::StopReclaim], 1000, None), &[]);
    assert_eq!(response.steps[0].outcome, ReclaimResult::Ran);
    assert!(fake.writes.lock().is_empty());
    assert!(reclaim.hold().held.load(Ordering::Relaxed));
    assert_eq!(reclaim.hold().floor.load(Ordering::Relaxed), 128 * 1024);
}

#[test]
fn a_thread_that_runs_on_fails_the_stop() {
    let fake = fake();
    fake.files
        .lock()
        .insert("/module/enabled".into(), "Y\n".to_string());
    *fake.pid_reads.lock() = u32::MAX;
    let (reclaim, _) = reclaim(fake);
    let response = reclaim.run(&request(&[ReclaimStep::StopReclaim], 20, None), &[]);
    assert_eq!(response.steps[0].outcome, ReclaimResult::Failed);
    assert!(!reclaim.hold().held.load(Ordering::Relaxed));
}

#[test]
fn a_guest_with_no_reclaim_answers_unsupported() {
    let fake = fake();
    fake.files
        .lock()
        .insert("/module/enabled".into(), "N\n".to_string());
    let (reclaim, _) = reclaim(fake);
    let response = reclaim.run(&request(&[ReclaimStep::StopReclaim], 1000, None), &[]);
    assert_eq!(response.steps[0].outcome, ReclaimResult::Unsupported);
}

/// Needs Linux and root, and changes the host it runs on: the steps over the kernel's own files
/// write back its dirty pages, drop its page cache, compact its memory and trim its writable
/// filesystems, as a guest's reclaim does.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs root; drops the host's page cache, compacts its memory and trims its filesystems"]
fn the_steps_run_over_a_real_kernel() {
    let reclaim = Reclaim::new(
        Arc::new(KernelReclaim),
        ReclaimPaths::of_guest(),
        Arc::default(),
    );
    let file = || file_pages(&std::fs::read_to_string("/proc/meminfo").unwrap());
    let before = file();
    let response = reclaim.run(
        &ReclaimGuestRequest {
            generation: 1,
            steps: vec![
                ReclaimStep::Sync,
                ReclaimStep::DropCaches,
                ReclaimStep::CompactMemory,
                ReclaimStep::Fstrim,
            ],
            step_budget_ms: 60_000,
            trim_round: None,
        },
        &[],
    );
    let after = file();
    let points = trim_points(
        &parse_mountinfo(&std::fs::read_to_string("/proc/self/mountinfo").unwrap()),
        &[],
    );
    eprintln!("file pages {before} -> {after} bytes; trim points {points:?}");
    for step in &response.steps {
        eprintln!(
            "{:?}: {:?} in {} ms, {:?} bytes",
            step.step, step.outcome, step.elapsed_ms, step.bytes
        );
    }
    let outcome = |wanted: ReclaimStep| {
        response
            .steps
            .iter()
            .find(|step| step.step == wanted)
            .map(|step| step.outcome)
    };
    for step in [
        ReclaimStep::Sync,
        ReclaimStep::DropCaches,
        ReclaimStep::CompactMemory,
    ] {
        assert_eq!(outcome(step), Some(ReclaimResult::Ran), "{step:?}");
    }
    // A filesystem whose device discards nothing refuses the trim as unsupported.
    assert!(
        matches!(
            outcome(ReclaimStep::Fstrim),
            Some(ReclaimResult::Ran | ReclaimResult::Unsupported)
        ),
        "{:?}",
        response.steps
    );
    assert!(after < before, "the drop gave back no file page");
}
