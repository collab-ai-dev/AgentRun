//! named.guest-self-check: a guest writer acknowledges each value it writes to a direct-I/O disk
//! file and to anonymous memory; scans it takes after a pause and in every child of a fork of 8
//! must hold each unit's last acknowledged value, never an older one, another unit's or a torn
//! unit.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::{ExecEvent, ExecRequest, OutputStream, agent_key};
use agentrun_sdk::models::{ForkRequest, ResumeRequest};
use agentrun_sdk::{Client, ForkOutcome, SandboxId};
use parking_lot::Mutex;
use serde_json::json;

use crate::ensure;
use crate::isolation::{GUEST_PROGRAM, install};
use crate::node::{Node, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{Ctx, exec, id_of, model, state};

/// The writer's directory and disk file.
const DIR: &str = "/dev/shm/selfcheck";
const DISK: &str = "/var/tmp/selfcheck.disk";
/// The key every attach of the writer names.
const KEY: &str = "acceptance-selfcheck-writer";
/// A unit's bytes, and the writers' marks.
const UNIT: usize = 4096;
const DISK_WRITER: u64 = 1;
const MEMORY_WRITER: u64 = 3;
const TORN: u64 = u64::MAX;
const DISK_UNITS: usize = 4096;
const MEMORY_MIB: usize = 256;

/// How long a scan may take. It reads every page of a guest's memory for the first time since its
/// restore, beside eight guests that write: two minutes where the host is itself a guest.
const SCANNED: Duration = Duration::from_secs(300);

fn writer() -> ExecRequest {
    ExecRequest::new([
        GUEST_PROGRAM.to_owned(),
        "selfcheck".to_owned(),
        "--dir".to_owned(),
        DIR.to_owned(),
        "--disk".to_owned(),
        DISK.to_owned(),
        "--disk-units".to_owned(),
        DISK_UNITS.to_string(),
        "--memory-mib".to_owned(),
        MEMORY_MIB.to_string(),
    ])
}

/// How an attach's first output joins the held log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Join {
    /// The writer's first attach.
    First,
    /// A re-attach to the same writer: the replay overlaps the held bytes byte for byte.
    Again,
    /// The writer of a fork child: its history is the parent's up to the replay's start.
    Branch,
}

/// How an attach's stream ended.
#[derive(Clone, Debug)]
enum Ended {
    Exit(i64),
    Connection(String),
}

#[derive(Default)]
struct Held {
    log: Vec<u8>,
    ended: Option<Ended>,
    fault: Option<String>,
}

/// One sandbox's writer, as the harness reads it.
struct Watch {
    id: SandboxId,
    execution_id: u64,
    held: Arc<Mutex<Held>>,
}

impl Watch {
    fn log(&self) -> String {
        String::from_utf8_lossy(&self.held.lock().log).into_owned()
    }
}

/// Attaches the writer of `id` under the key, joining its output to `held` as `join` says.
async fn attach(
    client: &Client,
    id: SandboxId,
    held: Arc<Mutex<Held>>,
    join: Join,
) -> Result<Watch, String> {
    let agent = client.agent(&id).await.ctx("connect to the guest agent")?;
    let key = agent_key(KEY).ctx("the writer's key")?;
    let execution = agent
        .exec_with_key(&writer(), key)
        .await
        .ctx("attach the writer")?;
    // A re-attach under the key is a replay of the start's own answer, `started` included: the
    // execution ID, checked by the caller, is what proves the writer did not start again.
    ensure!(
        join != Join::First || execution.started,
        "the writer's first attach answered started = false"
    );
    let execution_id = execution.execution_id;
    {
        let mut held = held.lock();
        held.ended = None;
    }
    let (_input, mut events) = execution.into_parts();
    let state = Arc::clone(&held);
    tokio::spawn(async move {
        // The agent connection lives as long as the stream.
        let _agent = agent;
        let mut first = true;
        loop {
            match events.next().await {
                Ok(Some(ExecEvent::Output {
                    stream: OutputStream::Stdout,
                    data,
                    offset,
                })) => {
                    let mut held = state.lock();
                    if first && join == Join::Branch {
                        let at = (offset as usize).min(held.log.len());
                        held.log.truncate(at);
                    }
                    first = false;
                    let start = offset as usize;
                    let len = held.log.len();
                    if start > len {
                        held.fault.get_or_insert(format!(
                            "the agent let bytes go: output at {start}, {len} held"
                        ));
                        continue;
                    }
                    let overlap = (len - start).min(data.len());
                    if held.log[start..start + overlap] != data[..overlap] {
                        held.fault.get_or_insert(format!(
                            "the replay at {start} differs from the {overlap} bytes held there"
                        ));
                    }
                    held.log.extend_from_slice(&data[overlap..]);
                }
                Ok(Some(ExecEvent::Exit(result))) => {
                    state.lock().ended = Some(Ended::Exit(result.exit_code));
                    return;
                }
                Ok(Some(_)) => {}
                Ok(None) => {
                    state.lock().ended = Some(Ended::Exit(-1));
                    return;
                }
                Err(error) => {
                    state.lock().ended = Some(Ended::Connection(error.to_string()));
                    return;
                }
            }
        }
    });
    Ok(Watch {
        id,
        execution_id,
        held,
    })
}

/// Waits up to `bound` for a line `wanted` in the log; a fault or an exit fails it.
async fn until_line(watch: &Watch, wanted: &str, bound: Duration) -> Result<(), Option<Ended>> {
    let deadline = Instant::now() + bound;
    loop {
        {
            let held = watch.held.lock();
            if String::from_utf8_lossy(&held.log)
                .lines()
                .any(|line| line == wanted)
            {
                return Ok(());
            }
            if held.ended.is_some() || Instant::now() > deadline {
                return Err(held.ended.clone());
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Checks scan `dump` against the log: each unit holds its last value acknowledged before the
/// scan, or a later one of the same unit.
fn check(log: &str, scan: &[u8], dump: u64) -> Result<(), String> {
    let mark = format!("D {dump}");
    let mut last = vec![None::<u64>; DISK_UNITS + MEMORY_MIB * (1 << 20) / UNIT];
    let memory_base = DISK_UNITS;
    let mut written: [BTreeMap<u64, usize>; 2] = [BTreeMap::new(), BTreeMap::new()];
    let mut next = [1u64, 1u64];
    let mut before_dump = true;
    for line in log.lines() {
        if line == mark {
            before_dump = false;
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() != 3 {
            continue;
        }
        let (Ok(writer), Ok(unit), Ok(sequence)) = (
            fields[0].parse::<u64>(),
            fields[1].parse::<usize>(),
            fields[2].parse::<u64>(),
        ) else {
            return Err(format!("the log line `{line}` is no acknowledgement"));
        };
        let (at, slot) = match writer {
            DISK_WRITER => (0, unit),
            MEMORY_WRITER => (1, memory_base + unit),
            _ => return Err(format!("the log line `{line}` names no writer")),
        };
        if sequence != next[at] {
            return Err(format!(
                "writer {writer}'s sequence jumps from {} to {sequence}: the log lost an acknowledgement",
                next[at] - 1
            ));
        }
        next[at] += 1;
        written[at].insert(sequence, unit);
        if before_dump && let Some(last) = last.get_mut(slot) {
            *last = Some(sequence);
        }
    }
    if before_dump {
        return Err(format!("the log holds no `{mark}`"));
    }
    if scan.len() != last.len() * 8 {
        return Err(format!(
            "the scan holds {} bytes, not {}",
            scan.len(),
            last.len() * 8
        ));
    }
    let mut faults = Vec::new();
    for (slot, word) in scan.chunks_exact(8).enumerate() {
        let held = u64::from_le_bytes(word.try_into().unwrap_or([0xff; 8]));
        let (writer, unit, at) = if slot < memory_base {
            (DISK_WRITER, slot, 0)
        } else {
            (MEMORY_WRITER, slot - memory_base, 1)
        };
        let Some(acknowledged) = last[slot] else {
            continue;
        };
        let sequence = held & ((1 << 48) - 1);
        let fault = if held == TORN {
            Some("a torn unit".to_owned())
        } else if held == 0 {
            Some("zero after an acknowledgement".to_owned())
        } else if held >> 48 != writer {
            Some(format!("writer {}'s value", held >> 48))
        } else if sequence < acknowledged {
            Some(format!("the older sequence {sequence}"))
        } else {
            match written[at].get(&sequence) {
                None => Some(format!("the unknown sequence {sequence}")),
                Some(&other) if other != unit => {
                    Some(format!("unit {other}'s sequence {sequence}"))
                }
                Some(_) => None,
            }
        };
        if let Some(fault) = fault {
            faults.push(format!(
                "writer {writer} unit {unit} acknowledged {acknowledged} holds {fault}"
            ));
        }
    }
    if faults.is_empty() {
        Ok(())
    } else {
        let count = faults.len();
        faults.truncate(8);
        Err(format!("{count} faulty units: {}", faults.join("; ")))
    }
}

/// Asks the writer of `watch` for scan `n`, waits for it, and checks it.
async fn dump(client: &Client, watch: &mut Watch, n: u64) -> Outcome {
    let (code, out) = exec(
        client,
        &watch.id,
        &["/bin/sh", "-c", &format!("touch {DIR}/dump.{n}")],
    )
    .await?;
    ensure!(code == 0, "the dump's ask answered {code}: {out}");
    let wanted = format!("D {n}");
    let mut attaches = 0;
    loop {
        match until_line(watch, &wanted, SCANNED).await {
            Ok(()) => break,
            Err(Some(Ended::Connection(error))) if attaches < 2 => {
                attaches += 1;
                eprintln!("the writer's stream ended ({error}); attaching again");
                let execution = watch.execution_id;
                *watch = attach(client, watch.id, Arc::clone(&watch.held), Join::Again).await?;
                ensure!(
                    watch.execution_id == execution,
                    "{}'s writer started again after its stream ended: execution {} then {}",
                    watch.id,
                    execution,
                    watch.execution_id
                );
            }
            Err(Some(Ended::Exit(code))) => {
                return Err(format!(
                    "{}'s writer exited {code} before dump {n}: {}",
                    watch.id,
                    diagnostics(client, &watch.id).await
                ));
            }
            Err(ended) => {
                return Err(format!(
                    "{} did not answer dump {n}: {ended:?}; {}",
                    watch.id,
                    diagnostics(client, &watch.id).await
                ));
            }
        }
    }
    if let Some(fault) = watch.held.lock().fault.clone() {
        return Err(fault);
    }
    let agent = client
        .agent(&watch.id)
        .await
        .ctx("connect to the guest agent")?;
    let scan = agent
        .download_bytes(&format!("{DIR}/scan.{n}"))
        .await
        .ctx("download the scan")?;
    match check(&watch.log(), &scan, n) {
        Ok(()) => Ok(()),
        Err(fault) => Err(format!(
            "{} scan {n}: {fault}; {}",
            watch.id,
            diagnostics(client, &watch.id).await
        )),
    }
}

/// The guest's kernel log tail and memory, for a failure.
async fn diagnostics(client: &Client, id: &SandboxId) -> String {
    match exec(client, id, &["/bin/sh", "-c", "dmesg | tail -20; free -m"]).await {
        Ok((_, out)) => out,
        Err(error) => format!("(no diagnostics: {error})"),
    }
}

pub fn guest_self_check() -> Outcome {
    crate::real::needs_real(
        "the check reads a real guest's disk blocks and memory pages with direct I/O; the simulated backend has no guest memory or disk content",
    )?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    node.block_on(async {
        let created = client
            .create_sandbox(&model(json!({
                "source": {"kind": "boot", "template": TEMPLATE, "vcpus": 2, "mem_mib": 2048}
            }))?)
            .await
            .ctx("a 2 GiB boot")?;
        let id = id_of(&created)?;
        install(&client, &id).await?;
        let (code, out) = exec(
            &client,
            &id,
            &["/bin/sh", "-c", &format!("rm -rf {DIR} && mkdir -p {DIR}")],
        )
        .await?;
        ensure!(code == 0, "the writer's directory answered {code}: {out}");
        let held = Arc::new(Mutex::new(Held::default()));
        let mut source = attach(&client, id, Arc::clone(&held), Join::First).await?;
        until_line(&source, "R", Duration::from_secs(300))
            .await
            .map_err(|ended| format!("the writer did not fill its units: {ended:?}"))?;
        dump(&client, &mut source, 1).await?;
        // A pause and resume.
        let paused = crate::further::pause(&client, &id, json!({})).await?;
        ensure!(paused == "paused", "the pause answers `{paused}`");
        let resumed = client
            .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
            .await
            .ctx("resume")?;
        ensure!(
            state(&resumed) == "running",
            "the resume answers `{}`",
            state(&resumed)
        );
        let execution = source.execution_id;
        source = attach(&client, id, Arc::clone(&held), Join::Again).await?;
        ensure!(
            source.execution_id == execution,
            "the resumed writer is execution {}, not {execution}",
            source.execution_id
        );
        dump(&client, &mut source, 2).await?;
        // A fork of 8.
        let forked = client
            .fork_sandbox(&id, &model::<ForkRequest>(json!({"count": 8}))?)
            .await
            .ctx("a fork of 8")?;
        let result = match forked {
            ForkOutcome::Forked(result) => result,
            other => return Err(format!("a standalone fork answered {other:?}")),
        };
        let mut children = Vec::new();
        for child in &result.sandboxes {
            let child = id_of(child)?;
            let copy = Arc::new(Mutex::new(Held {
                log: held.lock().log.clone(),
                ..Held::default()
            }));
            let watch = attach(&client, child, copy, Join::Branch).await?;
            ensure!(
                watch.execution_id == execution,
                "child {child}'s writer is execution {}, not {execution}",
                watch.execution_id
            );
            children.push(watch);
        }
        ensure!(
            children.len() == 8,
            "the fork made {} children",
            children.len()
        );
        dump(&client, &mut source, 3).await?;
        for child in &mut children {
            dump(&client, child, 3).await?;
        }
        println!("  the source and 8 children hold every acknowledged value");
        Ok(())
    })
}
