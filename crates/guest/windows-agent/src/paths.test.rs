use super::*;

#[test]
fn drive_paths_are_taken() {
    for path in [
        r"C:\Windows\System32\cmd.exe",
        "c:/Users/agent/file.txt",
        r"D:\",
        r"C:\Program Files\AgentRun\agent\agentrun-agent-windows.exe",
    ] {
        assert!(check_drive_path(path).is_ok(), "{path}");
    }
}

#[test]
fn other_paths_are_refused() {
    for path in [
        "",
        "cmd.exe",
        r"Windows\System32",
        r"\Windows",
        r"\\server\share\file",
        r"\\?\C:\file",
        r"\\.\PhysicalDrive0",
        "C:relative",
        r"C:\file.txt:stream",
        "/usr/bin/env",
        "C:\\a\0b",
        "1:\\x",
    ] {
        assert!(check_drive_path(path).is_err(), "{path:?}");
    }
}

#[test]
fn a_parent_is_before_the_last_separator() {
    assert_eq!(parent_of(r"C:\dir\file"), Some(r"C:\dir"));
    assert_eq!(parent_of("C:/dir/sub/file"), Some("C:/dir/sub"));
    assert_eq!(parent_of("file"), None);
}
