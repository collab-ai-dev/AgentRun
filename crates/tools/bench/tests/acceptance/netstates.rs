//! further.29-network-process-in-trouble: what the clients of a sandbox see of a network process in
//! four states that only an operating system makes, and for how long: one that stands still with
//! its sockets open, one with a stream whose client reads nothing, one that has no descriptor
//! left, and one that hands its listeners to a successor.

use std::process::Command;
use std::time::{Duration, Instant};

use agentrun_sdk::{Client, SandboxId};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::ensure;
use crate::node::Node;
use crate::ports::{EchoStream, Echoes};
use crate::runner::Outcome;
use crate::steps::{Ctx, create_running, exec, id_of};

/// How long the process stands still, and how long it has no descriptor left: below the time a
/// client waits for an answer.
const TROUBLE: Duration = Duration::from_secs(4);
/// How soon a client is answered once the trouble ended, or beside one that touches it not.
const ANSWERED: Duration = Duration::from_secs(3);
/// A write that moves nothing for this long stands.
const WRITE_STANDS: Duration = Duration::from_secs(2);
/// The most the client that reads nothing may write before its writes stand.
const WINDOWS: usize = 64 << 20;

pub fn network_process_in_trouble() -> Outcome {
    crate::real::needs_real("the network process is a process of its own")?;
    let service = Echoes::start()?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let process = node.net_process()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let mut held = service.stream(&client, &id).await?;

        let asked = ask(&client, &id);
        process.signal(rustix::process::Signal::STOP)?;
        let late = ask(&client, &id);
        tokio::time::sleep(TROUBLE).await;
        process.signal(rustix::process::Signal::CONT)?;
        asked
            .answered("a command from before the standstill", TROUBLE + ANSWERED)
            .await?;
        late.answered("a command under the standstill", TROUBLE + ANSWERED)
            .await?;
        beside(&mut held, "the stream from before the standstill").await?;

        reads_nothing(&service, &client, &id, &mut held).await?;

        let pid = process.pid();
        let (soft, limit) = leave_no_descriptor(pid).await?;
        let late = ask(&client, &id);
        beside(&mut held, "an open stream with no descriptor left").await?;
        tokio::time::sleep(TROUBLE).await;
        ensure!(
            !late.task.is_finished(),
            "a command was served with no descriptor left: the limit {limit} did not hold"
        );
        limit_descriptors(pid, soft)?;
        late.answered(
            "a command with no descriptor left",
            TROUBLE + ANSWERED + ANSWERED,
        )
        .await?;

        hands_over(process, &client, &id, held).await?;
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok(())
    })
}

/// How long a stream may live on past a handover: the predecessor's drain and its last second, and
/// the time until the successor serves.
const DRAINED: Duration = Duration::from_secs(25);

/// The network process hands over to a successor: one command after another is answered as soon as
/// ever, and the stream that was open lives until the predecessor ends its last ones.
async fn hands_over(
    process: &crate::real::Proc,
    client: &Client,
    id: &SandboxId,
    mut held: EchoStream,
) -> Outcome {
    let since = Instant::now();
    process.signal(rustix::process::Signal::USR2)?;
    let successor = Successor::of(process.pid()).await?;
    let (mut longest, mut commands) = (Duration::ZERO, 0u32);
    while held.turn("handed over").await.is_ok() {
        ensure!(
            since.elapsed() <= DRAINED,
            "the stream still lives {DRAINED:?} after the handover"
        );
        let asked = Instant::now();
        let answer = exec(client, id, &["/bin/echo", "served"]).await;
        ensure!(
            matches!(&answer, Ok((0, out)) if out == "served\n"),
            "a command beside the handover answered {answer:?}"
        );
        (longest, commands) = (longest.max(asked.elapsed()), commands + 1);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    println!(
        "  the open stream ended {:.1} s after the handover; the longest of {commands} commands \
         beside it took {:.0} ms",
        since.elapsed().as_secs_f64(),
        longest.as_secs_f64() * 1e3
    );
    ensure!(longest <= ANSWERED, "a command waited {longest:?}");
    ask(client, id)
        .answered("a command to the successor", ANSWERED)
        .await?;
    successor.stop().await
}

/// The process that took over: no child of this one, so the scenario ends it itself.
struct Successor {
    pid: rustix::process::Pid,
    /// It was seen to be gone: its number may be another process's.
    gone: bool,
}

impl Successor {
    /// The one that process `old` starts.
    async fn of(old: u32) -> Result<Successor, String> {
        let deadline = Instant::now() + ANSWERED;
        loop {
            let path = format!("/proc/{old}/task/{old}/children");
            let children = std::fs::read_to_string(path).unwrap_or_default();
            let started = children
                .split_whitespace()
                .filter_map(|pid| pid.parse().ok())
                .find_map(rustix::process::Pid::from_raw);
            if let Some(pid) = started {
                return Ok(Successor { pid, gone: false });
            }
            ensure!(
                Instant::now() < deadline,
                "the network process started no successor"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn runs(&self) -> bool {
        rustix::process::test_kill_process(self.pid).is_ok()
    }

    async fn stop(mut self) -> Outcome {
        rustix::process::kill_process(self.pid, rustix::process::Signal::TERM)
            .ctx("end the successor")?;
        let deadline = Instant::now() + DRAINED;
        while self.runs() {
            ensure!(Instant::now() < deadline, "the successor did not stop");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        self.gone = true;
        Ok(())
    }
}

impl Drop for Successor {
    fn drop(&mut self) {
        if !self.gone {
            let _ = rustix::process::kill_process(self.pid, rustix::process::Signal::KILL);
        }
    }
}

/// A command on its way.
struct Asked {
    since: Instant,
    task: tokio::task::JoinHandle<Result<(i64, String), String>>,
}

/// Sends a command over a connection of its own.
fn ask(client: &Client, id: &SandboxId) -> Asked {
    let (client, id) = (client.clone(), *id);
    Asked {
        since: Instant::now(),
        task: tokio::spawn(async move { exec(&client, &id, &["/bin/echo", "served"]).await }),
    }
}

impl Asked {
    /// Its answer, at most `most` after it was sent.
    async fn answered(self, what: &str, most: Duration) -> Outcome {
        let answer = self.task.await.ctx(what)?;
        let took = self.since.elapsed();
        println!("  {what}: {:.0} ms", took.as_secs_f64() * 1e3);
        ensure!(
            matches!(&answer, Ok((0, out)) if out == "served\n") && took <= most,
            "{what} answered {answer:?} after {took:?}"
        );
        Ok(())
    }
}

/// One turn of `stream`, at once.
async fn beside(stream: &mut EchoStream, what: &str) -> Outcome {
    let asked = Instant::now();
    stream.turn("beside").await.ctx(what)?;
    let took = asked.elapsed();
    println!("  {what}: {:.0} ms", took.as_secs_f64() * 1e3);
    ensure!(took <= ANSWERED, "{what} answered after {took:?}");
    Ok(())
}

/// A client writes until its stream takes no more, and reads nothing. The sandbox's other stream
/// and a new command go on beside it, and each byte is there once it reads.
async fn reads_nothing(
    service: &Echoes,
    client: &Client,
    id: &SandboxId,
    held: &mut EchoStream,
) -> Outcome {
    let mut lazy = service.stream(client, id).await?;
    let chunk: Vec<u8> = (0..251u8).cycle().take(251 * 256).collect();
    let mut sent = 0usize;
    loop {
        let write = lazy.stream().write(&chunk[sent % chunk.len()..]);
        let Ok(wrote) = tokio::time::timeout(WRITE_STANDS, write).await else {
            break;
        };
        sent += wrote.ctx("the client that reads nothing")?;
        ensure!(
            sent <= WINDOWS,
            "{sent} bytes went to a client that reads none"
        );
    }
    println!("  {sent} bytes wait for a client that reads nothing");
    beside(held, "a stream beside it").await?;
    ask(client, id)
        .answered("a command beside it", ANSWERED)
        .await?;
    let (mut reader, mut writer) = tokio::io::split(lazy.stream());
    let read = async {
        let (mut at, mut buffer) = (0usize, vec![0u8; 64 << 10]);
        while at < sent {
            let most = buffer.len().min(sent - at);
            let read = reader.read(&mut buffer[..most]).await.ctx("read at last")?;
            ensure!(read > 0, "the stream ended after {at} of {sent} bytes");
            let whole = buffer[..read]
                .iter()
                .enumerate()
                .all(|(i, byte)| usize::from(*byte) == (at + i) % 251);
            ensure!(whole, "the bytes from {at} on came back otherwise");
            at += read;
        }
        Ok::<_, String>(())
    };
    let flush = async { writer.flush().await.ctx("the last bytes") };
    tokio::time::timeout(Duration::from_secs(60), async {
        tokio::try_join!(read, flush)
    })
    .await
    .map_err(|_| "the bytes that waited did not come within a minute".to_owned())??;
    Ok(())
}

/// The soft limit of `pid`'s descriptors, and the lowest number that none of them has.
fn descriptors(pid: u32) -> Result<(u64, u64), String> {
    let limits = std::fs::read_to_string(format!("/proc/{pid}/limits")).ctx("its limits")?;
    let soft = limits
        .lines()
        .find_map(|line| line.strip_prefix("Max open files"))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
        .ok_or("its limits name no open files")?;
    let open: std::collections::BTreeSet<u64> = std::fs::read_dir(format!("/proc/{pid}/fd"))
        .ctx("its descriptors")?
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect();
    let free = (0..).find(|number| !open.contains(number)).unwrap_or(soft);
    Ok((soft, free))
}

/// Leaves `pid` no number for a new descriptor: its limit is the lowest one that is free, and
/// again so for each that a connection still gives back, until none did for a second. Answers the
/// limit it had and the one it has.
async fn leave_no_descriptor(pid: u32) -> Result<(u64, u64), String> {
    let (soft, mut limit) = descriptors(pid)?;
    limit_descriptors(pid, limit)?;
    let begun = Instant::now();
    let mut since = begun;
    while since.elapsed() < Duration::from_secs(1) {
        ensure!(
            begun.elapsed() < Duration::from_secs(20),
            "the network process still closes descriptors, down to {limit}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
        let (_, free) = descriptors(pid)?;
        if free < limit {
            limit_descriptors(pid, free)?;
            (limit, since) = (free, Instant::now());
        }
    }
    Ok((soft, limit))
}

/// Sets the soft limit of `pid`'s descriptors: it opens none of `soft` or above.
fn limit_descriptors(pid: u32, soft: u64) -> Outcome {
    let status = Command::new("prlimit")
        .args(["--pid", &pid.to_string(), &format!("--nofile={soft}:")])
        .status()
        .ctx("prlimit")?;
    ensure!(status.success(), "prlimit --nofile={soft}: ended {status}");
    Ok(())
}
