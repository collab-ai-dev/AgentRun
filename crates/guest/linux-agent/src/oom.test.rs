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
