use super::*;

#[test]
fn the_environment_is_roots_with_the_requests_values_over_it() {
    let env = environment(&[
        ("PATH".to_string(), "/opt/bin".to_string()),
        ("LANG".to_string(), "C".to_string()),
    ]);
    let get = |name: &str| {
        env.iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(get("PATH"), Some("/opt/bin"));
    assert_eq!(get("HOME"), Some(ROOT_HOME));
    assert_eq!(get("USER"), Some("root"));
    assert_eq!(get("LANG"), Some("C"));
    assert_eq!(environment(&[]).len(), 5);
}

#[test]
fn the_working_directory_is_the_requests_or_roots_home() {
    assert_eq!(working_directory(Some("/tmp"), true), "/tmp");
    assert_eq!(working_directory(None, true), ROOT_HOME);
    assert_eq!(working_directory(None, false), "/");
}

#[test]
fn a_program_resolves_to_an_absolute_path() {
    let exists = |path: &Path| [Path::new("/usr/bin/env"), Path::new("/work/tool")].contains(&path);
    assert_eq!(
        resolve_program("env", "/bin:/usr/bin", "/", exists),
        Some(PathBuf::from("/usr/bin/env"))
    );
    assert_eq!(
        resolve_program("/usr/bin/env", "", "/", exists),
        Some(PathBuf::from("/usr/bin/env"))
    );
    assert_eq!(
        resolve_program("./tool", "/bin", "/work", exists),
        Some(PathBuf::from("/work/./tool"))
    );
    assert_eq!(
        resolve_program("missing", "/bin:/usr/bin", "/", exists),
        None
    );
    assert_eq!(resolve_program("", "/usr/bin", "/", exists), None);
    assert_eq!(resolve_program("env", "::", "/", exists), None);
}

#[test]
fn an_exit_code_is_the_status_or_128_and_the_signal() {
    assert_eq!(exit_code_of_status(0), 0);
    assert_eq!(exit_code_of_status(3 << 8), 3);
    assert_eq!(exit_code_of_status(255 << 8), 255);
    assert_eq!(exit_code_of_status(9), 137);
    assert_eq!(exit_code_of_status(15), 143);
    assert_eq!(exit_code_of_status(0x7f), -1);
}

#[test]
fn a_missing_program_is_an_invalid_request() {
    let refusal = spawn_refusal(&std::io::ErrorKind::NotFound.into(), "nope");
    assert_eq!(
        refusal.error.code,
        agentrun_guest_wire::AgentErrorCode::InvalidRequest
    );
    assert!(!refusal.indeterminate);
    let exhausted = spawn_refusal(&std::io::Error::from_raw_os_error(libc::EAGAIN), "x");
    assert!(exhausted.error.retryable);
}

#[test]
fn the_executable_check_reads_the_mode() {
    assert!(is_executable(Path::new("/bin/sh")));
    assert!(!is_executable(Path::new("/")));
    assert!(!is_executable(Path::new("/nonexistent/program")));
}

#[test]
fn the_gate_starts_a_command() {
    let gate = SpawnGate::default();
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "exit 0"]);
    let status = gate.spawn(&mut command).unwrap().wait().unwrap();
    assert!(status.success());
    drop(gate.hold());
}
