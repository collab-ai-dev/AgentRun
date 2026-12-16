//! further.03-guest-health: the guest's workload cgroup and its OOM kills, supervised commands
//! (a restart on failure, a liveness kill, and the liveness kill again after a pause and
//! resume), an agent that stops answering, the memory guard, and the diagnostics store.

use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::{
    ExecRequest, Liveness, LivenessProbe, RestartPolicy, Supervision, TcpLivenessProbe,
};
use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::ensure;
use crate::further::{pause_resume, sh, vmm_of};
use crate::node::{Node, NodeSetup, TEMPLATE, TENANT};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model};

const PAGE: u64 = 4096;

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

async fn boot(client: &Client) -> Result<SandboxId, String> {
    id_of(
        &client
            .create_sandbox(&model(json!({
                "source": {"kind": "boot", "template": TEMPLATE, "vcpus": 1, "mem_mib": 512},
                "delivery": {"warm": "never"}
            }))?)
            .await
            .ctx("a 512 MiB boot")?,
    )
}

/// A 512 MiB boot that asks for diagnostics at the node's period and watermark: a guest created
/// without them records nothing.
async fn boot_diagnosed(client: &Client) -> Result<SandboxId, String> {
    id_of(
        &client
            .create_sandbox(&model(json!({
                "source": {"kind": "boot", "template": TEMPLATE, "vcpus": 1, "mem_mib": 512},
                "delivery": {"warm": "never"},
                "diagnostics": {"enabled": true}
            }))?)
            .await
            .ctx("a 512 MiB boot with diagnostics")?,
    )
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

/// The workload cgroup and its OOM kills.
async fn cgroup(node: &Node, client: &Client, id: &SandboxId, faults: &mut Vec<String>) -> Outcome {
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
    let wanted = (total - (total / 8).min(128 << 20)) / PAGE * PAGE;
    let max = number(client, id, "cat /sys/fs/cgroup/user/memory.max").await?;
    if max != wanted {
        faults.push(format!("user/memory.max is {max}, not {wanted}"));
    }
    let killed = run(client, id, "exec tail /dev/zero").await?;
    if !killed.oom_killed || killed.exit_code == 0 {
        faults.push(format!(
            "tail /dev/zero ended {} without an OOM kill reported: {}",
            killed.exit_code, killed.oom_killed
        ));
    }
    let (code, _) = sh(client, id, "true").await?;
    ensure!(code == 0, "the exec after an OOM kill answered {code}");
    let (count, recent) = kills(&usage(node, id)?);
    let last = recent.last().cloned().unwrap_or_default();
    if count != 1
        || last["process"] != json!("tail")
        || !["cgroup", "early"].contains(&last["scope"].as_str().unwrap_or_default())
    {
        faults.push(format!(
            "after one OOM kill the usage reads {count}: {last}"
        ));
    }
    let survived = run(client, id, "tail /dev/zero; exit 0").await?;
    if survived.exit_code != 0 || survived.oom_killed {
        faults.push(format!(
            "a shell whose child the OOM killer ended exited {} with oom_killed {}",
            survived.exit_code, survived.oom_killed
        ));
    }
    let (count, _) = kills(&usage(node, id)?);
    if count != 2 {
        faults.push(format!("after two OOM kills the usage counts {count}"));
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

/// Supervised commands: a flaky one restarted on its failure, a hung one whose liveness check
/// fails and which is restarted, and the liveness kill again after a pause and resume.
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
                probe: LivenessProbe::Tcp(TcpLivenessProbe { port: 18_080 }),
                period_ms: 1_000,
                timeout_ms: 500,
                failure_threshold: 2,
                initial_delay_ms: Some(1_000),
            }),
            restart: Some(RestartPolicy::OnFailure),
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
    let restarted = within(Duration::from_secs(30), || {
        Ok(supervised_count(node, id, "flaky", "restarts")? >= 1)
    })
    .await?;
    if !restarted {
        faults.push(format!(
            "the flaky command was not restarted on failure within 30 s: {:?}",
            supervised_entry(node, id, "flaky")?
        ));
    }
    let killed = within(Duration::from_secs(30), || {
        Ok(supervised_count(node, id, "hung", "liveness_kills")? >= 1
            && supervised_count(node, id, "hung", "restarts")? >= 1)
    })
    .await?;
    if !killed {
        faults.push(format!(
            "the hung command's failed liveness neither ended nor restarted it within 30 s: {:?}",
            supervised_entry(node, id, "hung")?
        ));
    }
    let before = supervised_count(node, id, "hung", "liveness_kills")?;
    pause_resume(client, id, json!({})).await?;
    let again = within(Duration::from_secs(30), || {
        Ok(supervised_count(node, id, "hung", "liveness_kills")? > before)
    })
    .await?;
    if !again {
        faults.push(format!(
            "after a pause and resume the hung command's liveness did not end it again within 30 s: {:?}",
            supervised_entry(node, id, "hung")?
        ));
    }
    Ok(())
}

/// An agent that stops answering is reported, and the report clears once it answers.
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
    let reported = within(Duration::from_secs(60), || {
        Ok(usage(node, id)?["agent_unresponsive_since_ms"]
            .as_u64()
            .unwrap_or(0)
            > 0)
    })
    .await;
    let alive = std::path::Path::new(&format!("/proc/{}", vmm.pid)).exists();
    node.host.continue_vmm(vmm.backend_id);
    if !reported? {
        faults.push("a stopped VMM's agent was never reported unresponsive".to_owned());
    }
    if !alive {
        faults.push("the node ended the VMM its agent stopped answering in".to_owned());
        return Ok(());
    }
    let cleared = within(Duration::from_secs(60), || {
        Ok(usage(node, id)?["agent_unresponsive_since_ms"].is_null())
    })
    .await?;
    if !cleared {
        faults.push("the unresponsive report stays after the VMM continued".to_owned());
    }
    let (code, _) = sh(client, id, "true").await?;
    ensure!(
        code == 0,
        "the exec after the VMM continued answered {code}"
    );
    Ok(())
}

/// The memory guard: the agent's priority, a limit raised for a tmpfs and lowered after, and an
/// early kill under churn.
async fn guard(node: &Node, client: &Client, id: &SandboxId, faults: &mut Vec<String>) -> Outcome {
    // The guard is the agent's thread `agentrun-agent-guard`, its name cut to 15 bytes; the
    // agent's main thread runs at the agent's own priority.
    let (_, nice) = sh(
        client,
        id,
        "for t in /proc/[0-9]*/task/*; do c=$(cat $t/comm 2>/dev/null); case $c in agentrun-agent-*) echo $(cut -d' ' -f19 $t/stat); break;; esac; done",
    )
    .await?;
    if nice.trim() != "-20" {
        faults.push(format!(
            "the agent's guard thread runs at nice `{}`, not -20",
            nice.trim()
        ));
    }
    let child = number(client, id, "cut -d' ' -f19 /proc/self/stat").await;
    if child != Ok(0) {
        faults.push(format!("a command runs at nice {child:?}, not 0"));
    }
    let base = number(client, id, "cat /sys/fs/cgroup/user/memory.max").await?;
    sh(
        client,
        id,
        "mkdir -p /mnt/guard && mount -t tmpfs -o size=600m tmpfs /mnt/guard && dd if=/dev/zero of=/mnt/guard/fill bs=1M count=520 2>/dev/null",
    )
    .await?;
    let mut raised = false;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if number(client, id, "cat /sys/fs/cgroup/user/memory.max").await? > base {
            raised = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    if !raised {
        faults.push("a 520 MiB tmpfs did not raise the workload's limit within 15 s".to_owned());
    }
    sh(client, id, "umount /mnt/guard").await?;
    let mut lowered = false;
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if number(client, id, "cat /sys/fs/cgroup/user/memory.max").await? == base {
            lowered = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    if !lowered {
        faults.push(
            "the raised limit did not return to its base within 30 s of the tmpfs's unmount (issue 0152)"
                .to_owned(),
        );
    }
    // The churn reads a file of the root disk: a tmpfs's pages never refault, so `dd` met the
    // cgroup's OOM before the guard saw any churn.
    sh(
        client,
        id,
        "dd if=/dev/urandom of=/var/tmp/churn bs=1M count=120 2>/dev/null; \
         setsid sh -c 'dd if=/dev/zero bs=395M count=1 2>/dev/null | sleep 170' >/dev/null 2>&1 & \
         setsid sh -c 'while true; do cat /var/tmp/churn >/dev/null; done' >/dev/null 2>&1 &",
    )
    .await?;
    let early = within(Duration::from_secs(90), || {
        let (_, recent) = kills(&usage(node, id)?);
        Ok(recent
            .iter()
            .any(|kill| kill["scope"] == json!("early") && kill["process"] == json!("dd")))
    })
    .await?;
    if !early {
        faults.push(format!(
            "churn under a 395 MiB dd gave no early kill of dd in 90 s: {}",
            kills(&usage(node, id)?).1.len()
        ));
    }
    sh(
        client,
        id,
        "pkill -f 'cat /var/tmp/churn' ; pkill -x sleep; rm -f /var/tmp/churn; true",
    )
    .await?;
    Ok(())
}

/// The diagnostics store.
async fn diagnostics(node: &Node, client: &Client, faults: &mut Vec<String>) -> Outcome {
    let id = boot_diagnosed(client).await?;
    let quiet = within(Duration::from_secs(8), || {
        Ok(!samples(node, &id)?.is_empty())
    })
    .await?;
    if quiet {
        faults.push("a guest below its watermark stored samples".to_owned());
    }
    let (_, thread) = sh(
        client,
        &id,
        "cat /proc/[0-9]*/task/*/comm 2>/dev/null | grep -c '^agentrun-diagno'",
    )
    .await?;
    if thread.trim().parse::<u64>().unwrap_or(0) == 0 {
        faults.push("the guest runs no diagnostics thread".to_owned());
    }
    sh(
        client,
        &id,
        "dd if=/dev/zero bs=350M count=1 2>/dev/null | sleep 8",
    )
    .await?;
    let top = within(Duration::from_secs(30), || {
        Ok(samples(node, &id)?.iter().any(|sample| {
            sample["sample"]["top"]
                .as_array()
                .is_some_and(|top| top.iter().any(|process| process["comm"] == json!("dd")))
        }))
    })
    .await?;
    if !top {
        faults.push("a 350 MiB dd stored no sample whose top holds it".to_owned());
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
        faults.push("an OOM kill stored no event sample".to_owned());
    }
    client
        .delete_sandbox(&id)
        .await
        .ctx("end the sampled sandbox")?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    if let Err(error) = samples(node, &id) {
        faults.push(format!(
            "the store no longer answers after the delete: {error}"
        ));
    }
    Ok(())
}

pub fn guest_health() -> Outcome {
    crate::real::needs_real("the workload cgroup, its OOM kills and the guard are a real guest's")?;
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra =
        "\n[lifecycle]\nagent_probe_period_secs = 5\n[diagnostics]\ndrain_period_secs = 2\n"
            .to_owned();
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    let mut faults = Vec::new();
    node.block_on(async {
        let id = boot(&client).await?;
        cgroup(&node, &client, &id, &mut faults).await?;
        supervised(&node, &client, &id, &mut faults).await?;
        pause_resume(&client, &id, json!({})).await?;
        unresponsive(&node, &client, &id, &mut faults).await?;
        guard(&node, &client, &id, &mut faults).await?;
        let _ = client.delete_sandbox(&id).await;
        diagnostics(&node, &client, &mut faults).await
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
