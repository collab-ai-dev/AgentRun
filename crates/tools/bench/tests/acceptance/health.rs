//! further.03-guest-health: where the agent runs and what it is held to, the guest's tmpfs
//! mounts, OOM kills of a command and of a descendant, supervised commands (a restart on failure
//! that keeps the command's exit, a liveness kill under a restart of every end, and both again
//! after a pause and resume), an agent that stops answering, the memory guard (its rescue, its
//! early kill, and a guard told to end nothing), a resting guest that gives back the names its
//! kernel cached, also once it is resumed and in a fork's child, and the diagnostics store, which
//! answers after its sandbox ended.
//!
//! The node checks its agents every 2 s, its guests sample every second, and the node drains
//! them every 2 s: a stopped guest is reported within a few periods, and several samples land
//! inside one step.

use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::{
    ExecEvent, ExecRequest, Liveness, LivenessProbe, RestartPolicy, Supervision, TcpLivenessProbe,
    UploadOptions,
};
use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::ensure;
use crate::further::{pause_resume, sh, vmm_of};
use crate::node::{Node, NodeSetup, TEMPLATE, TENANT};
use crate::runner::Outcome;
use crate::steps::{Ctx, fork_children, id_of, model};

const PAGE: u64 = 4096;
/// The node's agent checks, the guests' sampling and the node's drains.
const NODE_LINES: &str = "\n[lifecycle]\nagent_probe_period_secs = 2\n[diagnostics]\nperiod_secs = 1\ndrain_period_secs = 2\n";
/// The supervised command's liveness port, where nothing listens.
const PROBE_PORT: u16 = 8099;
/// How long a supervised command may take to be started again, or ended by its liveness.
const SUPERVISION_BOUND: Duration = Duration::from_secs(60);
/// How long the node may take to report or clear an unresponsive agent.
const UNRESPONSIVE_BOUND: Duration = Duration::from_secs(60);
/// How long the usage may take to count an OOM kill.
const KILL_COUNTED: Duration = Duration::from_secs(10);

fn read(node: &Node, id: &SandboxId, what: &str) -> Result<Value, String> {
    let answer = node.internal(
        "GET",
        &format!("/internal/v1/sandboxes/{id}/{what}?tenant_id={TENANT}"),
        None,
    )?;
    ensure!(
        answer.status == 200,
        "the {what} read answered {} {}",
        answer.status,
        answer.body
    );
    Ok(answer.body)
}

fn usage(node: &Node, id: &SandboxId) -> Result<Value, String> {
    read(node, id, "usage")
}

fn samples(node: &Node, id: &SandboxId) -> Result<Vec<Value>, String> {
    Ok(read(node, id, "diagnostics")?["samples"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

/// Polls `check` every 500 ms up to `bound`.
async fn within(
    bound: Duration,
    mut check: impl FnMut() -> Result<bool, String>,
) -> Result<bool, String> {
    let deadline = Instant::now() + bound;
    loop {
        if check()? {
            return Ok(true);
        }
        if Instant::now() > deadline {
            return Ok(false);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// A 512 MiB boot of one vCPU that takes no stock, with `more` merged into its request.
async fn boot_with(client: &Client, more: Value, what: &str) -> Result<SandboxId, String> {
    let mut request = json!({
        "source": {"kind": "boot", "template": TEMPLATE, "vcpus": 1, "mem_mib": 512},
        "delivery": {"warm": "never"}
    });
    if let (Some(request), Some(more)) = (request.as_object_mut(), more.as_object()) {
        for (key, value) in more {
            request.insert(key.clone(), value.clone());
        }
    }
    id_of(&client.create_sandbox(&model(request)?).await.ctx(what)?)
}

async fn boot(client: &Client) -> Result<SandboxId, String> {
    boot_with(client, json!({}), "a 512 MiB boot").await
}

/// A 512 MiB boot that asks for diagnostics at the node's period and watermark: a guest created
/// without them records nothing.
async fn boot_diagnosed(client: &Client) -> Result<SandboxId, String> {
    boot_with(
        client,
        json!({"diagnostics": {"enabled": true}}),
        "a 512 MiB boot with diagnostics",
    )
    .await
}

async fn run(
    client: &Client,
    id: &SandboxId,
    script: &str,
) -> Result<agentrun_sdk::data_plane::ExecOutput, String> {
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    agent
        .run(&ExecRequest::new(["/bin/sh", "-c", script]))
        .await
        .ctx("exec")
}

async fn number(client: &Client, id: &SandboxId, script: &str) -> Result<u64, String> {
    let (_, out) = sh(client, id, script).await?;
    out.trim()
        .parse()
        .map_err(|_| format!("`{script}` answered {out:?}"))
}

fn kills(usage: &Value) -> (u64, Vec<Value>) {
    (
        usage["guest"]["oom_kills"].as_u64().unwrap_or(0),
        usage["guest"]["recent_oom_kills"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
    )
}

/// Polls the agent until an exec answers 0, a second apart, up to `bound`.
async fn answers_within(client: &Client, id: &SandboxId, bound: Duration) -> bool {
    let deadline = Instant::now() + bound;
    loop {
        if matches!(sh(client, id, "true").await, Ok((0, _))) {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Where the agent runs and the limit its workload is held to.
async fn cgroup(client: &Client, id: &SandboxId, faults: &mut Vec<String>) -> Outcome {
    let (_, comm) = sh(client, id, "cat /proc/1/comm").await?;
    if comm.trim() != "agentrun-agent" {
        faults.push(format!(
            "PID 1 is `{}`, not the agent agentrun-agent",
            comm.trim()
        ));
    }
    let (_, group) = sh(client, id, "cat /proc/1/cgroup").await?;
    if group.trim() != "0::/user" {
        faults.push(format!(
            "the agent's cgroup is `{}`, not 0::/user",
            group.trim()
        ));
    }
    let total = number(
        client,
        id,
        "awk '/MemTotal/ {print $2 * 1024}' /proc/meminfo",
    )
    .await?;
    // The kernel keeps a cgroup's limit in whole pages, so the agent's value reads back rounded.
    let wanted = (total - (total / 8).min(128 << 20)) / PAGE * PAGE;
    let max = number(client, id, "cat /sys/fs/cgroup/user/memory.max").await?;
    if max != wanted {
        faults.push(format!(
            "user/memory.max is {max}, not MemTotal less min(MemTotal / 8, 128 MiB) in whole pages, {wanted}"
        ));
    }
    Ok(())
}

/// The guest's tmpfs mounts: `/tmp` is a directory of the root, `/run` and `/dev/shm` are
/// bounded.
async fn tmpfs_mounts(client: &Client, id: &SandboxId, faults: &mut Vec<String>) -> Outcome {
    let (_, tmp) = sh(
        client,
        id,
        "awk '$2 == \"/tmp\" {print $3; n++} END {if (!n) print \"none\"}' /proc/mounts",
    )
    .await?;
    if tmp.trim() != "none" {
        faults.push(format!(
            "/tmp is a mount of its own (`{}`), not a directory of the root",
            tmp.trim()
        ));
    }
    let (_, mode) = sh(client, id, "stat -c %a /tmp").await?;
    if mode.trim() != "1777" {
        faults.push(format!("/tmp's mode is `{}`, not 1777", mode.trim()));
    }
    let (_, run) = sh(
        client,
        id,
        "set -- $(stat -f -c '%b %S' /run); echo \"$(awk '$2 == \"/run\" {t = $3} END {print t}' /proc/mounts) $(( $1 * $2 / 1024 ))\"",
    )
    .await?;
    if run.trim() != "tmpfs 65536" {
        faults.push(format!(
            "/run is `{}`, not a tmpfs of 65536 KiB",
            run.trim()
        ));
    }
    let (_, shm) = sh(
        client,
        id,
        "set -- $(stat -f -c '%b %S' /dev/shm); echo \"$(( $1 * $2 / 1024 )) $(awk '/MemTotal/ {print $2}' /proc/meminfo)\"",
    )
    .await?;
    let read: Vec<u64> = shm
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    // The kernel rounds a share of the memory to whole pages.
    match read[..] {
        [shm_kib, mem_kib] if shm_kib.abs_diff(mem_kib / 4) <= 4 => {}
        _ => faults.push(format!(
            "/dev/shm and MemTotal read `{}` KiB: /dev/shm is not a quarter of MemTotal within 4 KiB",
            shm.trim()
        )),
    }
    Ok(())
}

/// An OOM kill of a command, then of a command's descendant: each counted once.
async fn oom_kills(
    node: &Node,
    client: &Client,
    id: &SandboxId,
    faults: &mut Vec<String>,
) -> Outcome {
    // tail keeps a line that never ends, so it grows until the workload's limit ends it.
    let killed = run(client, id, "exec tail /dev/zero").await?;
    if !killed.oom_killed || killed.exit_code == 0 {
        faults.push(format!(
            "tail /dev/zero ended {} without an OOM kill reported: {}",
            killed.exit_code, killed.oom_killed
        ));
    }
    let (code, _) = sh(client, id, "true").await?;
    ensure!(code == 0, "the exec after an OOM kill answered {code}");
    within(KILL_COUNTED, || Ok(kills(&usage(node, id)?).0 >= 1)).await?;
    let (count, recent) = kills(&usage(node, id)?);
    let last = recent.last().cloned().unwrap_or_default();
    let recent = json!(recent);
    // Which of the kernel and the guard reaches it first is a race; each counts once.
    if count != 1
        || last["process"] != json!("tail")
        || !["cgroup", "early"].contains(&last["scope"].as_str().unwrap_or_default())
    {
        faults.push(format!(
            "after one OOM kill the usage counts {count}: {recent}"
        ));
    }
    // A kill the exec did not suffer itself is counted, and not reported to it.
    let survived = run(client, id, "tail /dev/zero; exit 0").await?;
    if survived.exit_code != 0 || survived.oom_killed {
        faults.push(format!(
            "a shell whose child the OOM killer ended exited {} with oom_killed {}",
            survived.exit_code, survived.oom_killed
        ));
    }
    within(KILL_COUNTED, || Ok(kills(&usage(node, id)?).0 >= 2)).await?;
    let (count, recent) = kills(&usage(node, id)?);
    if count != 2 {
        let recent = json!(recent);
        faults.push(format!(
            "after the descendant's OOM kill the usage counts {count}, not 2: {recent}"
        ));
    }
    Ok(())
}

/// The usage's entry of the supervised name `name`, where the guest reports one.
fn supervised_entry(node: &Node, id: &SandboxId, name: &str) -> Result<Option<Value>, String> {
    Ok(usage(node, id)?["guest"]["supervised"]
        .as_array()
        .and_then(|entries| entries.iter().find(|entry| entry["name"] == json!(name)))
        .cloned())
}

/// A counter of the supervised name `name`, 0 where the guest reports none.
fn supervised_count(node: &Node, id: &SandboxId, name: &str, field: &str) -> Result<u64, String> {
    Ok(supervised_entry(node, id, name)?
        .and_then(|entry| entry[field].as_u64())
        .unwrap_or(0))
}

/// Supervised commands: `flaky` fails with code 3 and is started again on its failure, its last
/// end its exit; `hung` fails its liveness check, is ended for it and, restarted on every end,
/// started again; after a pause and resume both go on being supervised.
async fn supervised(
    node: &Node,
    client: &Client,
    id: &SandboxId,
    faults: &mut Vec<String>,
) -> Outcome {
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let flaky = ExecRequest {
        name: Some("flaky".to_owned()),
        supervision: Some(Supervision {
            liveness: None,
            restart: Some(RestartPolicy::OnFailure),
        }),
        ..ExecRequest::new(["/bin/sh", "-c", "sleep 1; exit 3"])
    };
    // Nothing listens on the probe's port: every check fails.
    let hung = ExecRequest {
        name: Some("hung".to_owned()),
        supervision: Some(Supervision {
            liveness: Some(Liveness {
                probe: LivenessProbe::Tcp(TcpLivenessProbe {
                    port: u32::from(PROBE_PORT),
                }),
                period_ms: 1_000,
                timeout_ms: 1_000,
                failure_threshold: 3,
                initial_delay_ms: Some(2_000),
            }),
            restart: Some(RestartPolicy::Always),
        }),
        ..ExecRequest::new(["/bin/sh", "-c", "sleep 3600"])
    };
    // The executions' handles live for the step: the agent supervises the names meanwhile.
    let _flaky = agent
        .exec(&flaky)
        .await
        .ctx("exec a flaky supervised command")?;
    let _hung = agent
        .exec(&hung)
        .await
        .ctx("exec a hung supervised command")?;
    let restarted = within(SUPERVISION_BOUND, || {
        Ok(supervised_count(node, id, "flaky", "restarts")? >= 1)
    })
    .await?;
    let entry = supervised_entry(node, id, "flaky")?;
    if !restarted {
        faults.push(format!(
            "the flaky command was not started again after its failure within {} s: {entry:?}",
            SUPERVISION_BOUND.as_secs()
        ));
    }
    let last = entry
        .as_ref()
        .map_or(Value::Null, |entry| entry["last_end"].clone());
    if last["exit_code"] != json!(3) || last["liveness"] != json!(false) {
        faults.push(format!(
            "the flaky command's last end is {last}, not its exit with code 3"
        ));
    }
    let ended = within(SUPERVISION_BOUND, || {
        Ok(supervised_count(node, id, "hung", "liveness_kills")? >= 1)
    })
    .await?;
    let entry = supervised_entry(node, id, "hung")?;
    if !ended
        || entry
            .as_ref()
            .is_none_or(|entry| entry["last_end"]["liveness"] != json!(true))
    {
        faults.push(format!(
            "the hung command whose liveness check fails was not ended for it within {} s: {entry:?}",
            SUPERVISION_BOUND.as_secs()
        ));
    }
    let again = within(SUPERVISION_BOUND, || {
        Ok(supervised_count(node, id, "hung", "restarts")? >= 1)
    })
    .await?;
    if !again {
        faults.push(format!(
            "the hung command ended by its liveness was not started again within {} s: {:?}",
            SUPERVISION_BOUND.as_secs(),
            supervised_entry(node, id, "hung")?
        ));
    }
    let kills_before = supervised_count(node, id, "hung", "liveness_kills")?;
    let restarts_before = supervised_count(node, id, "flaky", "restarts")?;
    pause_resume(client, id, json!({})).await?;
    let resumed = within(SUPERVISION_BOUND, || {
        Ok(
            supervised_count(node, id, "hung", "liveness_kills")? > kills_before
                && supervised_count(node, id, "flaky", "restarts")? > restarts_before,
        )
    })
    .await?;
    if !resumed {
        faults.push(format!(
            "after a pause and resume the guest did not go on supervising within {} s: hung {:?}, flaky {:?}",
            SUPERVISION_BOUND.as_secs(),
            supervised_entry(node, id, "hung")?,
            supervised_entry(node, id, "flaky")?
        ));
    }
    Ok(())
}

/// An agent that stops answering is reported, nothing ends its VMM, and the report clears once
/// it answers.
async fn unresponsive(
    node: &Node,
    client: &Client,
    id: &SandboxId,
    faults: &mut Vec<String>,
) -> Outcome {
    let vmm = vmm_of(node, id)?;
    ensure!(
        node.host.stop_vmm(vmm.backend_id),
        "the VMM could not be stopped"
    );
    let reported = within(UNRESPONSIVE_BOUND, || {
        Ok(usage(node, id)?["agent_unresponsive_since_ms"]
            .as_u64()
            .unwrap_or(0)
            > 0)
    })
    .await;
    let alive = std::path::Path::new(&format!("/proc/{}", vmm.pid)).exists();
    node.host.continue_vmm(vmm.backend_id);
    if !reported? {
        faults.push(format!(
            "a stopped VMM's agent was not reported unresponsive within {} s",
            UNRESPONSIVE_BOUND.as_secs()
        ));
    }
    if !alive {
        faults.push("the node ended the VMM its agent stopped answering in".to_owned());
        return Ok(());
    }
    let cleared = within(UNRESPONSIVE_BOUND, || {
        Ok(usage(node, id)?["agent_unresponsive_since_ms"].is_null())
    })
    .await?;
    if !cleared {
        faults.push(format!(
            "the unresponsive report stays {} s after the VMM continued",
            UNRESPONSIVE_BOUND.as_secs()
        ));
    }
    let (code, _) = sh(client, id, "true").await?;
    ensure!(
        code == 0,
        "the exec after the VMM continued answered {code}"
    );
    Ok(())
}

/// The load the guard is asked to end: a file of the root disk to churn (a tmpfs's pages never
/// refault, so `dd` would meet the cgroup's OOM killer before the guard saw any churn), a hog
/// that holds 395 MiB, and a reader that churns the file's pages at the limit.
const CHURN: &str = "dd if=/dev/urandom of=/var/tmp/churn bs=1M count=120 2>/dev/null && sync; \
     setsid sh -c 'dd if=/dev/zero bs=395M count=1 2>/dev/null | sleep 170' >/dev/null 2>&1 & \
     setsid sh -c 'while true; do cat /var/tmp/churn >/dev/null; done' >/dev/null 2>&1 &";

/// Ends the churn's processes and its file.
const UNCHURN: &str = "pkill -f 'cat /var/tmp/churn'; pkill -x sleep; rm -f /var/tmp/churn; true";

/// Whether the usage holds an early kill of `dd`.
fn early_kill_of_dd(usage: &Value) -> bool {
    kills(usage)
        .1
        .iter()
        .any(|kill| kill["scope"] == json!("early") && kill["process"] == json!("dd"))
}

/// The memory guard, in a guest booted with diagnostics: the guard's priority; its rescue, which
/// raises the workload's limit for memory no process holds and lowers it after; its early kill
/// under churn, after which the agent answers; and a guard told to end nothing, which a stored
/// sample proves reached the guest.
async fn guard(node: &Node, client: &Client, faults: &mut Vec<String>) -> Outcome {
    let id = boot_diagnosed(client).await?;
    // The agent's main thread runs at the agent's own priority.
    let (_, nice) = sh(
        client,
        &id,
        "for t in /proc/1/task/*; do case \"$(cat \"$t/comm\" 2>/dev/null)\" in agentrun-guard) cut -d' ' -f19 \"$t/stat\"; exit 0;; esac; done; echo absent",
    )
    .await?;
    if nice.trim() != "-20" {
        faults.push(format!(
            "the agent's guard thread runs at nice `{}`, not -20",
            nice.trim()
        ));
    }
    let child = number(client, &id, "cut -d' ' -f19 /proc/self/stat").await;
    if child != Ok(0) {
        faults.push(format!("a command runs at nice {child:?}, not 0"));
    }
    // The rescue: memory no process holds, so the kernel's OOM killer finds nothing worth
    // ending. The write may itself be ended: the step asks only what follows.
    let base = number(client, &id, "cat /sys/fs/cgroup/user/memory.max").await?;
    let _ = sh(
        client,
        &id,
        "mkdir -p /mnt/guard && mount -t tmpfs -o size=600m tmpfs /mnt/guard && dd if=/dev/zero of=/mnt/guard/fill bs=1M count=520 2>/dev/null; true",
    )
    .await;
    if !answers_within(client, &id, Duration::from_secs(30)).await {
        faults.push(
            "the agent does not answer within 30 s of 520 MiB written to a 600 MiB tmpfs"
                .to_owned(),
        );
    }
    let mut raised = false;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if number(client, &id, "cat /sys/fs/cgroup/user/memory.max").await? > base {
            raised = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    if !raised {
        faults.push(format!(
            "the guard did not raise the workload's limit above its base {base} within 15 s of a 520 MiB tmpfs"
        ));
    }
    sh(client, &id, "umount /mnt/guard").await?;
    let mut lowered = false;
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if number(client, &id, "cat /sys/fs/cgroup/user/memory.max").await? == base {
            lowered = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    if !lowered {
        faults.push(format!(
            "the raised limit did not come back to its base {base} within 30 s of the tmpfs's unmount"
        ));
    }
    // The early kill: file pages churning at the limit end the largest process before the
    // kernel would.
    sh(client, &id, CHURN).await?;
    let early = within(Duration::from_secs(90), || {
        Ok(early_kill_of_dd(&usage(node, &id)?))
    })
    .await?;
    if !early {
        faults.push(format!(
            "churn at the limit gave no early kill of dd within 90 s: {:?}",
            kills(&usage(node, &id)?).1
        ));
    }
    match sh(client, &id, "true").await {
        Ok((0, _)) => {}
        other => faults.push(format!(
            "the agent does not answer after the early kill: {other:?}"
        )),
    }
    let _ = sh(client, &id, UNCHURN).await;
    client
        .delete_sandbox(&id)
        .await
        .ctx("end the guarded sandbox")?;

    // The guard told to end nothing: longer than it took to end the same load above, no early
    // kill, and a stored sample that proves the setting reached the guest.
    let unguarded = boot_with(
        client,
        json!({"diagnostics": {"enabled": true}, "memory_guard": {"early_kill": false}}),
        "a 512 MiB boot whose guard ends nothing",
    )
    .await?;
    sh(client, &unguarded, CHURN).await?;
    tokio::time::sleep(Duration::from_secs(15)).await;
    if early_kill_of_dd(&usage(node, &unguarded)?)
        || kills(&usage(node, &unguarded)?)
            .1
            .iter()
            .any(|kill| kill["scope"] == json!("early"))
    {
        faults.push("a guard told to end nothing made an early kill".to_owned());
    }
    if !samples(node, &unguarded)?
        .iter()
        .any(|sample| sample["sample"]["guard"]["early_kill"] == json!(false))
    {
        faults.push(
            "no stored sample of the guest whose guard ends nothing reads guard.early_kill false"
                .to_owned(),
        );
    }
    let _ = sh(client, &unguarded, UNCHURN).await;
    client
        .delete_sandbox(&unguarded)
        .await
        .ctx("end the unguarded sandbox")?;
    Ok(())
}

/// Fills the workload's cache of names in `dir`, then waits for the guest at rest to give at
/// least 8 MiB of it back; the fault says `when`.
async fn rests(client: &Client, id: &SandboxId, dir: &str, when: &str) -> Result<(), String> {
    const NAMES: &str =
        "awk '$1 == \"slab_reclaimable\" {print $2}' /sys/fs/cgroup/user/memory.stat";
    let made = format!(
        "mkdir -p {dir} && cd {dir} && i=0 && while [ $i -lt 10000 ]; do : > f$i; i=$((i + 1)); done; sync"
    );
    let (code, _) = sh(client, id, &made).await?;
    ensure!(code == 0, "{when}: 10,000 files in {dir} ended with {code}");
    let held = number(client, id, NAMES).await?;
    let mut least = held;
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        least = least.min(number(client, id, NAMES).await?);
        if held - least >= 8 << 20 {
            return Ok(());
        }
    }
    Err(format!(
        "{when}: a guest told to give its caches back after 5 s of rest held {held} bytes of names, and never less than {least} in the minute after"
    ))
}

/// A guest whose sandbox asks for it gives back the names that its kernel cached, once its
/// workload rests: as it was created, after a pause and a resume, and as a fork's child.
async fn resting(client: &Client, faults: &mut Vec<String>) -> Outcome {
    let id = boot_with(
        client,
        json!({"idle_reclaim": {"after_secs": 5, "min_growth_mib": 8, "max_cpu_millicores": 200}}),
        "a 512 MiB boot that gives its caches back at rest",
    )
    .await?;
    faults.extend(rests(client, &id, "/var/tmp/a", "created").await.err());
    pause_resume(client, &id, json!({})).await?;
    faults.extend(rests(client, &id, "/var/tmp/b", "resumed").await.err());
    let forked = client
        .fork_sandbox(&id, &model(json!({"count": 1}))?)
        .await
        .ctx("fork the resting guest")?;
    let children = fork_children(client, forked, Duration::from_secs(60)).await?;
    ensure!(children.len() == 1, "a fork of 1 made {children:?}");
    faults.extend(
        rests(client, &children[0], "/var/tmp/c", "forked")
            .await
            .err(),
    );
    for ended in [&children[0], &id] {
        client
            .delete_sandbox(ended)
            .await
            .ctx("end a resting sandbox")?;
    }
    Ok(())
}

/// The diagnostics store: nothing below the watermark, samples of a load and of an OOM kill
/// that say what the sandbox was sold as, samples kept once the load ends, and the store's
/// samples still answered after the sandbox ended; at watermark 0 a quiet guest records at once.
async fn diagnostics(node: &Node, client: &Client, faults: &mut Vec<String>) -> Outcome {
    let id = boot_diagnosed(client).await?;
    tokio::time::sleep(Duration::from_secs(8)).await;
    let stored = samples(node, &id)?.len();
    if stored != 0 {
        faults.push(format!(
            "a guest below its watermark stored {stored} samples, not none"
        ));
    }
    let (_, thread) = sh(
        client,
        &id,
        "if cat /proc/1/task/*/comm 2>/dev/null | grep -q '^agentrun-diagno'; then echo yes; else echo no; fi",
    )
    .await?;
    if thread.trim() != "yes" {
        faults.push("the guest's agent runs no recorder thread agentrun-diagno".to_owned());
    }
    sh(
        client,
        &id,
        "dd if=/dev/zero bs=350M count=1 2>/dev/null | sleep 8",
    )
    .await?;
    let stored = within(Duration::from_secs(30), || {
        Ok(!samples(node, &id)?.is_empty())
    })
    .await?;
    if !stored {
        faults.push("a 350 MiB load stored no sample within 30 s".to_owned());
    }
    let now = samples(node, &id)?;
    if !now.iter().any(|sample| {
        sample["sample"]["top"]
            .as_array()
            .is_some_and(|top| top.iter().any(|process| process["comm"] == json!("dd")))
    }) {
        faults.push("no stored sample's top names the 350 MiB dd".to_owned());
    }
    if now.is_empty()
        || !now
            .iter()
            .all(|sample| sample["sample"]["online_cpus"].as_u64().unwrap_or(0) > 0)
    {
        faults.push("a stored sample counts no online CPU".to_owned());
    }
    // A sample keeps what the sandbox was sold as.
    let instance = now
        .last()
        .map_or(Value::Null, |sample| sample["instance"].clone());
    if instance["mem_mib"] != json!(512)
        || instance["class"] != json!("latency_sensitive")
        || instance["template_ref"] != json!(TEMPLATE)
    {
        faults.push(format!(
            "the last sample's instance is {instance}, not 512 MiB latency_sensitive {TEMPLATE}"
        ));
    }
    // Back below the watermark: two drains, then no new sample, and the stored ones stay.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let before = samples(node, &id)?.len();
    tokio::time::sleep(Duration::from_secs(8)).await;
    let after = samples(node, &id)?.len();
    if after != before {
        faults.push(format!(
            "back below the watermark the stored samples went from {before} to {after}"
        ));
    }
    run(client, &id, "exec tail /dev/zero").await?;
    let event = within(Duration::from_secs(30), || {
        Ok(samples(node, &id)?.iter().any(|sample| {
            sample["sample"]["trigger"] == json!("event")
                && sample["sample"]["kills"]
                    .as_array()
                    .is_some_and(|kills| !kills.is_empty())
        }))
    })
    .await?;
    if !event {
        faults.push("an OOM kill stored no event sample with its kills within 30 s".to_owned());
    }
    client
        .delete_sandbox(&id)
        .await
        .ctx("end the sampled sandbox")?;
    // The route answers from the node's file after the sandbox ended, its samples kept.
    match samples(node, &id) {
        Ok(kept) if !kept.is_empty() => {}
        Ok(_) => faults.push(
            "after the delete the store answers for the sandbox with no stored sample".to_owned(),
        ),
        Err(error) => faults.push(format!(
            "the store no longer answers after the delete: {error}"
        )),
    }
    let quiet = boot_with(
        client,
        json!({"diagnostics": {"enabled": true, "watermark_percent": 0}}),
        "a boot with diagnostics at watermark 0",
    )
    .await?;
    let recorded = within(Duration::from_secs(10), || {
        Ok(!samples(node, &quiet)?.is_empty())
    })
    .await?;
    if !recorded {
        faults.push("at watermark 0 a quiet guest stored no sample within 10 s".to_owned());
    }
    client
        .delete_sandbox(&quiet)
        .await
        .ctx("end the watermark-0 sandbox")?;
    Ok(())
}

/// How long the guest's root stands still under an upload, and how soon a command beside it must
/// answer.
const FROZEN_SECS: u64 = 8;
const BESIDE: Duration = Duration::from_secs(4);

/// An upload to a filesystem that stands still waits for it and holds up no command; once the
/// filesystem goes on, the file is whole.
async fn frozen_root(client: &Client, id: &SandboxId, faults: &mut Vec<String>) -> Outcome {
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    crate::isolation::install(client, id).await?;
    // One process holds the freeze and ends it, so nothing has to start in between. An overlay
    // does not freeze: its disk does.
    let request = ExecRequest::new([
        crate::isolation::GUEST_PROGRAM,
        "freeze",
        "--seconds",
        &FROZEN_SECS.to_string(),
        "/",
        "/run/agentrun-storage/root",
    ]);
    let mut freeze = agent.exec(&request).await.ctx("freeze the root")?;
    loop {
        match freeze.next().await.ctx("the freeze")? {
            Some(ExecEvent::Output { data, .. }) if data.starts_with(b"{\"frozen\"") => break,
            Some(ExecEvent::Output { .. }) => {}
            other => return Err(format!("the root did not freeze: {other:?}")),
        }
    }
    let frozen = Instant::now();
    let bytes = vec![0x5a_u8; 1 << 20];
    let path = "/var/tmp/uploaded-while-frozen";
    let upload = async {
        let options = UploadOptions::default();
        let done = agent.upload_bytes(path, &bytes, &options).await;
        (done.map(|_| ()), frozen.elapsed())
    };
    let beside = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let asked = Instant::now();
        let answer = sh(client, id, "echo beside").await;
        (answer, asked.elapsed())
    };
    let ((uploaded, took), (answer, answered)) = tokio::join!(upload, beside);
    println!(
        "  beside an upload to a frozen root a command took {:.0} ms; the upload ended after {:.1} s",
        answered.as_secs_f64() * 1e3,
        took.as_secs_f64()
    );
    if answered > BESIDE || !matches!(&answer, Ok((0, out)) if out.trim() == "beside") {
        faults.push(format!(
            "beside an upload to a frozen root a command answered {answer:?} after {answered:?}"
        ));
    }
    if let Err(error) = uploaded {
        faults.push(format!("the upload failed after the thaw: {error}"));
        return Ok(());
    }
    if took < Duration::from_secs(FROZEN_SECS / 2) {
        faults.push(format!(
            "the root stood still, and the upload ended after {took:?}"
        ));
    }
    let back = agent.download_bytes(path).await.ctx("read it back")?;
    if back != bytes {
        faults.push("the file uploaded over a freeze reads back otherwise".to_owned());
    }
    Ok(())
}

pub fn guest_health() -> Outcome {
    crate::real::needs_real("the workload cgroup, its OOM kills and the guard are a real guest's")?;
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = NODE_LINES.to_owned();
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    let mut faults = Vec::new();
    node.block_on(async {
        let id = boot(&client).await?;
        cgroup(&client, &id, &mut faults).await?;
        tmpfs_mounts(&client, &id, &mut faults).await?;
        oom_kills(&node, &client, &id, &mut faults).await?;
        supervised(&node, &client, &id, &mut faults).await?;
        unresponsive(&node, &client, &id, &mut faults).await?;
        frozen_root(&client, &id, &mut faults).await?;
        client
            .delete_sandbox(&id)
            .await
            .ctx("end the first sandbox")?;
        guard(&node, &client, &mut faults).await?;
        resting(&client, &mut faults).await?;
        diagnostics(&node, &client, &mut faults).await
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
