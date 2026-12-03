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
    assert_eq!(sample.top[0].rss_bytes, 900 * PAGE);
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
fn a_new_kill_samples_below_the_watermark() {
    let dir = tempfile::tempdir().unwrap();
    fake_proc(dir.path(), 0);
    let (recorder, oom) = recorder(dir.path());
    oom.record(kill());
    recorder.request(&request(100), ANSWER_MOST);
    let mut sampler = Sampler::default();
    // The first look takes the kills it finds as seen.
    recorder.look_now(&mut sampler);
    oom.record(kill());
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
