//! A binary's report: run it with a deadline and read what it printed.

// The Linux probes are the only callers outside the tests.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How often a running probe binary is checked.
const POLL: Duration = Duration::from_millis(5);

/// Runs `program` with `args`, and returns what it printed on standard output and then standard
/// error. A binary that cannot start, exits with a failure or runs past `timeout` (it is then
/// killed) answers why.
pub(crate) fn run_bounded(
    program: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{} does not start: {error}", program.display()))?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let status = wait_until(&mut child, Instant::now().checked_add(timeout));
    // Past the deadline the readers are left behind: a descendant may still hold the pipes.
    let output = || format!("{}{}", collect(stdout), collect(stderr));
    match status {
        Some(Ok(status)) if status.success() => Ok(output()),
        Some(Ok(status)) => Err(format!(
            "{} {} exited with {status}: {:?}",
            program.display(),
            args.join(" "),
            output().lines().next().unwrap_or("").trim()
        )),
        Some(Err(error)) => Err(format!(
            "{} cannot be waited for: {error}",
            program.display()
        )),
        None => Err(format!(
            "{} {} ran past {} ms and was killed",
            program.display(),
            args.join(" "),
            timeout.as_millis()
        )),
    }
}

/// Waits for `child` until `deadline`; kills it and answers `None` past it.
fn wait_until(
    child: &mut Child,
    deadline: Option<Instant>,
) -> Option<std::io::Result<std::process::ExitStatus>> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(Ok(status)),
            Ok(None) => {}
            Err(error) => return Some(Err(error)),
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            // The child is past its time: it is killed, and its exit is collected.
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(POLL);
    }
}

/// Reads a pipe to its end on a thread of its own, so a child that prints much never blocks.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> Option<JoinHandle<Vec<u8>>> {
    let mut pipe = pipe?;
    std::thread::Builder::new()
        .name("probe-output".to_owned())
        .spawn(move || {
            let mut out = Vec::new();
            // A read error ends the output; what was read is kept.
            let _ = pipe.read_to_end(&mut out);
            out
        })
        .ok()
}

fn collect(reader: Option<JoinHandle<Vec<u8>>>) -> String {
    reader
        .and_then(|reader| reader.join().ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "command.test.rs"]
mod tests;
