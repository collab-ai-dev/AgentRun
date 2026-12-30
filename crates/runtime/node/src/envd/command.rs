//! One command run through a guest's SDK daemon exactly as the SDK runs one: a `Start` call of
//! its process service, a stream of JSON messages in envelopes over HTTP/1.1.
//!
//! A build of a template asks for one: the daemon starts no program itself but goes through
//! programs of the image, so an image that lacks one of them has a healthy daemon and no
//! command that works. The run also reads those programs into the page cache that the build's
//! checkpoint keeps.

use std::time::{Duration, Instant};

use agentrun_node_store::SandboxRecord;
use agentrun_vmm_driver::Driver;
use serde::Deserialize;

use super::EnvdRun;
use crate::engine::Core;
use crate::error::{Result, SdkCommandSnafu};
use crate::subsystems::{CommandEnd, GuestTarget};

/// The command: what the SDK sends for `true`, the shell with its login profile included.
const COMMAND: [&str; 4] = ["/bin/bash", "-l", "-c", "true"];

/// The same without the login profile.
const WITHOUT_PROFILE: [&str; 3] = ["/bin/bash", "-c", "true"];

/// How often each of the two runs where they are compared, and for how long at the most.
const COMPARED_RUNS: usize = 5;
const COMPARED_FOR: Duration = Duration::from_secs(1);

/// What a login profile may add to each command before the build warns of it.
const PROFILE_MAX: Duration = Duration::from_millis(10);

/// The bound of the command, and of the look for a program that is missing.
const COMMAND_BOUND: Duration = Duration::from_secs(10);

/// The programs that a command of the SDK goes through, in the order in which they are told as
/// missing. A daemon of a later release does without the last two; it is asked only where the
/// command failed.
const PROGRAMS: [&str; 4] = ["/bin/sh", "/bin/bash", "/usr/bin/ionice", "/usr/bin/nice"];

/// The shell of the tools image: it runs in any image.
const TOOLS_SHELL: &str = "/run/agentrun-tools/bin/sh";

/// The most of an answer that is read. A profile that says more is cut off before its end.
pub(crate) const ANSWER_MAX: usize = 64 * 1024;

/// The longest text of the daemon an error carries.
const TOLD_MAX: usize = 256;

/// How a command ended that was asked of the daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandAnswer {
    /// It ran, and ended with this code.
    Exited(i64),
    /// The daemon did not run it, and says why.
    Refused(String),
}

/// The bytes of the call that starts `argv` as the daemon's default user.
pub(crate) fn start_request(port: u16, credential: &str, argv: &[&str]) -> Vec<u8> {
    let (cmd, args) = argv.split_first().unwrap_or((&"", &[]));
    let message = serde_json::json!({
        "process": { "cmd": cmd, "args": args },
        "stdin": false,
    })
    .to_string();
    let length = u32::try_from(message.len()).unwrap_or(u32::MAX);
    let mut request = format!(
        "POST /process.Process/Start HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
         X-Access-Token: {credential}\r\nConnect-Protocol-Version: 1\r\n\
         Content-Type: application/connect+json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n",
        message.len() + ENVELOPE_HEAD
    )
    .into_bytes();
    request.push(0);
    request.extend_from_slice(&length.to_be_bytes());
    request.extend_from_slice(message.as_bytes());
    request
}

/// An envelope's flags and its length.
const ENVELOPE_HEAD: usize = 5;

/// The flag of the envelope that ends a stream.
const LAST: u8 = 2;

/// A message of the stream, as far as it says how the command ended.
#[derive(Deserialize)]
struct Message {
    event: Option<Event>,
}

#[derive(Deserialize)]
struct Event {
    end: Option<End>,
}

#[derive(Deserialize)]
struct End {
    /// Left out where it is 0.
    #[serde(default, rename = "exitCode")]
    exit_code: i64,
}

/// What the envelope that ends a stream holds.
#[derive(Deserialize)]
struct Trailer {
    error: Option<Refusal>,
}

#[derive(Deserialize)]
struct Refusal {
    #[serde(default)]
    message: String,
}

/// What `bytes` of an answer say of the command, once they say it. `whole` where no more come:
/// an answer that then says nothing of an end is a refusal.
pub(crate) fn answer_of(bytes: &[u8], whole: bool) -> Option<CommandAnswer> {
    let nothing = |what: &str| whole.then(|| CommandAnswer::Refused(what.to_owned()));
    let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") else {
        return nothing("its answer is no HTTP answer");
    };
    let head = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .unwrap_or_default();
    let chunked = lines.any(|line| {
        line.split_once(':').is_some_and(|(name, value)| {
            name.trim() == "transfer-encoding" && value.trim() == "chunked"
        })
    });
    let body = &bytes[end + 4..];
    let body = if chunked {
        unchunked(body)
    } else {
        body.to_vec()
    };
    if status != "200" {
        let said = excerpt(&String::from_utf8_lossy(&body));
        return nothing(&format!("it answered {status}: {said}"));
    }
    let mut rest = body.as_slice();
    while let Some((flags, message, after)) = envelope(rest) {
        rest = after;
        if flags & LAST != 0 {
            let refusal = serde_json::from_slice::<Trailer>(message)
                .ok()
                .and_then(|trailer| trailer.error)
                .map(|refusal| excerpt(&refusal.message));
            return Some(CommandAnswer::Refused(refusal.unwrap_or_else(|| {
                "its stream ended before the command did".to_owned()
            })));
        }
        let ended = serde_json::from_slice::<Message>(message)
            .ok()
            .and_then(|message| message.event?.end);
        if let Some(ended) = ended {
            return Some(CommandAnswer::Exited(ended.exit_code));
        }
    }
    nothing("its answer broke off before the command ended")
}

/// The flags and the message of the first envelope of `bytes`, and what follows it; none where
/// it is not whole yet.
fn envelope(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (head, rest) = bytes.split_at_checked(ENVELOPE_HEAD)?;
    let length = u32::from_be_bytes([head[1], head[2], head[3], head[4]]);
    let (message, after) = rest.split_at_checked(usize::try_from(length).ok()?)?;
    Some((head[0], message, after))
}

/// The bytes that the whole chunks at the start of `body` carry.
fn unchunked(mut body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(body.len());
    while let Some(line) = body.windows(2).position(|window| window == b"\r\n") {
        let size = std::str::from_utf8(&body[..line])
            .ok()
            .and_then(|line| line.split(';').next())
            .and_then(|size| usize::from_str_radix(size.trim(), 16).ok());
        let Some(size) = size.filter(|size| *size > 0) else {
            break;
        };
        let Some((chunk, rest)) = body[line + 2..].split_at_checked(size) else {
            break;
        };
        bytes.extend_from_slice(chunk);
        body = rest.strip_prefix(b"\r\n").unwrap_or(rest);
    }
    bytes
}

/// The start of what the daemon said, on one line.
fn excerpt(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(TOLD_MAX).collect()
}

/// Runs one command of the SDK in the build sandbox of `record`, where its template runs the
/// daemon; refused, with the program or the reason, where the SDK could run none.
pub(crate) fn check_command<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    record: &SandboxRecord,
    key: &str,
) -> Result<()> {
    let Some(run) = EnvdRun::of(record).filter(EnvdRun::is_ready) else {
        return Ok(());
    };
    let sandbox = target.sandbox_id;
    let credential = run.credential.text();
    let answer = core
        .guest
        .envd_command(target, run.port, credential, &COMMAND, COMMAND_BOUND)
        .map_err(|error| crate::restore::guest_failure(sandbox, error))?;
    let told = match answer {
        CommandAnswer::Exited(0) => {
            tell_profile(core, target, record, &run);
            return Ok(());
        }
        CommandAnswer::Exited(code) => format!("`bash -l -c true` ended with {code}"),
        CommandAnswer::Refused(reason) => format!("the daemon ran no command: {reason}"),
    };
    let reason = match missing_program(core, target, key) {
        Some(program) => format!("the image has no {program} ({told})"),
        None => told,
    };
    SdkCommandSnafu { sandbox, reason }.fail()
}

/// Says what the image's login profile adds to every command of the SDK, which starts each in a
/// login shell. It changes nothing: the author of the image can.
fn tell_profile<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    record: &SandboxRecord,
    run: &EnvdRun,
) {
    // The first of them read its files from the disk: the fastest is what a command costs later.
    let fastest = |argv: &[&str]| {
        let until = Instant::now() + COMPARED_FOR;
        let mut fastest = None;
        for _ in 0..COMPARED_RUNS {
            let began = Instant::now();
            let credential = run.credential.text();
            let guest = core.guest.as_ref();
            let end = guest.envd_command(target, run.port, credential, argv, COMMAND_BOUND);
            if !matches!(end, Ok(CommandAnswer::Exited(0))) {
                return None;
            }
            let took = began.elapsed();
            fastest = Some(fastest.map_or(took, |fastest: Duration| fastest.min(took)));
            if Instant::now() >= until {
                break;
            }
        }
        fastest
    };
    let (Some(login), Some(plain)) = (fastest(&COMMAND), fastest(&WITHOUT_PROFILE)) else {
        return;
    };
    let template = record.start.template_version.as_deref().unwrap_or_default();
    let (login_us, plain_us) = (login.as_micros(), plain.as_micros());
    if login.saturating_sub(plain) > PROFILE_MAX {
        tracing::warn!(
            template,
            login_us,
            plain_us,
            "each command of the SDK in this template waits for its login profile: look at /etc/profile and /etc/profile.d"
        );
    } else {
        tracing::info!(template, login_us, plain_us, "one command of the SDK");
    }
}

/// The first of the programs that the guest's image lacks, where one is missing and the guest
/// says so.
fn missing_program<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    key: &str,
) -> Option<&'static str> {
    let look = format!(
        "n=1; for f in {}; do [ -x \"$f\" ] || exit $n; n=$((n+1)); done",
        PROGRAMS.join(" ")
    );
    let argv = [TOOLS_SHELL.to_owned(), "-c".to_owned(), look];
    match core.guest.run_command(target, key, &argv, COMMAND_BOUND) {
        Ok(CommandEnd::Exited { exit_code, .. }) => {
            let place = usize::try_from(exit_code).ok()?.checked_sub(1)?;
            PROGRAMS.get(place).copied()
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "command.test.rs"]
mod tests;
