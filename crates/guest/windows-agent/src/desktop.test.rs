// The helper stand-ins are shell scripts.
#![cfg(unix)]

use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, Stdio};
use std::time::Instant;

use parking_lot::Mutex;

use super::*;
use crate::platform::ProcessControl;

struct Script {
    child: Mutex<Child>,
    is_killed: Arc<Mutex<bool>>,
}

impl ProcessControl for Script {
    fn kill(&self) -> std::io::Result<()> {
        *self.is_killed.lock() = true;
        self.child.lock().kill()
    }

    fn wait(&self) -> std::io::Result<u32> {
        loop {
            if let Some(status) = self.child.lock().try_wait()? {
                let code = status.code().or(status.signal()).unwrap_or(-1);
                return Ok(code.cast_unsigned());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn end_descendants(&self) {}
}

/// A helper that runs `body`, and whether it was killed.
fn script(body: &str) -> (Spawned, Arc<Mutex<bool>>) {
    let mut child = Command::new("/bin/sh")
        .args(["-c", body])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let is_killed = Arc::new(Mutex::new(false));
    let spawned = Spawned {
        pid: child.id(),
        stdin: Box::new(child.stdin.take().unwrap()),
        stdout: Box::new(child.stdout.take().unwrap()),
        stderr: Box::new(child.stderr.take().unwrap()),
        control: Arc::new(Script {
            child: Mutex::new(child),
            is_killed: Arc::clone(&is_killed),
        }),
    };
    (spawned, is_killed)
}

#[test]
fn a_fork_is_revoked_through_the_helper() {
    let (helper, is_killed) = script(
        r#"read request
case "$request" in *'"operation":"fork"'*'"sandbox_id":"child"'*) ;; *) exit 1;; esac
printf '%s' '{"grant_id":"0123456789abcdef0123456789abcdef","username":"agentrun-desktop","state":"unclaimed","port":3389,"certificate_sha256":null}'"#,
    );
    revoke(helper, "child", Duration::from_secs(10)).unwrap();
    assert!(!*is_killed.lock());
}

#[test]
fn a_refusal_carries_what_the_helper_said_and_no_more_than_its_bound() {
    let (helper, _) = script("cat >/dev/null; echo 'the account is locked' >&2; exit 1");
    let error = revoke(helper, "child", Duration::from_secs(10)).unwrap_err();
    assert!(
        error.message.ends_with("the account is locked"),
        "{error:?}"
    );
    let (helper, _) = script("cat >/dev/null; yes no | head -c 200000 >&2; exit 1");
    let error = revoke(helper, "child", Duration::from_secs(10)).unwrap_err();
    assert!(error.message.len() < MAX_ERROR_TEXT_BYTES + 100);
    let (helper, _) = script("cat >/dev/null; printf 'not json'");
    assert!(revoke(helper, "child", Duration::from_secs(10)).is_err());
}

#[test]
fn a_silent_helper_is_ended_at_its_deadline() {
    let (helper, is_killed) = script("exec sleep 30");
    let asked = Instant::now();
    let error = revoke(helper, "child", Duration::from_millis(200)).unwrap_err();
    assert!(error.retryable, "{error:?}");
    assert!(*is_killed.lock());
    assert!(asked.elapsed() < Duration::from_secs(10));
}

#[test]
fn the_helper_is_known_by_its_file_in_any_case() {
    let runs = |program: &str| is_helper(&[program.to_string()]);
    let path = Helper::Windows.path();
    assert!(runs(path) && runs(&path.to_uppercase()));
    assert!(runs(
        r"C:/Program Files/AgentRun/agent/agentrun-desktop-windows.exe"
    ));
    assert!(runs("agentrun-desktop-windows.exe"));
    assert!(!runs(r"C:\Windows\System32\cmd.exe") && !is_helper(&[]));
}

#[test]
fn a_desktop_is_known_by_its_record() {
    assert!(!has_desktop(Path::new(
        "/nonexistent/agentrun/ownership.json"
    )));
    assert!(has_desktop(Path::new("/")));
}
