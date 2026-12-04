#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn entry(pid: i32, dir: &Path) -> IndexEntry {
    IndexEntry {
        pid,
        container: format!("c{pid}"),
        socket: dir.join(format!("{pid}.sock")),
        log: dir.join(format!("{pid}.log")),
    }
}

fn process(proc: &Path, pid: i32, first: &str) {
    let dir = proc.join(pid.to_string());
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("cmdline"), format!("{first}\0--boot\0")).unwrap();
}

#[test]
fn an_entry_reads_back_as_written() {
    let dir = Path::new("/run/agentrun/sentries");
    let written = entry(12, dir);
    let text = written.text().unwrap();
    assert_eq!(
        text,
        "pid=12\ncontainer=c12\nsocket=/run/agentrun/sentries/12.sock\nlog=/run/agentrun/sentries/12.log\n"
    );
    assert_eq!(IndexEntry::parse(&text).unwrap(), written);
}

#[test]
fn an_entry_missing_a_field_or_its_pid_is_none() {
    assert!(IndexEntry::parse("pid=12\ncontainer=web\n").is_none());
    assert!(IndexEntry::parse("pid=x\ncontainer=web\nsocket=s\nlog=l\n").is_none());
}

#[test]
fn a_field_that_holds_a_line_break_has_no_entry() {
    let mut broken = entry(3, Path::new("/run"));
    broken.container = "web\npid=4".to_owned();
    assert!(broken.text().is_none());
    let mut broken = entry(3, Path::new("/run"));
    broken.log = PathBuf::from("/run/a\rb.log");
    assert!(broken.text().is_none());
}

#[test]
fn a_listing_names_live_sentries_by_rising_pid() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("index");
    let proc = dir.path().join("proc");
    fs::create_dir_all(&index).unwrap();
    for pid in [30, 7, 12] {
        fs::write(
            index.join(pid.to_string()),
            entry(pid, dir.path()).text().unwrap(),
        )
        .unwrap();
    }
    process(&proc, 30, "/usr/local/bin/agentrun-sentry");
    process(&proc, 7, "agentrun-sentry");
    // A pid another program took: a crashed launcher's entry.
    process(&proc, 12, "/bin/sh");
    // A file named other than its pid, and a write in progress.
    fs::write(index.join("40"), entry(41, dir.path()).text().unwrap()).unwrap();
    fs::write(
        index.join(".50.partial"),
        entry(50, dir.path()).text().unwrap(),
    )
    .unwrap();
    let listed = SentryIndex::at(&index).list_under(&proc);
    let pids: Vec<i32> = listed.iter().map(|entry| entry.pid).collect();
    assert_eq!(pids, vec![7, 30]);
    assert_eq!(listed[0], entry(7, dir.path()));
    assert!(
        SentryIndex::at(dir.path().join("none"))
            .list_under(&proc)
            .is_empty()
    );
}

#[test]
fn a_listing_asks_the_reader_for_each_first_argument() {
    let dir = tempfile::tempdir().unwrap();
    for pid in [5, 9] {
        fs::write(
            dir.path().join(pid.to_string()),
            entry(pid, dir.path()).text().unwrap(),
        )
        .unwrap();
    }
    let listed = SentryIndex::at(dir.path())
        .list(|pid| (pid == 9).then(|| b"/opt/agentrun-sentry".to_vec()));
    assert_eq!(listed, vec![entry(9, dir.path())]);
    assert_eq!(SentryIndex::of_guest().dir, PathBuf::from(INDEX_DIR));
}
