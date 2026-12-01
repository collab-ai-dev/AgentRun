use super::*;

#[test]
fn an_end_as_an_exit_status() {
    assert_eq!(exit_code(ExitStatus::Exited(7)), 7);
    assert_eq!(exit_code(ExitStatus::Exited(256 + 3)), 3);
    assert_eq!(exit_code(ExitStatus::Signaled(9)), 137);
    assert_eq!(exit_code(ExitStatus::Signaled(15)), 143);
    assert_eq!(exit_code(ExitStatus::Signaled(64)), 192);
    assert_eq!(exit_code(ExitStatus::Signaled(200)), 255);
}

#[test]
fn the_filter_file_ends_with_its_log_byte() {
    let dir = tempfile::Builder::new().prefix("e").tempdir().unwrap();
    let path = dir.path().join("seccomp.bpf");
    assert_eq!(read_filter(&path).unwrap(), None);
    std::fs::write(&path, [6, 0, 0, 0, 0, 0, 0xff, 0x7f, 1]).unwrap();
    let f = read_filter(&path).unwrap().unwrap();
    assert!(f.log);
    assert_eq!(f.program.len(), 8);
}
