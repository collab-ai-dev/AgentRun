use super::*;

fn entry(pid: i32) -> IndexEntry {
    IndexEntry {
        pid,
        container: format!("c{pid}"),
        socket: PathBuf::from(format!("/run/r/c{pid}/sentry.sock")),
        log: PathBuf::from(format!("/run/r/c{pid}/sentry.log")),
    }
}

#[test]
fn an_entry_reads_back_as_written() {
    let dir = tempfile::Builder::new().prefix("i").tempdir().unwrap();
    let index = GuestIndex::at(dir.path().join("index"));
    index.write(&entry(42)).unwrap();
    let text = fs::read_to_string(index.dir.join("42")).unwrap();
    assert_eq!(
        text,
        "pid=42\ncontainer=c42\nsocket=/run/r/c42/sentry.sock\nlog=/run/r/c42/sentry.log\n"
    );
    assert_eq!(IndexEntry::parse(&text), Some(entry(42)));
    let mode = fs::metadata(index.dir.join("42"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o644);
    assert_eq!(
        fs::metadata(&index.dir).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert!(!index.dir.join(".42.partial").exists());
    index.remove(42).unwrap();
    index.remove(42).unwrap();
    assert!(!index.dir.join("42").exists());
}

#[test]
fn a_line_break_in_a_field_is_refused() {
    let dir = tempfile::Builder::new().prefix("i").tempdir().unwrap();
    let index = GuestIndex::at(dir.path());
    let mut e = entry(1);
    e.container = "a\nb".to_owned();
    assert!(index.write(&e).is_err());
}

#[test]
fn a_listing_keeps_entries_of_running_sentries() {
    let dir = tempfile::Builder::new().prefix("i").tempdir().unwrap();
    let index = GuestIndex::at(dir.path());
    for pid in [30, 7, 12] {
        index.write(&entry(pid)).unwrap();
    }
    // An entry whose name is not its pid.
    fs::write(dir.path().join("99"), entry(98).text().unwrap()).unwrap();
    let list = index.list(|pid| match pid {
        7 | 30 | 99 => Some(b"/agentrun/bin/agentrun-sentry".to_vec()),
        12 => Some(b"/bin/sh".to_vec()),
        _ => None,
    });
    let pids: Vec<i32> = list.iter().map(|e| e.pid).collect();
    assert_eq!(pids, vec![7, 30]);
}
