#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agentrun_guest_wire::operations::{OomKill, OomScope};

use super::*;

/// A `/proc` of three processes and a workload cgroup.
fn fake_proc(dir: &Path, busy: u64) {
    let proc = dir.join("proc");
    std::fs::create_dir_all(&proc).unwrap();
    std::fs::write(
        proc.join("stat"),
        format!("cpu  {busy} 0 0 {} 10 0 0 5 0 0\ncpu0 1 0 0 1 0 0 0 0\nprocs_running 3\nprocs_blocked 1\n", 1000 + busy / 9),
    )
    .unwrap();
    std::fs::write(
        proc.join("meminfo"),
        "MemTotal:        1024000 kB\nMemFree:  100 kB\nMemAvailable:  2000 kB\nAnonPages:  300 kB\nShmem: 10 kB\n",
    )
    .unwrap();
    std::fs::write(proc.join("loadavg"), "1.50 0.25 0.05 2/80 999\n").unwrap();
    std::fs::write(proc.join("uptime"), "12.34 40.00\n").unwrap();
    for (pid, comm, rss_pages, ticks) in [
        (1, "init", 100, 5),
        (20, "a) (b", 900, 7),
        (30, "busy", 10, 10),
    ] {
        let process = proc.join(pid.to_string());
        std::fs::create_dir_all(&process).unwrap();
        // pid (comm) state ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt
        // utime stime cutime cstime priority nice threads itrealvalue starttime vsize rss
        std::fs::write(
            process.join("stat"),
            format!("{pid} ({comm}) S 1 1 1 0 -1 0 0 0 0 0 {ticks} 0 0 0 20 0 2 0 100 4096 {rss_pages}\n"),
        )
        .unwrap();
        // size resident shared text lib data dt: the summed count a row reports, above the
        // stat line's; process 30 has none, as a process that ended after the walk.
        if pid != 30 {
            std::fs::write(
                process.join("statm"),
                format!("4096 {} 10 1 0 100 0\n", rss_pages + 50),
            )
            .unwrap();
        }
        std::fs::write(process.join("oom_score_adj"), "-500\n").unwrap();
        let mut cmdline = format!("/bin/{pid}\0--flag\0").into_bytes();
        cmdline.extend(std::iter::repeat_n(b'x', 400));
        std::fs::write(process.join("cmdline"), cmdline).unwrap();
    }
    let workload = dir.join("workload");
    std::fs::create_dir_all(&workload).unwrap();
    std::fs::write(
        workload.join("memory.stat"),
        "anon 400000\nfile 100000\nkernel 50000\nshmem 50000\npgmajfault 3\nworkingset_refault_file 4\n",
    )
    .unwrap();
    std::fs::write(
        workload.join("memory.events"),
        "low 0\nhigh 0\nmax 2\noom 0\noom_kill 0\n",
    )
    .unwrap();
    std::fs::write(workload.join("memory.max"), "1000000\n").unwrap();
    std::fs::write(workload.join("memory.current"), "600000\n").unwrap();
    std::fs::write(proc.join("online"), "0-1,3\n").unwrap();
}

fn recorder(dir: &Path) -> (Recorder, Arc<OomRecord>) {
    let oom = Arc::new(OomRecord::default());
    let recorder = Recorder::new(
        DiagnosticsPaths {
            proc: dir.join("proc"),
            cpu_online: dir.join("proc/online"),
            workload: Some(dir.join("workload")),
            root: dir.to_path_buf(),
            sentry_index: dir.join("index"),
        },
        Arc::new(GuardShared::default()),
        Arc::clone(&oom),
    );
    (recorder, oom)
}

fn request(watermark_percent: u32) -> GetDiagnosticsRequest {
    GetDiagnosticsRequest {
        lease_ms: 60_000,
        period_ms: 60_000,
        top_n: 1,
        include_cmdline: None,
        watermark_percent,
        ack_offer: None,
        sentry: None,
    }
}

fn kill() -> OomKill {
    OomKill {
        pid: 7,
        process: "hog".to_string(),
        at_unix_ms: 1,
        scope: OomScope::Cgroup,
        rss_bytes: None,
    }
}

#[test]
fn a_guest_below_the_watermark_takes_no_sample() {
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    let (recorder, _) = recorder(dir.path());
    recorder.request(&request(90), ANSWER_MOST);
    let mut sampler = Sampler::default();
    recorder.look_now(&mut sampler);
    recorder.look_now(&mut sampler);
    assert!(
        recorder
            .request(&request(90), ANSWER_MOST)
            .samples
            .is_empty()
    );
    recorder.forget();
}

#[test]
fn a_guest_past_the_watermark_is_sampled() {
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    let (recorder, _) = recorder(dir.path());
    // The workload holds 500,000 bytes it cannot reclaim of 1,000,000: 50 percent.
    recorder.request(&request(50), ANSWER_MOST);
    let mut sampler = Sampler::default();
    recorder.look_now(&mut sampler);
    let answer = recorder.request(&request(50), ANSWER_MOST);
    assert_eq!(answer.samples.len(), 1);
    let sample = &answer.samples[0];
    assert_eq!(sample.trigger, DiagnosticTrigger::Timer);
    assert_eq!(sample.memory.total_bytes, 1_024_000 * 1024);
    assert_eq!(sample.memory.anon_bytes, 300 * 1024);
    assert_eq!(sample.online_cpus, 3);
    assert_eq!(sample.load1_milli, 1500);
    assert_eq!(sample.load5_milli, 250);
    assert_eq!(sample.uptime_ms, 12_340);
    assert_eq!((sample.procs_running, sample.procs_blocked), (3, 1));
    assert_eq!((sample.process_count, sample.thread_count), (3, 6));
    let workload = sample.workload.as_ref().unwrap();
    assert_eq!(workload.limit_bytes, 1_000_000);
    assert_eq!(workload.current_bytes, 600_000);
    assert_eq!(workload.max_events, 2);
    assert_eq!(workload.file_refaults, 4);
    // The largest, then the busiest since it started: no sample saw it before.
    assert_eq!(sample.top.len(), 2);
    assert_eq!(sample.top[0].comm, "a) (b");
    assert_eq!(sample.top[1].comm, "busy");
    assert_eq!(sample.top[1].cpu_ms, 100);
    // Its row's resident count is its statm's.
    assert_eq!(sample.top[0].rss_bytes, 950 * PAGE);
    assert_eq!(sample.top[0].oom_score_adj, -500);
    assert_eq!(sample.top[0].cmdline, None);
    assert!(sample.root_total_bytes.is_some());
    recorder.forget();
}

#[test]
fn busy_cpus_pass_the_watermark_and_the_busiest_process_joins_the_largest() {
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    let (recorder, _) = recorder(dir.path());
    let mut asked = request(60);
    asked.include_cmdline = Some(true);
    recorder.request(&asked, ANSWER_MOST);
    let mut sampler = Sampler::default();
    recorder.look_now(&mut sampler);
    // 9,000 of 10,000 ticks busy since the look before; process 30 used 90 ticks.
    fake_proc(dir.path(), 9000);
    std::fs::write(
        dir.path().join("proc/30/stat"),
        "30 (busy) R 1 1 1 0 -1 0 0 0 0 0 100 0 0 0 20 0 1 0 100 4096 10\n",
    )
    .unwrap();
    recorder.look_now(&mut sampler);
    let answer = recorder.request(&asked, ANSWER_MOST);
    assert_eq!(answer.samples.len(), 1);
    let sample = &answer.samples[0];
    assert_eq!(sample.cpu.busy_permille, 900);
    let names: Vec<&str> = sample
        .top
        .iter()
        .map(|process| process.comm.as_str())
        .collect();
    assert_eq!(names, vec!["a) (b", "busy"]);
    // No sample saw it before: its CPU since it started.
    assert_eq!(sample.top[1].cpu_ms, 1000);
    let cmdline = sample.top[0].cmdline.as_ref().unwrap();
    assert!(cmdline.starts_with("/bin/20 --flag x"));
    assert_eq!(cmdline.len(), CMDLINE_MOST);

    // The next sample counts from this one.
    fake_proc(dir.path(), 18_000);
    std::fs::write(
        dir.path().join("proc/30/stat"),
        "30 (busy) R 1 1 1 0 -1 0 0 0 0 0 150 0 0 0 20 0 1 0 100 4096 10\n",
    )
    .unwrap();
    recorder.look_now(&mut sampler);
    let answer = recorder.request(&asked, ANSWER_MOST);
    let last = answer.samples.last().unwrap();
    assert_eq!(last.top[1].cpu_ms, 500);
    recorder.forget();
}

#[test]
fn the_walk_ranks_by_stat_and_each_row_reads_its_statm() {
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    // Process 1's stat line reads 100 pages, its statm 2,000.
    std::fs::write(dir.path().join("proc/1/statm"), "5000 2000 10 1 0 100 0\n").unwrap();
    let (recorder, _) = recorder(dir.path());
    recorder.request(&request(50), ANSWER_MOST);
    let mut sampler = Sampler::default();
    recorder.look_now(&mut sampler);
    let rows = |sample: &DiagnosticSample| -> Vec<(u64, u64)> {
        sample
            .top
            .iter()
            .map(|process| (process.pid, process.rss_bytes / PAGE))
            .collect()
    };
    // One largest by the stat lines (process 20), and the busiest (process 30).
    let answer = recorder.request(&request(50), ANSWER_MOST);
    assert_eq!(rows(&answer.samples[0]), vec![(20, 950), (30, 10)]);
    // Two largest: process 1 joins and leads by its statm.
    let mut asked = request(50);
    asked.top_n = 2;
    asked.ack_offer = Some(answer.offer);
    recorder.request(&asked, ANSWER_MOST);
    let mut sampler = Sampler::default();
    recorder.look_now(&mut sampler);
    let answer = recorder.request(&asked, ANSWER_MOST);
    assert_eq!(
        rows(answer.samples.last().unwrap()),
        vec![(1, 2000), (20, 950), (30, 10)]
    );
    recorder.forget();
}

#[test]
fn a_new_kill_samples_below_the_watermark() {
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    let (recorder, oom) = recorder(dir.path());
    oom.record(kill());
    // The test looks by hand: a kill would wake the thread to a look of its own.
    recorder.shared.state.lock().looking = true;
    recorder.request(&request(100), ANSWER_MOST);
    let mut sampler = Sampler::default();
    // The first look takes the kills it finds as seen.
    recorder.look_now(&mut sampler);
    let another = OomKill { pid: 71, ..kill() };
    assert!(oom.record(another));
    recorder.look_now(&mut sampler);
    let answer = recorder.request(&request(100), ANSWER_MOST);
    assert_eq!(answer.samples.len(), 1);
    assert_eq!(answer.samples[0].trigger, DiagnosticTrigger::Event);
    assert_eq!(answer.samples[0].kills.len(), 1);
    // An OOM event of the workload samples too.
    std::fs::write(
        dir.path().join("workload/memory.events"),
        "max 3\noom 1\noom_kill 1\n",
    )
    .unwrap();
    recorder.look_now(&mut sampler);
    recorder.look_now(&mut sampler);
    let answer = recorder.request(&request(100), ANSWER_MOST);
    assert_eq!(answer.samples.len(), 2);
    assert!(answer.samples[1].kills.is_empty());
    recorder.forget();
}

fn bare(seq: u64) -> DiagnosticSample {
    DiagnosticSample {
        seq,
        at_unix_ms: 0,
        uptime_ms: 0,
        trigger: DiagnosticTrigger::Timer,
        period_ms: 1000,
        top_n: 1,
        online_cpus: 1,
        load1_milli: 0,
        load5_milli: 0,
        load15_milli: 0,
        procs_running: 0,
        procs_blocked: 0,
        process_count: 0,
        thread_count: 0,
        truncated: false,
        cpu: cpu_since(None, CpuTimes::default()),
        memory: parse_memory(""),
        workload: None,
        guard: DiagnosticGuard {
            early_kills: 0,
            rescues: 0,
            rescued: false,
            early_kill: true,
        },
        root_used_bytes: None,
        root_total_bytes: None,
        top: Vec::new(),
        kills: Vec::new(),
        kernel_tasks: None,
    }
}

#[test]
fn an_answer_offers_again_until_a_request_confirms_it() {
    let mut state = State {
        slots: 8,
        ..State::default()
    };
    state.keep(bare(0));
    state.keep(bare(0));
    let first = state.answer(ANSWER_MOST);
    assert_eq!(
        first.samples.iter().map(|s| s.seq).collect::<Vec<_>>(),
        vec![1, 2]
    );
    state.keep(bare(0));
    // Not confirmed: offered again, with the new one.
    let second = state.answer(ANSWER_MOST);
    assert_eq!(second.samples.len(), 3);
    assert_ne!(second.offer, first.offer);
    // The first offer confirmed: only what it did not hold.
    state.confirm(first.offer);
    let third = state.answer(ANSWER_MOST);
    assert_eq!(
        third.samples.iter().map(|s| s.seq).collect::<Vec<_>>(),
        vec![3]
    );
    state.confirm(third.offer);
    assert!(state.answer(ANSWER_MOST).samples.is_empty());
    // An unknown offer confirms nothing.
    state.keep(bare(0));
    state.confirm(999);
    assert_eq!(state.answer(ANSWER_MOST).samples.len(), 1);
}

#[test]
fn the_ring_overwrites_its_oldest_and_counts_it() {
    let mut state = State {
        slots: 8,
        ..State::default()
    };
    for _ in 0..11 {
        state.keep(bare(0));
    }
    let answer = state.answer(ANSWER_MOST);
    assert_eq!(answer.overwritten, 3);
    assert_eq!(answer.samples.first().unwrap().seq, 4);
    // A small room answers the oldest that fit, and at least one.
    let small = state.answer(1);
    assert_eq!(small.samples.len(), 1);
    assert_eq!(small.samples[0].seq, 4);
}

#[test]
fn the_ring_covers_ninety_seconds_in_eight_to_sixty_four_slots() {
    assert_eq!(slots_for(Duration::from_secs(1)), 64);
    assert_eq!(slots_for(Duration::from_secs(2)), 45);
    assert_eq!(slots_for(Duration::from_secs(10)), 9);
    assert_eq!(slots_for(Duration::from_secs(60)), 8);
}

#[test]
fn the_files_parse() {
    assert_eq!(online_cpus("0-3,5\n"), 5);
    assert_eq!(online_cpus("0\n"), 1);
    assert_eq!(online_cpus(""), 0);
    let stat =
        parse_proc_stat(9, "9 (x) y) Z 4 0 0 0 0 0 0 0 0 0 3 4 0 0 0 0 5 0 0 0 2\n").unwrap();
    assert_eq!(stat.comm, "x) y");
    assert_eq!(
        (stat.state.as_str(), stat.ppid, stat.ticks, stat.threads),
        ("Z", 4, 7, 5)
    );
    assert_eq!(stat.rss_bytes, 2 * PAGE);
    assert!(parse_proc_stat(9, "9 (x").is_none());
    let (times, running, blocked) = parse_stat("cpu 1 2 3 4 5 6 7 8 9 10\nprocs_running 2\n");
    assert_eq!(times.total, 36);
    assert_eq!((times.idle, times.iowait, times.steal), (4, 5, 8));
    assert_eq!((running, blocked), (2, 0));
    let text = "é".repeat(200);
    let cut = cmdline_text(text.as_bytes());
    assert!(cut.len() <= CMDLINE_MOST && cut.len() >= CMDLINE_MOST - 1);
    assert_eq!(cmdline_text(b"a\0b\0"), "a b");
    assert_eq!(keyed("anon 5\nfile 6\n", "file"), 6);
    assert_eq!(keyed("anon 5\n", "kernel"), 0);
}

#[test]
fn a_request_out_of_its_bounds_is_refused() {
    let mut asked = request(50);
    asked.period_ms = 1000;
    asked.lease_ms = 1000;
    assert!(check(&asked).is_ok());
    for change in [
        |r: &mut GetDiagnosticsRequest| r.period_ms = 999,
        |r: &mut GetDiagnosticsRequest| r.period_ms = 60_001,
        |r: &mut GetDiagnosticsRequest| r.lease_ms = 0,
        |r: &mut GetDiagnosticsRequest| r.top_n = 0,
        |r: &mut GetDiagnosticsRequest| r.top_n = 33,
        |r: &mut GetDiagnosticsRequest| r.watermark_percent = 101,
    ] {
        let mut bad = asked;
        change(&mut bad);
        assert!(check(&bad).is_err(), "{bad:?}");
    }
    let many = GetSentryDumpsRequest {
        containers: Some(vec!["c".to_string(); 65]),
    };
    assert!(check_dumps(&many).is_err());
    assert!(check_dumps(&GetSentryDumpsRequest { containers: None }).is_ok());
}

#[test]
fn the_thread_looks_while_leased_and_ends_with_the_lease() {
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    let (recorder, _) = recorder(dir.path());
    let asked = GetDiagnosticsRequest {
        lease_ms: 400,
        period_ms: 20,
        ..request(0)
    };
    recorder.request(&asked, ANSWER_MOST);
    assert!(looking(&recorder));
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = 0;
    while seen < 2 {
        assert!(Instant::now() < deadline, "the thread took no samples");
        std::thread::sleep(Duration::from_millis(20));
        seen = recorder.shared.state.lock().ring.len();
    }
    // With no request for the lease's length the thread ends.
    while looking(&recorder) {
        assert!(Instant::now() < deadline, "the thread outlived its lease");
        std::thread::sleep(Duration::from_millis(20));
    }
    // A restore forgets the samples, and a request starts the looks again.
    recorder.forget();
    assert!(recorder.request(&asked, ANSWER_MOST).samples.is_empty());
    assert!(looking(&recorder));
    recorder.forget();
}

#[test]
fn a_kill_is_looked_at_at_once_and_a_row_of_them_once_a_second() {
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    let (recorder, oom) = recorder(dir.path());
    oom.record(kill());
    // The next look by the period is up to a minute away, and the guest is below its watermark.
    recorder.request(&request(100), ANSWER_MOST);
    let asked = Instant::now();
    let kept = || recorder.shared.state.lock().ring.clone();
    let wait = |samples: usize| {
        while kept().len() < samples {
            assert!(asked.elapsed() < Duration::from_secs(20), "no look");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    for pid in 100..110 {
        assert!(oom.record(OomKill { pid, ..kill() }));
    }
    let killed = Instant::now();
    wait(1);
    assert!(killed.elapsed() < Duration::from_secs(1));
    // What the first look did not see, one more does, a second later.
    std::thread::sleep(Duration::from_millis(1500));
    let samples = kept();
    assert!(samples.len() <= 2, "{}", samples.len());
    let kills: usize = samples.iter().map(|sample| sample.kills.len()).sum();
    assert_eq!(kills, 10);
    assert!(
        samples
            .iter()
            .all(|sample| sample.trigger == DiagnosticTrigger::Event)
    );
    recorder.forget();
}

#[test]
fn a_request_for_the_sentries_with_none_answers_an_empty_list() {
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    let (recorder, _) = recorder(dir.path());
    let asked = GetDiagnosticsRequest {
        sentry: Some(true),
        ..request(100)
    };
    let answer = recorder.answer(&asked);
    assert_eq!(answer.sentries, Some(Vec::new()));
    assert!(recorder.answer(&request(100)).sentries.is_none());
    assert!(
        recorder
            .dumps(&GetSentryDumpsRequest { containers: None })
            .sentries
            .is_empty()
    );
    recorder.forget();
}

/// The test's own cgroup, where cgroup v2 is mounted and its memory controller reaches it.
#[cfg(target_os = "linux")]
fn own_cgroup() -> Option<std::path::PathBuf> {
    let text = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let path = text.lines().find_map(|line| line.strip_prefix("0::"))?;
    let dir = Path::new("/sys/fs/cgroup").join(path.trim_start_matches('/'));
    dir.join("memory.current").exists().then_some(dir)
}

/// Needs Linux: a look over the files a real kernel writes, this host's own, reads every field
/// where the fakes put it.
#[cfg(target_os = "linux")]
#[test]
fn a_look_over_a_real_kernel_s_files_reads_every_field() {
    let dir = tempfile::tempdir().unwrap();
    let workload = own_cgroup();
    let recorder = Recorder::new(
        DiagnosticsPaths {
            proc: "/proc".into(),
            cpu_online: "/sys/devices/system/cpu/online".into(),
            workload: workload.clone(),
            root: "/".into(),
            sentry_index: dir.path().join("index"),
        },
        Arc::new(GuardShared::default()),
        Arc::new(OomRecord::default()),
    );
    let mut asked = request(0);
    asked.top_n = 3;
    asked.include_cmdline = Some(true);
    recorder.request(&asked, ANSWER_MOST);
    let mut sampler = Sampler::default();
    recorder.look_now(&mut sampler);
    let answer = recorder.request(&asked, ANSWER_MOST);
    recorder.forget();
    assert_eq!(
        answer.samples.len(),
        1,
        "a watermark of 0 samples every look"
    );
    let sample = &answer.samples[0];
    let memory = &sample.memory;
    assert!(memory.total_bytes > 0, "{memory:?}");
    for part in [
        memory.free_bytes,
        memory.available_bytes,
        memory.anon_bytes,
        memory.cached_bytes,
        memory.slab_bytes,
    ] {
        assert!(part > 0 && part <= memory.total_bytes, "{memory:?}");
    }
    let parallel = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
    assert!(
        sample.online_cpus >= parallel,
        "{} online",
        sample.online_cpus
    );
    assert!(sample.uptime_ms > 0);
    assert!(sample.procs_running >= 1, "the look itself runs");
    assert!(sample.process_count >= 3 && sample.thread_count >= sample.process_count);
    assert!(sample.cpu.busy_permille <= 1000, "{:?}", sample.cpu);
    assert!(sample.top.len() >= 3, "{:?}", sample.top);
    for process in &sample.top {
        assert!(process.pid > 0 && !process.comm.is_empty(), "{process:?}");
        assert_eq!(process.state.len(), 1, "{process:?}");
        assert!(process.threads >= 1, "{process:?}");
    }
    assert!(sample.top[0].rss_bytes > 0, "{:?}", sample.top[0]);
    assert!(
        sample.top[0]
            .cmdline
            .as_ref()
            .is_some_and(|c| !c.is_empty()),
        "{:?}",
        sample.top[0]
    );
    let total = sample.root_total_bytes.unwrap();
    assert!(total > 0 && sample.root_used_bytes.unwrap() <= total);
    match (&workload, &sample.workload) {
        (Some(_), Some(cgroup)) => {
            assert!(cgroup.current_bytes > 0, "{cgroup:?}");
            assert!(cgroup.limit_bytes > 0, "{cgroup:?}");
            assert!(cgroup.anon_bytes + cgroup.file_bytes > 0, "{cgroup:?}");
        }
        (None, None) => {}
        (asked, read) => panic!("the cgroup {asked:?} read as {read:?}"),
    }
    // This thread's own line, against what the kernel says of it elsewhere. The process's line
    // states its main thread, which waits while the harness runs tests on threads of their own;
    // the thread reading its own line runs.
    let own = parse_proc_stat(
        std::process::id(),
        &std::fs::read_to_string("/proc/thread-self/stat").unwrap(),
    )
    .unwrap();
    let comm = std::fs::read_to_string("/proc/thread-self/comm").unwrap();
    assert_eq!(own.comm, comm.trim_end_matches('\n'));
    assert_eq!(own.state, "R");
    assert_eq!(own.ppid, u64::from(std::os::unix::process::parent_id()));
    assert!(own.threads >= 1);
    // The resident count a row reports, this process's statm, against VmRSS: the kernel sums its
    // per-CPU counters for both (a stat line reads them unsummed, short by tens of MiB on a host
    // of many CPUs). Read moments apart while other tests allocate: a page size other than the
    // kernel's would be a factor of 4 or more.
    let rss = statm_rss_bytes(Path::new("/proc/self")).unwrap();
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let rss_kib = meminfo_field(&status, "VmRSS") / 1024;
    let ratio = rss as f64 / (rss_kib * 1024) as f64;
    assert!(
        (0.5..2.0).contains(&ratio),
        "statm rss {rss} against VmRSS {rss_kib} KiB"
    );
}

/// The agent's sentry, as diagnostics read it: what it was asked.
#[derive(Default)]
struct FakeOwn {
    asked: Mutex<Vec<u8>>,
}

impl OwnSentry for FakeOwn {
    fn log(&self) -> Option<agentrun_agent_core::sentries::OwnLog> {
        Some(agentrun_agent_core::sentries::OwnLog {
            serial: 1,
            first: 0,
            bytes: b"{\"event\":\"start\"}\n".to_vec(),
            running: true,
        })
    }

    fn ask(
        &self,
        request: &agentrun_sentry_control::Request,
        _wait: Duration,
    ) -> Result<agentrun_sentry_control::Reply, String> {
        use agentrun_sentry_control::{HealthReport, Reply, Request};
        self.asked.lock().push(request.kind());
        Ok(match request {
            Request::Health => Reply::Health(HealthReport {
                bound_ms: 180_000,
                ..HealthReport::default()
            }),
            Request::Metrics => Reply::Metrics(Vec::new()),
            _ => Reply::Done,
        })
    }

    fn dump_target(&self) -> Option<(i32, PathBuf)> {
        None
    }
}

fn health_asks(own: &FakeOwn) -> usize {
    let health = agentrun_sentry_control::Request::Health.kind();
    own.asked
        .lock()
        .iter()
        .filter(|kind| **kind == health)
        .count()
}

#[test]
fn each_look_of_a_lease_asks_the_agents_sentry_its_check_and_none_runs_without_one() {
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    let (recorder, _) = recorder(dir.path());
    let own = Arc::new(FakeOwn::default());
    recorder.attach_sentry(Arc::clone(&own) as Arc<dyn OwnSentry>);
    let mut sampler = Sampler::default();
    // No lease: no look, no check.
    recorder.look_now(&mut sampler);
    assert_eq!(health_asks(&own), 0);
    recorder.request(&request(100), ANSWER_MOST);
    // Below the watermark a look takes no sample, and still asks (the lease's own thread may
    // have looked too).
    recorder.look_now(&mut sampler);
    recorder.look_now(&mut sampler);
    assert!(health_asks(&own) >= 2);
    recorder.forget();
    let asked = health_asks(&own);
    recorder.look_now(&mut sampler);
    assert_eq!(health_asks(&own), asked);
}

#[test]
fn the_agents_sentry_comes_first_in_a_drain_and_a_dump() {
    use agentrun_guest_wire::operations::SentryLauncher;
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    let (recorder, _) = recorder(dir.path());
    recorder.attach_sentry(Arc::new(FakeOwn::default()));
    let asked = GetDiagnosticsRequest {
        sentry: Some(true),
        ..request(100)
    };
    let sentries = recorder.answer(&asked).sentries.unwrap();
    assert_eq!(sentries.len(), 1);
    assert_eq!(sentries[0].launcher, SentryLauncher::Agent);
    assert_eq!(sentries[0].container, None);
    assert_eq!(sentries[0].health.timeout_ms, 180_000);
    assert_eq!(sentries[0].log, "{\"event\":\"start\"}\n");
    let dumps = recorder.dumps(&GetSentryDumpsRequest { containers: None });
    assert_eq!(dumps.sentries.len(), 1);
    assert_eq!(dumps.sentries[0].launcher, SentryLauncher::Agent);
    let named = recorder.dumps(&GetSentryDumpsRequest {
        containers: Some(vec!["c1".to_string()]),
    });
    assert!(
        named
            .sentries
            .iter()
            .all(|sentry| sentry.launcher != SentryLauncher::Agent)
    );
    recorder.forget();
}
