use super::*;

#[test]
fn a_cgroup_kill_is_read_from_its_record() {
    let record = "3,1234,567890,-;Memory cgroup out of memory: Killed process 4321 (python3) total-vm:123456kB, anon-rss:1000kB, file-rss:24kB, shmem-rss:0kB, UID:1000 pgtables:200kB oom_score_adj:0\n SUBSYSTEM=memory";
    let kill = parse_kill(record, 77).unwrap();
    assert_eq!(
        kill,
        OomKill {
            pid: 4321,
            process: "python3".to_string(),
            at_unix_ms: 77,
            scope: OomScope::Cgroup,
            rss_bytes: Some(1024 * 1024),
        }
    );
}

#[test]
fn a_guest_kill_and_a_name_with_parentheses() {
    let kill = parse_kill("Out of memory: Killed process 9 (a (b) c) total-vm:1kB", 0).unwrap();
    assert_eq!(kill.scope, OomScope::Guest);
    assert_eq!(kill.process, "a (b) c");
    assert_eq!(kill.rss_bytes, None);
}

#[test]
fn other_records_are_not_kills() {
    assert_eq!(parse_kill("6,1,2,-;eth0: link up", 0), None);
    assert_eq!(parse_kill("Killed process x (y)", 0), None);
    assert_eq!(parse_kill("Killed process 5 no-name", 0), None);
}

#[test]
fn a_long_name_is_cut_to_64_characters() {
    let name = "n".repeat(100);
    let kill = parse_kill(&format!("Out of memory: Killed process 1 ({name})"), 0).unwrap();
    assert_eq!(kill.process.len(), COMMAND_MAX);
}

#[test]
fn the_record_counts_every_kill_and_keeps_the_latest_32() {
    let record = OomRecord::default();
    for pid in 1..=40 {
        record.record(OomKill {
            pid,
            process: String::new(),
            at_unix_ms: 0,
            scope: OomScope::Early,
            rss_bytes: None,
        });
    }
    let (count, kept) = record.snapshot();
    assert_eq!(count, 40);
    assert_eq!(kept.len(), KEPT);
    assert_eq!(kept[0].pid, 9);
    assert_eq!(kept[31].pid, 40);
    assert_eq!(
        serde_json::to_value(&kept[0]).unwrap()["scope"],
        serde_json::json!("early")
    );
}

#[test]
fn the_last_kill_is_named_for_a_time() {
    let record = OomRecord::default();
    let long = std::time::Duration::from_secs(60);
    assert_eq!(record.killed_within(long), None);
    for pid in [41, 42] {
        record.record(OomKill {
            pid,
            process: "tail".to_owned(),
            at_unix_ms: 1,
            scope: OomScope::Cgroup,
            rss_bytes: None,
        });
    }
    assert_eq!(record.killed_within(long), Some(42));
    assert_eq!(record.killed_within(std::time::Duration::ZERO), None);
}

/// The kernel and the guard may end one process at the same moment, in either order.
#[test]
fn one_process_ended_twice_is_one_kill() {
    let kill = |pid, scope| OomKill {
        pid,
        process: "tail".to_owned(),
        at_unix_ms: 1,
        scope,
        rss_bytes: None,
    };
    let record = OomRecord::default();
    assert!(record.record(kill(41, OomScope::Cgroup)));
    assert!(!record.record(kill(41, OomScope::Early)));
    assert!(record.record(kill(42, OomScope::Early)));
    assert!(!record.record(kill(42, OomScope::Cgroup)));
    assert!(!record.record(kill(41, OomScope::Cgroup)));
    let (count, kept) = record.snapshot();
    assert_eq!(count, 2);
    let scopes: Vec<OomScope> = kept.iter().map(|kill| kill.scope).collect();
    assert_eq!(scopes, [OomScope::Cgroup, OomScope::Early]);
}

#[test]
fn the_kernels_table_of_processes_is_kept_with_its_largest_rows() {
    let told = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let (kernel, record) = log();
    let counted = std::sync::Arc::clone(&told);
    record.on_kill(move || {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    let write = |line: &str| {
        kernel.send(format!("6,1,1,-;{line}").as_bytes()).unwrap();
        assert!(record.catch_up());
    };
    // A row outside a table is a line like any other.
    write("[      9]     0     9     1000      999    98304        0             0 early");
    write("Tasks state (memory values in pages):");
    write("[  pid  ]   uid  tgid total_vm      rss pgtables_bytes swapents oom_score_adj name");
    for pid in 1..=40u64 {
        let rss = if pid == 7 { 70_000 } else { pid };
        write(&format!(
            "[{pid:7}]     0 {pid:5}     2000 {rss:8}    98304        0             0 p{pid}"
        ));
    }
    // A newer kernel has more columns behind the resident pages, and a name may be long.
    let long = "é".repeat(200);
    write(&format!(
        "[     77]     0    77     2000    80000    79000     1000        0    98304        0   0 {long}"
    ));
    write("eth0: link up");
    assert_eq!(record.take_tasks(), None, "no kill yet");
    write("Memory cgroup out of memory: Killed process 77 (p77) total-vm:1kB, anon-rss:8kB");
    assert_eq!(told.load(std::sync::atomic::Ordering::SeqCst), 1);
    let rows = record.take_tasks().unwrap();
    assert_eq!(rows.len(), TASKS_KEPT);
    assert!(rows[0].starts_with("[     77]") && rows[0].len() <= TASK_ROW_MAX);
    assert!(rows[1].ends_with(" p7") && rows[2].ends_with(" p40"));
    assert!(rows[31].ends_with(" p11"), "{}", rows[31]);
    assert_eq!(record.take_tasks(), None, "given once");
    // A kill without a table leaves none.
    write("Out of memory: Killed process 78 (p78) total-vm:1kB");
    assert_eq!(record.take_tasks(), None);
    assert_eq!(told.load(std::sync::atomic::Ordering::SeqCst), 2);
}

/// The kernel's log as a test writes it: one record to a read, and no wait at its end.
fn log() -> (std::os::unix::net::UnixDatagram, OomRecord) {
    let (kernel, log) = std::os::unix::net::UnixDatagram::pair().unwrap();
    log.set_nonblocking(true).unwrap();
    let log = std::fs::File::from(std::os::fd::OwnedFd::from(log));
    (kernel, OomRecord::reading(log))
}

#[test]
fn an_end_reads_what_the_log_has_and_nothing_older_than_the_process() {
    let (kernel, record) = log();
    let before = Instant::now();
    assert!(record.catch_up());
    assert!(!record.killed_since(4242, before));
    kernel.send(b"6,1,1,-;eth0: link up").unwrap();
    kernel
        .send(b"3,2,2,-;Out of memory: Killed process 4242 (hog) total-vm:9kB, anon-rss:8kB")
        .unwrap();
    assert!(record.catch_up());
    assert!(record.killed_since(4242, before));
    assert!(!record.killed_since(4243, before));
    // A process that got the PID afterwards was not killed.
    assert!(!record.killed_since(4242, Instant::now()));
    assert_eq!(record.snapshot().0, 1);
    // Without a log there is nothing to wait for.
    assert!(OomRecord::default().catch_up());
}
