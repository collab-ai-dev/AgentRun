use std::os::unix::net::UnixListener;

use super::*;

#[test]
fn the_poll_schedule_doubles_from_50_us_to_2_ms() {
    let schedule: Vec<Duration> = PollSchedule::default().take(8).collect();
    assert_eq!(schedule[0], Duration::from_micros(50));
    assert_eq!(schedule[1], Duration::from_micros(100));
    assert_eq!(schedule[5], Duration::from_micros(1600));
    assert_eq!(schedule[6], Duration::from_millis(2));
    assert_eq!(schedule[7], Duration::from_millis(2));
}

#[test]
fn a_listening_socket_ends_the_wait() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("api.sock");
    let binder = {
        let path = path.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            let listener = UnixListener::bind(&path).unwrap();
            listener.accept().unwrap();
        })
    };
    let stream = wait_for_api_socket(&path, Instant::now(), Duration::from_secs(5), || None);
    assert!(stream.is_ok());
    binder.join().unwrap();
}

#[test]
fn an_exit_fails_the_wait_at_once_and_a_timeout_after_the_bound() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("api.sock");
    let started = Instant::now();
    let error = wait_for_api_socket(&path, started, Duration::from_secs(30), || {
        Some(ExitStatus::Exited(1))
    })
    .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(error.to_string().contains("exited with 1"), "{error}");
    assert_eq!(error.disposition(), agentrun_error::Disposition::NotApplied);

    let started = Instant::now();
    let error =
        wait_for_api_socket(&path, started, Duration::from_millis(30), || None).unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(30));
    assert!(
        error.to_string().contains("did not listen within 30 ms"),
        "{error}"
    );
    let waited = agentrun_error::ErrorExt::retry_after(&error).unwrap();
    assert!(waited >= Duration::from_millis(30));
}

#[test]
fn diagnostics_render_on_one_line_and_join_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("vmm.log");
    std::fs::write(&log, "booting\npanic: no kvm\n").unwrap();
    let diagnostics = SpawnDiagnostics::collect(u32::MAX, None, Some(&log));
    let rendered = diagnostics.render();
    assert!(
        rendered.contains("vmm.log=booting panic: no kvm"),
        "{rendered}"
    );
    let error = spawn_wait_error(
        crate::pool::spawn_wait_failed(Duration::from_millis(5), "no socket"),
        &diagnostics,
    );
    assert!(error.to_string().contains("no socket [vmm.log="), "{error}");
    assert!(agentrun_error::ErrorExt::retry_after(&error).is_some());
}

/// The Linux collection reads this process's own `/proc` entries.
#[cfg(target_os = "linux")]
#[test]
fn diagnostics_read_the_process_on_linux() {
    let diagnostics = SpawnDiagnostics::collect(std::process::id(), None, None);
    assert!(
        diagnostics
            .entries
            .iter()
            .any(|(source, _)| source == "proc.stat")
    );
    assert!(
        diagnostics
            .entries
            .iter()
            .any(|(source, _)| source.starts_with("task."))
    );
}
