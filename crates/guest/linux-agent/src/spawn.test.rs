use std::time::Duration;

use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::{RunAs, RunAsUser};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

fn launcher(dir: &std::path::Path) -> Launcher {
    let passwd = dir.join("passwd");
    std::fs::write(
        &passwd,
        "root:x:0:0:root:/root:/bin/sh\nuser:x:1000:1000::/home/user:/bin/sh\n",
    )
    .unwrap();
    let group = dir.join("group");
    std::fs::write(&group, "root:x:0:\n").unwrap();
    Launcher {
        passwd_path: passwd.to_str().unwrap().to_string(),
        group_path: group.to_str().unwrap().to_string(),
        children: Arc::new(Mutex::new(HashSet::new())),
        privileged: false,
        reaped: Arc::new(tokio::sync::Notify::new()),
    }
}

fn spec(argv: &[&str], kind: LaunchKind) -> LaunchSpec {
    LaunchSpec {
        kind,
        argv: argv.iter().map(|arg| (*arg).to_string()).collect(),
        env: vec![("GREETING".to_string(), "hi".to_string())],
        cwd: Some("/".to_string()),
        run_as: None,
        confinement: None,
        oom_score_adj: None,
    }
}

async fn start(launcher: &Launcher, spec: LaunchSpec) -> Result<SpawnedProcess, SpawnError> {
    let births = Births::start().unwrap();
    let on_birth = launcher.clone();
    match births
        .run(move || start_blocking(&on_birth, spec))
        .await
        .unwrap()
    {
        Ok(started) => drive(launcher, started),
        Err(error) => Err(error),
    }
}

async fn read_all(output: &mut ProcessOutput) -> Vec<u8> {
    let mut out = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), output.read_to_end(&mut out))
        .await
        .unwrap()
        .unwrap();
    out
}

#[tokio::test]
async fn a_process_with_pipes_runs_its_command_with_its_environment() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let mut process = start(
        &launcher,
        spec(
            &[
                "/bin/sh",
                "-c",
                "read line; echo \"$GREETING $line $HOME\"; echo err >&2; exit 3",
            ],
            LaunchKind::Pipes,
        ),
    )
    .await
    .unwrap();
    assert!(launcher.children.lock().contains(&process.pid));
    let mut input = process.input.take().unwrap();
    input.write_all(b"there\n").await.unwrap();
    input.shutdown().await.unwrap();
    drop(input);
    let mut outputs = std::mem::take(&mut process.outputs);
    assert_eq!(outputs[0].0, OutputStream::Stdout);
    assert_eq!(read_all(&mut outputs[0].1).await, b"hi there /root\n");
    assert_eq!(read_all(&mut outputs[1].1).await, b"err\n");
    let exit = tokio::time::timeout(Duration::from_secs(10), process.control.exited())
        .await
        .unwrap();
    assert_eq!(exit.code, 3);
    process.control.reap();
    assert!(!launcher.children.lock().contains(&process.pid));
}

#[tokio::test]
async fn a_kill_reaches_the_process_group() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let process = start(&launcher, spec(&["/bin/sleep", "30"], LaunchKind::Pipes))
        .await
        .unwrap();
    process.control.signal(Signal::Kill).unwrap();
    let exit = tokio::time::timeout(Duration::from_secs(10), process.control.exited())
        .await
        .unwrap();
    assert_eq!(exit.code, 137);
    process.control.reap();
    // A group that is gone answers an error.
    assert!(process.control.signal(Signal::Terminate).is_err());
    assert!(process.control.resize(1, 1).is_err());
}

#[tokio::test]
async fn a_pty_session_is_its_terminal_and_resizes() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let mut process = start(
        &launcher,
        spec(
            &["/bin/sh", "-c", "stty size; test -t 0 && echo terminal"],
            LaunchKind::Pty {
                rows: 33,
                columns: 99,
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(process.outputs.len(), 1);
    assert_eq!(process.outputs[0].0, OutputStream::Pty);
    let mut output = process.outputs.pop().unwrap().1;
    let text = String::from_utf8(read_all(&mut output).await).unwrap();
    assert!(text.contains("33 99"), "{text:?}");
    assert!(text.contains("terminal"), "{text:?}");
    let exit = tokio::time::timeout(Duration::from_secs(10), process.control.exited())
        .await
        .unwrap();
    assert_eq!(exit.code, 0);
    process.control.resize(40, 120).unwrap();
    process.control.reap();
}

#[tokio::test]
async fn a_missing_program_is_refused_before_any_child_exists() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let error = start(&launcher, spec(&["/no/such/program"], LaunchKind::Pipes))
        .await
        .unwrap_err();
    assert_eq!(error.error.code, AgentErrorCode::InvalidRequest);
    assert!(
        error.error.message.contains("No such file or directory"),
        "{}",
        error.error.message
    );
    assert!(!error.indeterminate);
    assert!(launcher.children.lock().is_empty());
}

#[tokio::test]
async fn confinement_and_a_user_the_agent_cannot_become_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let mut confined = spec(&["/bin/true"], LaunchKind::Pipes);
    confined.confinement = Some(agentrun_guest_wire::operations::Confinement::Hardened(
        Default::default(),
    ));
    let error = start(&launcher, confined).await.unwrap_err();
    assert_eq!(error.error.code, AgentErrorCode::Unsupported);
    let mut user = spec(&["/bin/true"], LaunchKind::Pipes);
    user.run_as = Some(RunAs::User(RunAsUser {
        name: "user".to_string(),
    }));
    let error = start(&launcher, user).await.unwrap_err();
    assert_eq!(error.error.code, AgentErrorCode::Unsupported);
    let mut unknown = spec(&["/bin/true"], LaunchKind::Pipes);
    unknown.run_as = Some(RunAs::User(RunAsUser {
        name: "nobody-here".to_string(),
    }));
    let error = start(&launcher, unknown).await.unwrap_err();
    assert_eq!(error.error.code, AgentErrorCode::InvalidRequest);
}

#[tokio::test]
async fn an_oom_score_adjustment_is_written_as_the_child_starts() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let mut adjusted = spec(
        &[
            "/bin/sh",
            "-c",
            "cat /proc/self/oom_score_adj 2>/dev/null || echo none",
        ],
        LaunchKind::Pipes,
    );
    adjusted.oom_score_adj = Some(500);
    let result = start(&launcher, adjusted).await;
    if cfg!(target_os = "linux") {
        let mut process = result.unwrap();
        let mut output = process.outputs.remove(0).1;
        assert_eq!(read_all(&mut output).await, b"500\n");
    } else {
        // No /proc: the hook's open fails and the start is refused.
        assert!(result.is_err());
    }
}

#[test]
fn an_exit_code_is_the_status_or_128_plus_the_signal() {
    assert_eq!(exit_code(Some(0), None), 0);
    assert_eq!(exit_code(Some(255), None), 255);
    assert_eq!(exit_code(None, Some(9)), 137);
    assert_eq!(exit_code(None, Some(15)), 143);
    assert_eq!(exit_code(None, None), -1);
}
