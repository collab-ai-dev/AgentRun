//! further.14-stopped-remote-process: restores sent while a node's remote process is stopped.
//! A short stop delays them; past the hung bound the node withdraws the devices it serves and
//! fails such restores at once, retryably, so placement chooses the other node; once the process
//! continues the node is used again.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_sdk::{Client, SandboxId};
use parking_lot::Mutex;
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::paged::drain;
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state};

/// Index of the node whose remote process is stopped, and of the other.
const STOPPED: usize = 0;
const OTHER: usize = 1;
const SHORT_STOP: Duration = Duration::from_secs(3);
const LONG_STOP: Duration = Duration::from_secs(12);
/// How long the node waits on its remote process's beats before calling it hung.
const HUNG_BOUND: Duration = Duration::from_secs(8);
/// How soon after the process continues the node takes a create again.
const BACK_WITHIN: Duration = Duration::from_secs(20);
const CREATE_BOUND: Duration = Duration::from_secs(60);

/// The remote process of `node`, stopped until continued or dropped.
struct Stopped {
    pid: rustix::process::Pid,
    continued: bool,
}

impl Stopped {
    fn new(node: &crate::node::Node) -> Result<Stopped, String> {
        let pid = node
            .remote_pid()
            .ok_or("the node runs no remote process of its own")?;
        let pid = rustix::process::Pid::from_raw(pid as i32).ok_or("a remote process of PID 0")?;
        rustix::process::kill_process(pid, rustix::process::Signal::STOP)
            .map_err(|e| format!("stop the remote process: {e}"))?;
        Ok(Stopped {
            pid,
            continued: false,
        })
    }

    fn resume(&mut self) {
        if !self.continued {
            let _ = rustix::process::kill_process(self.pid, rustix::process::Signal::CONT);
            self.continued = true;
        }
    }
}

impl Drop for Stopped {
    fn drop(&mut self) {
        self.resume();
    }
}

/// A create's answer during a stop.
#[derive(Clone, Debug)]
struct Answered {
    /// 201, or the status the API answered.
    status: u16,
    code: String,
    sandbox: Option<SandboxId>,
    /// When it was sent and answered, from the stop's start.
    sent: Duration,
    answered: Duration,
}

/// How long the cell is given to hear of a drain held or ended: the node reports the change at
/// once, and a scenario step that follows it must not race that report.
const DRAIN_HEARD: Duration = Duration::from_millis(1_500);

/// Holds node `closed` drained while `run` runs; it is always reopened. Each change is given
/// [`DRAIN_HEARD`] to reach the cell before the next step.
fn drained<T>(
    cell: &Cell,
    closed: usize,
    run: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    drain(&cell.nodes[closed], "POST")?;
    std::thread::sleep(DRAIN_HEARD);
    let answer = run();
    drain(&cell.nodes[closed], "DELETE")?;
    std::thread::sleep(DRAIN_HEARD);
    answer
}

/// A snapshot of a guest of node `other`, published; the guest ends.
fn published_on(cell: &Cell, client: &Client, other: usize) -> Result<String, String> {
    drained(cell, 1 - other, || {
        cell.block_on(async {
            let id = id_of(&crate::steps::create_running(client).await?)?;
            let artifact = crate::rest::published_snapshot(client, &id).await?;
            client
                .delete_sandbox(&id)
                .await
                .ctx("end the snapshot's source")?;
            Ok::<_, String>(artifact)
        })
    })
    .and_then(|artifact| {
        crate::node::until("the snapshot's source ends", CREATE_BOUND, || {
            cell.live_vmms() == 0
        })?;
        Ok(artifact)
    })
}

fn restore(artifact: &str) -> Result<agentrun_sdk::models::CreateSandboxRequest, String> {
    model(json!({
        "source": {
            "kind": "restore",
            "from": {"kind": "snapshot", "snapshot": artifact},
            "template": crate::node::TEMPLATE
        },
        "delivery": {"warm": "never"}
    }))
}

async fn create_once(client: &Client, artifact: &str, start: Instant) -> Answered {
    let sent = start.elapsed();
    let request = match restore(artifact) {
        Ok(request) => request,
        Err(error) => {
            return Answered {
                status: 0,
                code: error,
                sandbox: None,
                sent,
                answered: start.elapsed(),
            };
        }
    };
    match client.create_sandbox(&request).await {
        Ok(created) => Answered {
            status: 201,
            code: state(&created),
            sandbox: id_of(&created).ok(),
            sent,
            answered: start.elapsed(),
        },
        Err(error) => Answered {
            status: error.status().unwrap_or(0),
            code: crate::steps::code_of(&error),
            sandbox: None,
            sent,
            answered: start.elapsed(),
        },
    }
}

/// How long the warm-up restore may be refused for capacity while node [`STOPPED`] first takes
/// in the checkpoint another node published.
const WARM_UP_BOUND: Duration = Duration::from_secs(120);

/// The warm-up restore on node [`STOPPED`], the other node drained: it brings the checkpoint to
/// the node before any step stops its remote process. A first restore of a checkpoint the node
/// never held may be refused as retryable capacity while the node fetches it, so a refusal of
/// `capacity_unavailable` is sent again a second apart, up to [`WARM_UP_BOUND`]; any other
/// answer, or the bound, fails the scenario with every answer it had. The steps that follow send
/// each create once.
fn warm_up(cell: &Cell, client: &Client, artifact: &str) -> Result<SandboxId, String> {
    let start = Instant::now();
    let mut refused = Vec::new();
    loop {
        let warm = cell.block_on(create_once(client, artifact, start));
        if warm.status == 201 {
            if !refused.is_empty() {
                eprintln!(
                    "the warm-up restore was refused {} times before it ran: {refused:?}",
                    refused.len()
                );
            }
            return warm
                .sandbox
                .ok_or_else(|| "the warm-up restore names no sandbox".to_owned());
        }
        refused.push(format!(
            "{:.1?} {} {}",
            warm.answered, warm.status, warm.code
        ));
        if warm.status != 503 || warm.code != "capacity_unavailable" {
            return Err(format!(
                "the warm-up restore answered {} {}; its answers: {refused:?}",
                warm.status, warm.code
            ));
        }
        if start.elapsed() + Duration::from_secs(1) >= WARM_UP_BOUND {
            return Err(format!(
                "the warm-up restore was refused for capacity for {} s: {refused:?}",
                WARM_UP_BOUND.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// The creates sent at `offsets` into a stop of `length` of node [`STOPPED`]'s remote process,
/// and those sent at `after` past its continue; answers them and when the process continued.
fn creates_during_stop(
    cell: &Cell,
    client: &Client,
    artifact: &str,
    length: Duration,
    offsets: &[Duration],
    after: &[Duration],
) -> Result<(Vec<Answered>, Duration), String> {
    let answers = Arc::new(Mutex::new(Vec::new()));
    let start = Instant::now();
    let mut stopped = Stopped::new(&cell.nodes[STOPPED])?;
    let mut tasks = Vec::new();
    let spawn = |at: Duration, tasks: &mut Vec<tokio::task::JoinHandle<()>>| {
        let client = client.clone();
        let artifact = artifact.to_owned();
        let answers = Arc::clone(&answers);
        tasks.push(cell.runtime.spawn(async move {
            tokio::time::sleep_until(tokio::time::Instant::from_std(start + at)).await;
            let answer = create_once(&client, &artifact, start).await;
            answers.lock().push(answer);
        }));
    };
    for &at in offsets {
        spawn(at, &mut tasks);
    }
    std::thread::sleep(length.saturating_sub(start.elapsed()));
    stopped.resume();
    let continued = start.elapsed();
    for &at in after {
        spawn(continued + at, &mut tasks);
    }
    cell.block_on(async {
        for task in tasks {
            let _ = tokio::time::timeout(CREATE_BOUND + Duration::from_secs(20), task).await;
        }
    });
    let mut answers = answers.lock().clone();
    answers.sort_by_key(|answer| answer.sent);
    Ok((answers, continued))
}

/// The node that runs `id`, by index.
fn node_of(cell: &Cell, id: &SandboxId) -> Option<usize> {
    (0..cell.nodes.len()).find(|&at| crate::further::vmm_of(&cell.nodes[at], id).is_ok())
}

fn report(cell: &Cell, what: &str, answers: &[Answered], continued: Duration) {
    eprintln!("{what}: the remote process continued at {continued:?}");
    for answer in answers {
        let node = answer
            .sandbox
            .as_ref()
            .and_then(|id| node_of(cell, id))
            .map_or_else(|| "-".to_owned(), |at| cell.nodes[at].setup.name.clone());
        eprintln!(
            "  sent {:>6.1?} status {} {} took {:>8.1?} answered {:+.1} s from the continue, on {node}",
            answer.sent,
            answer.status,
            answer.code,
            answer.answered.saturating_sub(answer.sent),
            answer.answered.as_secs_f64() - continued.as_secs_f64(),
        );
    }
}

fn end_all(cell: &Cell, client: &Client, answers: &[Answered]) {
    cell.block_on(async {
        for id in answers.iter().filter_map(|answer| answer.sandbox) {
            let _ = client.delete_sandbox(&id).await;
        }
    });
}

pub fn stopped_remote_process() -> Outcome {
    crate::real::needs_real(
        "a restore on a remote memory device needs the node's remote process, a process of its own only on a real backend",
    )?;
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        replicas: 1,
        node: crate::node::disk_room(),
        ..CellSetup::default()
    })?;
    let client = cell.client_once(0)?;
    let artifact = published_on(&cell, &client, OTHER)?;
    let mut faults = Vec::new();

    // Step 1: a short stop only delays the creates.
    let (answers, continued) = drained(&cell, OTHER, || {
        let id = warm_up(&cell, &client, &artifact)?;
        ensure!(
            node_of(&cell, &id) == Some(STOPPED),
            "the warm-up restore ran on the other node"
        );
        cell.block_on(async {
            let _ = client.delete_sandbox(&id).await;
        });
        creates_during_stop(
            &cell,
            &client,
            &artifact,
            SHORT_STOP,
            &[
                Duration::ZERO,
                Duration::from_secs(1),
                Duration::from_secs(2),
            ],
            &[],
        )
    })?;
    report(&cell, "step 1, a short stop", &answers, continued);
    for answer in &answers {
        if answer.status != 201 || answer.code != "running" {
            faults.push(format!(
                "step 1: a create sent at {:?} answered {} {}",
                answer.sent, answer.status, answer.code
            ));
        }
    }
    end_all(&cell, &client, &answers);

    // Step 2: a long stop, the other node drained: creates past the hung bound fail at once.
    let (answers, continued) = drained(&cell, OTHER, || {
        creates_during_stop(
            &cell,
            &client,
            &artifact,
            LONG_STOP,
            &[0, 3, 6, 9, 10].map(Duration::from_secs),
            &[Duration::from_secs(2)],
        )
    })?;
    report(&cell, "step 2, a long stop", &answers, continued);
    for answer in &answers {
        if answer.status != 201 && answer.status != 503 {
            faults.push(format!(
                "step 2: a create sent at {:?} answered {} {}",
                answer.sent, answer.status, answer.code
            ));
        }
        if answer.answered.saturating_sub(answer.sent) > CREATE_BOUND + Duration::from_secs(12) {
            faults.push(format!(
                "step 2: a create sent at {:?} took over 72 s",
                answer.sent
            ));
        }
        if answer.sent >= HUNG_BOUND && answer.sent < continued && answer.answered > continued {
            faults.push(format!(
                "step 2: a create sent at {:?}, past the hung bound, waited instead of failing at once: answered {:?} after the continue",
                answer.sent,
                answer.answered.saturating_sub(continued)
            ));
        }
    }
    match answers.iter().find(|answer| answer.sent > continued) {
        Some(late) if late.status == 201 && late.code == "running" => {}
        Some(late) => faults.push(format!(
            "step 2: the create after the continue answered {} {}",
            late.status, late.code
        )),
        None => faults.push("step 2: no create was sent after the continue".to_owned()),
    }
    end_all(&cell, &client, &answers);

    // Step 3: both nodes open: past the hung bound placement chooses the other node, and the
    // stopped one is used again once it continues.
    let (answers, continued) = creates_during_stop(
        &cell,
        &client,
        &artifact,
        LONG_STOP,
        &[6, 8, 10].map(Duration::from_secs),
        &[],
    )?;
    let back = Instant::now();
    report(&cell, "step 3, both nodes open", &answers, continued);
    for answer in &answers {
        if answer.status == 400 {
            faults.push(format!(
                "step 3: a create sent at {:?} answered 400 {}",
                answer.sent, answer.code
            ));
        }
        if answer.sent >= HUNG_BOUND {
            let on = answer.sandbox.as_ref().and_then(|id| node_of(&cell, id));
            if on != Some(OTHER) {
                faults.push(format!(
                    "step 3: a create sent at {:?} past the hung bound answered {} {} on {on:?}, not on the other node",
                    answer.sent, answer.status, answer.code
                ));
            }
        }
    }
    end_all(&cell, &client, &answers);
    let mut reused = false;
    let mut tried = Vec::new();
    while back.elapsed() < BACK_WITHIN {
        let answer = cell.block_on(create_once(&client, &artifact, back));
        let on = answer.sandbox.as_ref().and_then(|id| node_of(&cell, id));
        end_all(&cell, &client, std::slice::from_ref(&answer));
        tried.push(format!("{:?} {} {on:?}", answer.sent, answer.status));
        if on == Some(STOPPED) {
            reused = true;
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    if !reused {
        faults.push(format!(
            "step 3: no create ran on the continued node within {} s: {tried:?}",
            BACK_WITHIN.as_secs()
        ));
    }
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
