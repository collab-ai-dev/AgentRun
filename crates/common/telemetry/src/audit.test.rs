use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::*;

#[derive(Serialize)]
struct Event {
    n: u32,
}

fn lines(path: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(path).unwrap();
    text.lines().map(str::to_owned).collect()
}

#[test]
fn events_are_lines_of_a_file_that_others_cannot_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.log");
    for n in 0..2 {
        // A process that starts again goes on at the end.
        let log = AuditLog::open(&path).unwrap();
        log.record(&Event { n });
        log.stop();
    }
    assert_eq!(lines(&path), [r#"{"n":0}"#, r#"{"n":1}"#]);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let nowhere = AuditLog::open(&dir.path().join("none").join("audit.log"));
    assert!(matches!(nowhere, Err(Error::AuditFile { .. })));
}

#[test]
fn a_full_file_is_set_aside_and_the_oldest_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.log");
    let mut file = Rotated::open(&path, 10, 3).unwrap();
    for n in 0..5 {
        file.write_all(format!("line {n}\n").as_bytes()).unwrap();
    }
    assert_eq!(lines(&path), ["line 4"]);
    assert_eq!(lines(&dir.path().join("audit.log.1")), ["line 3"]);
    assert_eq!(lines(&dir.path().join("audit.log.2")), ["line 2"]);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
}

/// A disk that takes no byte until it is let go.
#[derive(Clone, Default)]
struct Stuck(Arc<Mutex<Vec<u8>>>);

impl Write for Stuck {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_disk_that_hangs_holds_up_nobody() {
    let disk = Stuck::default();
    let log = AuditLog::over(disk.clone(), 8).unwrap();
    let held = disk.0.lock();
    let before = AUDIT_EVENTS_DROPPED.get(());
    let began = Instant::now();
    for n in 0..10_000 {
        log.record(&Event { n });
    }
    assert!(began.elapsed() < Duration::from_secs(2));
    // The queue holds eight and the writer has a batch in its hands.
    let dropped = AUDIT_EVENTS_DROPPED.get(()) - before;
    assert!(dropped > 0 && dropped < 10_000, "{dropped}");
    drop(held);
    log.stop();
    let written = disk.0.lock().iter().filter(|b| **b == b'\n').count() as u64;
    assert_eq!(written + dropped, 10_000);
}
