use std::os::unix::fs::PermissionsExt;

use super::*;

fn subject() -> Subject {
    Subject(Arc::new(AuditSubject {
        sandbox: "sbx".into(),
        tenant: "t0a1b2c3".into(),
        run: 2,
        admission: 9,
        policy: "sha256:00".into(),
    }))
}

#[test]
fn records_are_json_lines_with_no_absent_field_and_rotate() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("egress.audit");
    let log = AuditLog::open(&file, "w1", 400, 64).unwrap();
    for flow in 0..8 {
        if flow == 4 {
            // A second batch, so the writer meets its bound between writes.
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let mut record = AuditRecord::new(
            AuditEvent::Decision,
            AuditProtocol::Http,
            flow,
            subject(),
            1_000,
        );
        record.decision = Some(AuditDecision::Deny);
        record.reason = Some("not_allowed");
        record.method = Some("GET".into());
        record.path = Some("/x".into());
        log.record(record);
    }
    log.close();
    let path = audit_path(&file, "w1");
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let mut rotated = path.as_os_str().to_owned();
    rotated.push(".1");
    let rotated = std::path::PathBuf::from(rotated);
    assert!(rotated.exists(), "the file rotated past its bound");
    let text =
        std::fs::read_to_string(&path).unwrap() + &std::fs::read_to_string(&rotated).unwrap();
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(!lines.is_empty());
    let first = &lines[0];
    assert_eq!(first["event"], "decision");
    assert_eq!(first["protocol"], "http");
    assert_eq!(first["sandbox"], "sbx");
    assert_eq!(first["decision"], "deny");
    assert!(first.get("bytes_up").is_none());
}

fn output(path: &Path, file: File, size: u64) -> Output {
    Output {
        path: path.to_owned(),
        file,
        size,
        rotate_bytes: 8,
        torn: false,
    }
}

#[test]
fn a_line_that_was_not_written_whole_is_no_part_of_the_next_one() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("audit");
    std::fs::write(&path, "{\"a\"").unwrap();
    // It takes no write: it is open to be read.
    let mut output = output(&path, File::open(&path).unwrap(), 0);
    assert!(output.write(b"{}\n").is_err());
    output.file = open_append(&path).unwrap();
    output.write(b"{}\n").unwrap();
    output.write(b"{}\n").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, "{\"a\"\n{}\n{}\n");
}

#[test]
fn a_file_that_is_gone_as_it_is_to_be_rotated_is_begun_again() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("audit");
    let mut output = output(&path, open_append(&path).unwrap(), 8);
    std::fs::remove_file(&path).unwrap();
    output.write(b"{}\n").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n");
}

#[test]
fn the_denial_log_bucket_holds_back_and_reports_the_count() {
    let now = Instant::now();
    let mut log = DenialLog::new(now);
    for _ in 0..20 {
        assert_eq!(log.admit(now), Some(0));
    }
    assert_eq!(log.admit(now), None);
    assert_eq!(log.admit(now), None);
    assert_eq!(log.admit(now + DENIAL_TOKEN), Some(2));
}
