#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write as _;

use super::*;

fn entry_text(pid: i32, dir: &Path) -> String {
    format!(
        "pid={pid}\ncontainer=c{pid}\nsocket={}\nlog={}\n",
        dir.join(format!("{pid}.sock")).display(),
        dir.join(format!("{pid}.log")).display()
    )
}

fn process(proc: &Path, pid: i32, first: &str) {
    let dir = proc.join(pid.to_string());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cmdline"), format!("{first}\0--boot\0")).unwrap();
}

#[test]
fn an_entry_parses_from_its_lines() {
    let entry = parse_entry("pid=12\ncontainer=web\nsocket=/run/s.sock\nlog=/run/s.log\n").unwrap();
    assert_eq!(entry.pid, 12);
    assert_eq!(entry.container, "web");
    assert_eq!(entry.socket, PathBuf::from("/run/s.sock"));
    assert!(parse_entry("pid=12\ncontainer=web\n").is_none());
    assert!(parse_entry("pid=x\ncontainer=web\nsocket=s\nlog=l\n").is_none());
}

#[test]
fn the_index_names_live_sentries_by_rising_pid() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("index");
    let proc = dir.path().join("proc");
    std::fs::create_dir_all(&index).unwrap();
    for pid in [30, 7, 12] {
        std::fs::write(index.join(pid.to_string()), entry_text(pid, dir.path())).unwrap();
    }
    process(&proc, 30, "/usr/local/bin/agentrun-sentry");
    process(&proc, 7, "agentrun-sentry");
    // A pid reused by another program: a crashed launcher's entry.
    process(&proc, 12, "/bin/sh");
    // A file named other than its pid, and a partial write.
    std::fs::write(index.join("40"), entry_text(41, dir.path())).unwrap();
    std::fs::write(index.join(".50.partial"), entry_text(50, dir.path())).unwrap();
    let found: Vec<i32> = read_index(&index, &proc)
        .iter()
        .map(|entry| entry.pid)
        .collect();
    assert_eq!(found, vec![7, 30]);
    assert!(read_index(&dir.path().join("none"), &proc).is_empty());
}

#[test]
fn a_log_is_read_past_its_cursor_once_an_answer_is_confirmed() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("s.log");
    std::fs::write(&log, "one\ntwo\nthr").unwrap();
    let mut cursors = Cursors::default();
    let (text, dropped) = cursors.read("oci:1", &log, 1024, 1).unwrap();
    // An unended line waits.
    assert_eq!((text.as_str(), dropped), ("one\ntwo\n", 0));
    // Not confirmed: the same lines again.
    let (text, _) = cursors.read("oci:1", &log, 1024, 2).unwrap();
    assert_eq!(text, "one\ntwo\n");
    cursors.confirm(1);
    let mut file = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
    file.write_all(b"ee\nfour\n").unwrap();
    let (text, _) = cursors.read("oci:1", &log, 1024, 3).unwrap();
    assert_eq!(text, "three\nfour\n");
    cursors.confirm(3);
    let (text, _) = cursors.read("oci:1", &log, 1024, 4).unwrap();
    assert_eq!(text, "");
}

#[test]
fn a_log_past_the_room_answers_its_newest_whole_lines_and_counts_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("s.log");
    std::fs::write(&log, "aaaa\nbbbb\ncccc\n").unwrap();
    let mut cursors = Cursors::default();
    let (text, dropped) = cursors.read("oci:1", &log, 7, 1).unwrap();
    assert_eq!(text, "cccc\n");
    assert_eq!(dropped, 10);
    cursors.confirm(1);
    // A log shorter than its cursor is a new one.
    std::fs::write(&log, "new\n").unwrap();
    let (text, dropped) = cursors.read("oci:1", &log, 1024, 2).unwrap();
    assert_eq!((text.as_str(), dropped), ("new\n", 0));
}

#[test]
fn the_cursors_of_gone_sentries_are_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("s.log");
    std::fs::write(&log, "one\n").unwrap();
    let mut cursors = Cursors::default();
    cursors.read("oci:1", &log, 1024, 1).unwrap();
    cursors.confirm(1);
    cursors.keep_only(&["oci:2".to_string()]);
    let (text, _) = cursors.read("oci:1", &log, 1024, 2).unwrap();
    assert_eq!(text, "one\n");
}

#[test]
fn a_sentry_that_does_not_answer_is_reported_with_its_log_and_why() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("index");
    let proc = dir.path().join("proc");
    std::fs::create_dir_all(&index).unwrap();
    std::fs::write(index.join("7"), entry_text(7, dir.path())).unwrap();
    process(&proc, 7, "agentrun-sentry");
    std::fs::write(dir.path().join("7.log"), "{\"msg\":\"up\"}\n").unwrap();
    let mut cursors = Cursors::default();
    let reports = drain(&index, &proc, &mut cursors, 1);
    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!(report.launcher, SentryLauncher::Oci);
    assert_eq!(report.container.as_deref(), Some("c7"));
    assert_eq!(report.log, "{\"msg\":\"up\"}\n");
    assert!(report.error.as_deref().unwrap().contains("did not answer"));
    assert_eq!(report.dump, None);

    let dumps = dumps(&index, &proc, Some(&["other".to_string()]));
    assert!(dumps.is_empty());
    let dumps = super::dumps(&index, &proc, None);
    assert_eq!(dumps.len(), 1);
    assert_eq!(dumps[0].log, "{\"msg\":\"up\"}\n");
    assert!(dumps[0].error.is_some());
}

#[test]
fn a_watchdog_check_converts_to_the_wire() {
    let health = health_of(HealthReport {
        bound_ms: 5000,
        table_busy: true,
        async_stuck_ms: 0,
        items: vec![agentrun_sentry_control::HealthItem {
            thread: Some(agentrun_sentry_control::ThreadInfo {
                pid: 3,
                tid: 4,
                host_tid: 40,
                comm: "app".to_string(),
                call: Some(9),
                ..Default::default()
            }),
            request: String::new(),
            stuck_ms: 6000,
        }],
    });
    assert_eq!(health.timeout_ms, 5000);
    assert!(health.table_busy);
    assert_eq!(health.async_stuck_ms, Some(0));
    assert_eq!(health.stuck[0].host_tid, Some(40));
    assert_eq!(health.stuck[0].call, Some(9));
    assert_eq!(health.stuck[0].request, None);
    let mut errors = Vec::new();
    let metric = metric_of(MetricSample {
        name: "calls".to_string(),
        kind: MetricKind::Counter,
        labels: vec![("kind".to_string(), "read".to_string())],
        value: 5,
    });
    assert_eq!(metric.kind, SentryMetricKind::Counter);
    assert_eq!(
        fit_metrics(vec![metric.clone()], 1024, &mut errors).len(),
        1
    );
    assert!(fit_metrics(vec![metric], 8, &mut errors).is_empty());
    assert_eq!(errors.len(), 1);
}
