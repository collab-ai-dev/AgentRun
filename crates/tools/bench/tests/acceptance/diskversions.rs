//! further.20-disk-versions: versions of a running data disk on one node, with a real guest.
//! further.21-disk-versions-of-two-disks: versions that hold the root, two disks cut at one
//! instant, and a disk whose older versions went.
//!
//! A guest appends to a log on its data disk for the whole run. The scenario takes versions of
//! the running disk with nothing synced, starts other sandboxes from some of them, pauses and
//! resumes, changes the rules, kills the control process under a loop of takes, and ends the
//! source. Each step that fails is one fault of the outcome; only a missing precondition ends
//! the run early.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_sdk::models::ResumeRequest;
use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::ensure;
use crate::further::{pause, sh};
use crate::node::{Node, TEMPLATE, TENANT_TOKEN};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state};

/// How many versions the first step takes: past the files that one chain holds, so that the
/// folds behind the takes are part of what is shown.
const VERSIONS: usize = 40;
/// The vCPUs of each guest: a disk has one queue for each, and with two of them there is one that
/// serves nothing between two takes.
const VCPUS: u32 = 2;
/// The most files a store may have after them.
const MOST_LAYERS: u64 = 28;
/// The versions that clones begin as, by their place among the first [`VERSIONS`].
const CLONED: [usize; 3] = [3, 20, 40];
/// The space of the versions of a clone, in bytes.
const CLONE_SPACE: u64 = 64 << 20;

/// How many versions of the root and the data disk together the eighth step takes.
const BOTH_VERSIONS: u64 = 6;
/// Versions of both disks of one running guest, more than the 31 files that a chain has room for.
const MANY_VERSIONS: u64 = 36;
/// How many times the control process is killed under a loop of takes.
const KILLS: usize = 3;

fn key() -> String {
    agentrun_identity::Uuid::now_v7().to_string()
}

/// One call of a version route of `id`, as the tenant.
fn call(
    node: &Node,
    method: &str,
    id: &SandboxId,
    rest: &str,
    body: Option<&Value>,
) -> Result<crate::raw::Answer, String> {
    let key = key();
    crate::raw::call_within(
        node.api,
        method,
        &format!("/v1/sandboxes/{id}/disk-versions{rest}"),
        TENANT_TOKEN,
        &[("Idempotency-Key", key.as_str())],
        body,
        Duration::from_secs(90),
    )
}

/// Takes a version: its ID.
fn take(node: &Node, id: &SandboxId) -> Result<String, String> {
    let answer = call(node, "POST", id, "", Some(&json!({})))?;
    ensure!(
        answer.status == 201,
        "a take answered {} {}",
        answer.status,
        answer.body
    );
    answer.body["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("a take answered no ID: {}", answer.body))
}

/// Every version of `id`, oldest first, and the number of files of its store.
fn list(node: &Node, id: &SandboxId) -> Result<(Vec<String>, u64), String> {
    let mut ids = Vec::new();
    let mut cursor = String::new();
    loop {
        let answer = call(node, "GET", id, &format!("?limit=25{cursor}"), None)?;
        ensure!(
            answer.status == 200,
            "the list answered {} {}",
            answer.status,
            answer.body
        );
        for version in answer.body["versions"].as_array().into_iter().flatten() {
            ids.push(version["id"].as_str().unwrap_or_default().to_owned());
        }
        match answer.body["next_cursor"].as_str() {
            Some(next) => cursor = format!("&cursor={next}"),
            None => {
                return Ok((ids, answer.body["layers"].as_u64().unwrap_or(u64::MAX)));
            }
        }
    }
}

async fn create(client: &Client, path: &str, from: Option<&str>) -> Result<SandboxId, String> {
    let mut disk = json!({"path": path, "size_gib": 1});
    if let Some(version) = from {
        disk["from_version"] = json!(version);
    }
    let mut request = json!({
        "source": {"kind": "boot", "template": TEMPLATE, "vcpus": VCPUS},
        "data_disk": disk
    });
    // A clone takes a version or two: a small space keeps the charge of each one small.
    if from.is_some() {
        request["disk_versions"] = json!({"rules": {"max_bytes": CLONE_SPACE}});
    }
    let created = client
        .create_sandbox(&model(request)?)
        .await
        .ctx("a create with a data disk")?;
    // The ID is the answer's own field: a refusal may name a version, and with it the ID of
    // another sandbox.
    id_of(&created)
}

/// A create whose root keeps versions, or begins as the root of `from`, and that has a data
/// disk at `path` where one is asked for.
async fn create_root(
    client: &Client,
    path: Option<&str>,
    keeps: bool,
    from: Option<&str>,
) -> Result<SandboxId, String> {
    let mut versions = json!({"rules": {"max_bytes": CLONE_SPACE}});
    if keeps {
        versions["root"] = json!(true);
    }
    if let Some(version) = from {
        versions["root_from_version"] = json!(version);
    }
    let mut request = json!({
        "source": {"kind": "boot", "template": TEMPLATE, "vcpus": VCPUS},
        "disk_versions": versions
    });
    if let Some(path) = path {
        request["data_disk"] = json!({"path": path, "size_gib": 1});
        // The source's data disk is in the version beside its root: the clone begins with both.
        if let Some(version) = from {
            request["data_disk"]["from_version"] = json!(version);
        }
    }
    let created = client
        .create_sandbox(&model(request)?)
        .await
        .ctx("a create whose root keeps versions")?;
    id_of(&created)
}

/// Takes a version that holds the root too: its ID.
fn take_root(node: &Node, id: &SandboxId) -> Result<String, String> {
    let answer = call(node, "POST", id, "", Some(&json!({"root": true})))?;
    ensure!(
        answer.status == 201,
        "a take of the root answered {} {}",
        answer.status,
        answer.body
    );
    answer.body["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("a take answered no ID: {}", answer.body))
}

/// Whether the guest's root overlay is mounted `volatile`.
async fn root_is_volatile(client: &Client, id: &SandboxId) -> Result<bool, String> {
    let (_, out) = sh(
        client,
        id,
        "grep -c ' / overlay .*volatile' /proc/self/mounts || true",
    )
    .await?;
    Ok(out.trim() != "0")
}

/// Writes `n` in place in a file of the root and then in one of the data disk, each with a sync,
/// so that the two disks are ordered: the data disk's number is never ahead of the root's.
async fn write_both(client: &Client, id: &SandboxId, n: u64) -> Outcome {
    let number = format!("{n:08}");
    let (code, out) = sh(
        client,
        id,
        &format!(
            "printf %s {number} | dd of=/var/lib/counter bs=8 count=1 conv=notrunc,fsync \
             status=none && printf %s {number} | dd of=/work/counter bs=8 count=1 \
             conv=notrunc,fsync status=none"
        ),
    )
    .await?;
    ensure!(code == 0, "the guest did not write both counters: {out}");
    Ok(())
}

/// The counters of the root and of the data disk, as a clone reads them.
async fn counters(client: &Client, id: &SandboxId) -> Result<(u64, u64), String> {
    let (_, out) = sh(
        client,
        id,
        "cat /var/lib/counter 2>/dev/null; echo; cat /work/counter 2>/dev/null",
    )
    .await?;
    let mut lines = out.lines();
    let read = |text: Option<&str>| text.unwrap_or("").trim().parse::<u64>().unwrap_or(0);
    Ok((read(lines.next()), read(lines.next())))
}

/// Waits until the guest has mounted `path`.
async fn mounted(client: &Client, id: &SandboxId, path: &str) -> Outcome {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let (code, _) = sh(client, id, &format!("grep -q ' {path} ext4 ' /proc/mounts")).await?;
        if code == 0 {
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "{path} is not mounted within 20 s"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// The files of the VM of `id` as the node names them, for the text of a failure.
fn names_of(node: &Node, id: &SandboxId) -> String {
    let Some(data) = node.configuration.node.data_dirs().first().cloned() else {
        return String::new();
    };
    let listed = std::process::Command::new("find")
        .arg(data.join("deltas"))
        .args(["-path", &format!("*{id}*"), "-printf", "%P %y %i %n %l\\n"])
        .output();
    listed.map_or_else(
        |error| format!("the VM's files are unreadable: {error}"),
        |out| String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

/// The last number of the guest's log.
async fn log_end(client: &Client, id: &SandboxId) -> Result<u64, String> {
    let (_, out) = sh(client, id, "tail -n 1 /work/log 2>/dev/null").await?;
    Ok(out.trim().parse().unwrap_or(0))
}

/// What a clone of the version `n` must hold at `path`: the session file and the tree that were
/// written before that take, and none of a later one.
async fn expect_session(client: &Client, id: &SandboxId, path: &str, n: usize) -> Outcome {
    let (_, session) = sh(client, id, &format!("cat {path}/session 2>&1")).await?;
    ensure!(
        session.trim() == n.to_string(),
        "a clone of version {n} reads the session `{}`",
        session.trim()
    );
    let (_, tree) = sh(
        client,
        id,
        &format!("ls {path}/tree | wc -l; cat {path}/tree/{n}/leaf 2>&1"),
    )
    .await?;
    let lines: Vec<&str> = tree.lines().map(str::trim).collect();
    ensure!(
        lines == [n.to_string().as_str(), format!("leaf {n}").as_str()],
        "a clone of version {n} reads the tree {lines:?}"
    );
    Ok(())
}

/// Unmounts the data disk of a clone and checks its filesystem with no repair, where the
/// template has the tool. `Ok(false)` where it has none.
async fn clean(client: &Client, id: &SandboxId, path: &str) -> Result<bool, String> {
    let (code, _) = sh(client, id, "command -v e2fsck >/dev/null").await?;
    if code != 0 {
        return Ok(false);
    }
    let script = format!(
        "dev=$(awk '$2 == \"{path}\" {{print $1}}' /proc/mounts); umount {path} && e2fsck -fn \"$dev\" 2>&1"
    );
    let (code, out) = sh(client, id, &script).await?;
    ensure!(
        code == 0,
        "the disk of a clone is not clean: {code} {}",
        out.lines().last().unwrap_or_default()
    );
    Ok(true)
}

pub fn disk_versions() -> Outcome {
    crate::real::needs_real("a disk version is cut under a real guest that writes its disk back")?;
    let mut node = Node::standalone("node-a")?;
    let client = node.client()?;
    let mut faults: Vec<String> = Vec::new();
    let mut step = |what: &str, outcome: Outcome| {
        if let Err(fault) = outcome {
            faults.push(format!("{what}: {fault}"));
        }
    };

    // Step 1: a writer that never stops, and versions with nothing synced.
    let source = node.block_on(async {
        let id = create(&client, "/work", None).await?;
        mounted(&client, &id, "/work").await?;
        let (code, out) = sh(
            &client,
            &id,
            "mkdir -p /work/tree && (n=0; while :; do n=$((n+1)); echo $n >> /work/log; sleep 0.05; done) >/dev/null 2>&1 &",
        )
        .await?;
        ensure!(code == 0, "the guest's writer did not start: {out}");
        Ok::<_, String>(id)
    })?;
    let mut versions: Vec<String> = Vec::new();
    for n in 1..=VERSIONS {
        node.block_on(sh(
            &client,
            &source,
            &format!("echo {n} > /work/session && mkdir -p /work/tree/{n} && echo leaf {n} > /work/tree/{n}/leaf"),
        ))?;
        versions.push(take(&node, &source).map_err(|fault| format!("version {n}: {fault}"))?);
    }
    step(
        "the versions of the first step",
        (|| {
            let (listed, _) = list(&node, &source)?;
            ensure!(
                listed == versions,
                "the list has {} versions, {VERSIONS} were answered",
                listed.len()
            );
            // The folds run behind the takes: the store comes down to its bound.
            let mut layers = 0;
            crate::node::until("the folds", Duration::from_secs(120), || {
                layers = list(&node, &source).map_or(u64::MAX, |(_, layers)| layers);
                layers <= MOST_LAYERS
            })
            .map_err(|fault| format!("{fault}: the store has {layers} files"))
        })(),
    );
    step(
        "the same key answers the same version",
        (|| {
            let key = key();
            let once = |_: ()| {
                crate::raw::call_within(
                    node.api,
                    "POST",
                    &format!("/v1/sandboxes/{source}/disk-versions"),
                    TENANT_TOKEN,
                    &[("Idempotency-Key", key.as_str())],
                    Some(&json!({"labels": {"step": "key"}})),
                    Duration::from_secs(90),
                )
            };
            let (first, second) = (once(())?, once(())?);
            ensure!(
                first.status == 201 && first.body["id"] == second.body["id"],
                "two takes under one key answered {} {} and {} {}",
                first.status,
                first.body["id"],
                second.status,
                second.body["id"]
            );
            let extra = first.body["id"].as_str().unwrap_or_default().to_owned();
            let answer = call(&node, "DELETE", &source, &format!("/{extra}"), None)?;
            ensure!(
                answer.status == 200,
                "the delete answered {}",
                answer.status
            );
            Ok(())
        })(),
    );

    // Step 2: clones at two mount paths, each with its own session and writes of its own.
    let mut clones: Vec<SandboxId> = Vec::new();
    for (at, n) in CLONED.iter().enumerate() {
        let path = if at % 2 == 0 { "/work" } else { "/srv/other" };
        let outcome = node.block_on(async {
            let id = create(&client, path, Some(&versions[n - 1])).await?;
            clones.push(id);
            mounted(&client, &id, path).await?;
            expect_session(&client, &id, path, *n).await?;
            let (code, own) = sh(
                &client,
                &id,
                &format!("echo own-{n} > {path}/own && sync && cat {path}/own"),
            )
            .await?;
            ensure!(
                code == 0 && own.trim() == format!("own-{n}"),
                "a clone cannot write its disk: {code} {own:?}"
            );
            Ok::<_, String>(())
        });
        step(&format!("a clone of version {n}"), outcome);
    }
    step("the source has nothing of its clones", {
        node.block_on(async {
            let (_, own) = sh(&client, &source, "ls /work/own 2>/dev/null | wc -l").await?;
            ensure!(own.trim() == "0", "the source reads a clone's file");
            Ok(())
        })
    });
    // A clone of a clone's version, and the filesystem of one clone checked with no repair.
    step(
        "a clone of a clone",
        (|| {
            let first = *clones.first().ok_or("no clone runs")?;
            let version = take(&node, &first)?;
            node.block_on(async {
                let id = create(&client, "/work", Some(&version)).await?;
                clones.push(id);
                mounted(&client, &id, "/work").await?;
                expect_session(&client, &id, "/work", CLONED[0]).await?;
                let (_, own) = sh(&client, &id, "cat /work/own").await?;
                ensure!(
                    own.trim() == format!("own-{}", CLONED[0]),
                    "a clone of a clone reads `{}`",
                    own.trim()
                );
                // A template without the tool leaves this check out.
                clean(&client, &id, "/work").await.map(|_| ())
            })
        })(),
    );

    // Step 3: a paused sandbox takes no version, and goes on after its resume.
    step(
        "a pause, a refused take and a resume",
        (|| {
            let before = node.block_on(log_end(&client, &source))?;
            let paused =
                node.block_on(pause(&client, &source, json!({"retention": "node_local"})))?;
            ensure!(paused == "paused", "the pause answers `{paused}`");
            let refused = call(&node, "POST", &source, "", Some(&json!({})))?;
            ensure!(
                refused.status == 409,
                "a take of a paused sandbox answered {} {}",
                refused.status,
                refused.body
            );
            let (listed, _) = list(&node, &source)?;
            ensure!(
                listed.len() == VERSIONS,
                "a paused sandbox lists {} versions",
                listed.len()
            );
            node.block_on(async {
            let resumed = client
                .resume_sandbox(&source, &model::<ResumeRequest>(json!({}))?)
                .await
                .ctx("resume")?;
            ensure!(
                state(&resumed) == "running",
                "the resume answers `{}`",
                state(&resumed)
            );
            tokio::time::sleep(Duration::from_millis(500)).await;
            let after = log_end(&client, &source).await?;
            ensure!(
                after > before,
                "the log stands at {after} half a second after the resume, {before} before the pause"
            );
            Ok(())
        })?;
            for n in 0..8 {
                take(&node, &source)
                    .map_err(|fault| format!("take {n} after the resume: {fault}"))?;
            }
            let (listed, _) = list(&node, &source)?;
            ensure!(
                listed.len() == VERSIONS + 8,
                "{} versions after 8 more",
                listed.len()
            );
            Ok(())
        })(),
    );

    // Step 4: what would lose the disk is refused, and the guest runs.
    step("a fork and a pause to the disk alone", {
        node.block_on(async {
            match client
                .fork_sandbox(&source, &model(json!({"count": 1}))?)
                .await
            {
                Err(error) => {
                    let text = error.to_string();
                    ensure!(text.contains("data"), "the fork was refused as: {text}");
                }
                Ok(_) => return Err("a fork left the data disk out".to_owned()),
            }
            match pause(
                &client,
                &source,
                json!({"retention": "node_local", "filesystem_only": true}),
            )
            .await
            {
                Err(_) => {}
                Ok(state) => return Err(format!("a pause to the disk alone answered `{state}`")),
            }
            let read = client.get_sandbox(&source).await.ctx("get")?;
            ensure!(
                state(&read) == "running",
                "the source answers `{}`",
                state(&read)
            );
            Ok(())
        })
    });

    // Step 5: new rules drop what they no longer hold.
    step(
        "rules that keep the last five",
        (|| {
            let answer = call(
                &node,
                "PUT",
                &source,
                "/rules",
                Some(&json!({"keep_last_count": 5})),
            )?;
            ensure!(
                answer.status == 200,
                "the rules answered {} {}",
                answer.status,
                answer.body
            );
            let mut count = 0;
            crate::node::until("the drop by the rules", Duration::from_secs(60), || {
                count = list(&node, &source).map_or(usize::MAX, |(listed, _)| listed.len());
                count == 5
            })
            .map_err(|fault| format!("{fault}: {count} versions stay"))?;
            let answer = call(&node, "PUT", &source, "/rules", Some(&json!({})))?;
            ensure!(
                answer.status == 200,
                "rules that name nothing answered {}",
                answer.status
            );
            Ok(())
        })(),
    );

    // Step 6: the control process is killed under a loop of takes. No version that was answered
    // is missing afterwards, and the next take works.
    for round in 0..KILLS {
        let stop = Arc::new(AtomicBool::new(false));
        let taker = {
            let stop = Arc::clone(&stop);
            let (api, id) = (node.api, source);
            std::thread::spawn(move || {
                let mut answered = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    let key = key();
                    let answer = crate::raw::call_within(
                        api,
                        "POST",
                        &format!("/v1/sandboxes/{id}/disk-versions"),
                        TENANT_TOKEN,
                        &[("Idempotency-Key", key.as_str())],
                        Some(&json!({})),
                        Duration::from_secs(30),
                    );
                    match answer {
                        Ok(answer) if answer.status == 201 => {
                            answered.extend(answer.body["id"].as_str().map(str::to_owned));
                        }
                        _ => std::thread::sleep(Duration::from_millis(50)),
                    }
                }
                answered
            })
        };
        // Another moment of the loop each round.
        std::thread::sleep(Duration::from_millis(300 + 170 * round as u64));
        let restarted = node.restart();
        std::thread::sleep(Duration::from_millis(500));
        stop.store(true, Ordering::Relaxed);
        let answered = taker.join().unwrap_or_default();
        step(
            &format!("kill {round} of the control process"),
            (|| {
                restarted?;
                let (listed, _) = list(&node, &source)?;
                let missing = answered.iter().filter(|id| !listed.contains(id)).count();
                ensure!(
                    missing == 0,
                    "{missing} of {} answered versions are missing",
                    answered.len()
                );
                take(&node, &source).map(|_| ())
            })(),
        );
    }
    step("a pause and a resume after the kills", {
        let client = node.client()?;
        node.block_on(crate::further::pause_resume(&client, &source, json!({})))
    });

    // Step 7: the source ends. Its store goes, no start finds its versions, the clones read on.
    step(
        "the end of the source",
        (|| {
            let client = node.client()?;
            let (listed, _) = list(&node, &source)?;
            let last = listed.last().cloned().ok_or("the source lists nothing")?;
            let data = (node.configuration.node.data_dirs().first().cloned())
                .ok_or("the node names no data directory")?;
            let store = data.join("deltas/versions").join(source.to_string());
            ensure!(store.is_dir(), "{} is no directory", store.display());
            node.block_on(async {
                client
                    .delete_sandbox(&source)
                    .await
                    .ctx("kill the source")?;
                Ok::<_, String>(())
            })?;
            crate::node::until(
                "the store of the source goes",
                Duration::from_secs(60),
                || !store.exists(),
            )?;
            node.block_on(async {
                match create(&client, "/work", Some(&last)).await {
                    Err(fault) => ensure!(
                        fault.contains("not_found") || fault.contains("404"),
                        "a start from a version of the ended source was refused as: {fault}"
                    ),
                    Ok(_) => return Err("a version of an ended sandbox started a disk".to_owned()),
                }
                for (at, (clone, n)) in clones.iter().zip(CLONED).enumerate() {
                    let path = if at % 2 == 0 { "/work" } else { "/srv/other" };
                    expect_session(&client, clone, path, n).await?;
                }
                Ok(())
            })
        })(),
    );
    if faults.is_empty() {
        Ok(())
    } else {
        Err(faults.join("; "))
    }
}

/// The disks of a sandbox after its older versions went, and versions that hold the root: on a
/// node of their own, whose disk no clone of the other scenario fills.
pub fn disk_versions_of_two_disks() -> Outcome {
    crate::real::needs_real("a version of two disks is cut under a real guest")?;
    let node = Node::standalone("node-a")?;
    let mut faults: Vec<String> = Vec::new();
    let mut step = |what: &str, outcome: Outcome| {
        if let Err(fault) = outcome {
            faults.push(format!("{what}: {fault}"));
        }
    };

    // Step 1: the rules and a delete leave one version of three, and the disk still moves to a
    // new writer: at a pause to memory, and at a take after its resume.
    step(
        "a pause and a take after the older versions went",
        (|| {
            let client = node.client()?;
            let id = node.block_on(async {
                let id = create(&client, "/work", None).await?;
                mounted(&client, &id, "/work").await?;
                Ok::<_, String>(id)
            })?;
            let mut taken = Vec::new();
            for n in 1..=3 {
                node.block_on(sh(&client, &id, &format!("echo {n} > /work/{n} && sync")))?;
                taken.push(take(&node, &id)?);
            }
            let first = taken.first().cloned().unwrap_or_default();
            let kept = call(
                &node,
                "PATCH",
                &id,
                &format!("/{first}"),
                Some(&json!({"keep": true})),
            )?;
            ensure!(kept.status == 200, "the mark answered {}", kept.body);
            node.block_on(async {
                let clone = create(&client, "/work", Some(&first)).await?;
                mounted(&client, &clone, "/work").await?;
                client.delete_sandbox(&clone).await.ctx("kill the clone")?;
                Ok::<_, String>(())
            })?;
            let rules = json!({"keep_last_count": 1});
            let ruled = call(&node, "PUT", &id, "/rules", Some(&rules))?;
            ensure!(ruled.status == 200, "the rules answered {}", ruled.body);
            let gone = call(&node, "DELETE", &id, &format!("/{first}"), None)?;
            ensure!(gone.status == 200, "the delete answered {}", gone.body);
            // Calls that are refused for the disk's sake leave the guest and its disk as they are.
            node.block_on(async {
                let alone = json!({"retention": "node_local", "filesystem_only": true});
                ensure!(
                    pause(&client, &id, alone).await.is_err(),
                    "a pause to the disk alone was answered"
                );
                let fork = client.fork_sandbox(&id, &model(json!({"count": 1}))?).await;
                ensure!(fork.is_err(), "a fork left the data disk out");
                Ok::<_, String>(())
            })?;
            node.block_on(crate::further::pause_resume(
                &client,
                &id,
                json!({"retention": "node_local"}),
            ))
            .map_err(|fault| format!("{fault}; {}", names_of(&node, &id)))?;
            take(&node, &id).map_err(|fault| format!("{fault}; {}", names_of(&node, &id)))?;
            node.block_on(async {
                let (_, out) = sh(&client, &id, "cat /work/1 /work/2 /work/3").await?;
                ensure!(
                    out.split_whitespace().eq(["1", "2", "3"]),
                    "the disk reads {out:?}"
                );
                client.delete_sandbox(&id).await.ctx("kill it")
            })
            .map(|_| ())
        })(),
    );

    // Step 2: takes with nothing written between them, then a pause: no queue of the disk serves a
    // request between two moves of it.
    step(
        "takes and a pause of an idle disk",
        (|| {
            let client = node.client()?;
            let id = node.block_on(async {
                let id = create(&client, "/work", None).await?;
                mounted(&client, &id, "/work").await?;
                sh(&client, &id, "echo idle > /work/f && sync").await?;
                Ok::<_, String>(id)
            })?;
            for n in 1..=4 {
                take(&node, &id).map_err(|fault| format!("take {n}: {fault}"))?;
            }
            node.block_on(crate::further::pause_resume(
                &client,
                &id,
                json!({"retention": "node_local"}),
            ))
            .map_err(|fault| format!("{fault}; {}", names_of(&node, &id)))?;
            take(&node, &id).map_err(|fault| format!("after the resume: {fault}"))?;
            node.block_on(async {
                let (_, out) = sh(&client, &id, "cat /work/f").await?;
                ensure!(out.trim() == "idle", "the disk reads {out:?}");
                client.delete_sandbox(&id).await.ctx("kill it")
            })
            .map(|_| ())
        })(),
    );

    // Step 3: the root and the data disk in one version, written in that order. A clone reads
    // the data disk's number as the root's, or one less: never more.
    step(
        "the root and the data disk at one instant",
        (|| {
            let client = node.client()?;
            let both = node.block_on(async {
                let id = create_root(&client, Some("/work"), true, None).await?;
                mounted(&client, &id, "/work").await?;
                ensure!(
                    !root_is_volatile(&client, &id).await?,
                    "the root of a guest that keeps versions of it is mounted volatile"
                );
                let (code, out) = sh(
                    &client,
                    &id,
                    "printf %s 00000000 > /var/lib/counter && printf %s 00000000 > /work/counter \
                     && printf '#!/bin/sh\necho first\n' > /usr/local/bin/marker \
                     && chmod +x /usr/local/bin/marker && sync",
                )
                .await?;
                ensure!(code == 0, "the guest did not prepare its counters: {out}");
                Ok::<_, String>(id)
            })?;
            let mut taken: Vec<String> = Vec::new();
            for n in 1..=BOTH_VERSIONS {
                node.block_on(write_both(&client, &both, n))?;
                if n == 3 {
                    node.block_on(sh(
                        &client,
                        &both,
                        "printf '#!/bin/sh\necho second\n' > /usr/local/bin/marker && sync",
                    ))?;
                }
                taken.push(
                    take_root(&node, &both).map_err(|fault| format!("version {n}: {fault}"))?,
                );
            }
            node.block_on(async {
                for (at, version) in taken.iter().enumerate() {
                    let n = at as u64 + 1;
                    let clone = create_root(&client, Some("/work"), false, Some(version)).await?;
                    mounted(&client, &clone, "/work").await?;
                    let (root, data) = counters(&client, &clone).await?;
                    ensure!(
                        root == n && (data == n || data + 1 == n),
                        "version {n} reads root {root} and data {data}"
                    );
                    // The program that was replaced before version 3 is in it and the later ones.
                    let (_, out) = sh(&client, &clone, "marker 2>&1").await?;
                    let expected = if n >= 3 { "second" } else { "first" };
                    ensure!(
                        out.trim() == expected,
                        "version {n} runs a marker that says {out:?}"
                    );
                    // A clone that asked for no versions of its root has a volatile root, and a
                    // take of the root is a conflict there.
                    ensure!(
                        root_is_volatile(&client, &clone).await?,
                        "the root of a clone that keeps no versions is not volatile"
                    );
                    let answer = call(&node, "POST", &clone, "", Some(&json!({"root": true})))?;
                    ensure!(
                        answer.status == 409,
                        "a take of the root on such a clone answered {} {}",
                        answer.status,
                        answer.body
                    );
                    client.delete_sandbox(&clone).await.ctx("kill a clone")?;
                }
                client.delete_sandbox(&both).await.ctx("kill the source")?;
                Ok(())
            })
        })(),
    );

    // Step 4: a chain has room for 31 files below its writer. Each disk stands on the folds of
    // its versions while its guest runs, so takes go on past that.
    step(
        "more versions of both disks than a chain has files",
        (|| {
            let client = node.client()?;
            let source = node.block_on(async {
                let id = create_root(&client, Some("/work"), true, None).await?;
                mounted(&client, &id, "/work").await?;
                Ok::<_, String>(id)
            })?;
            let mut last = String::new();
            for n in 1..=MANY_VERSIONS {
                node.block_on(write_both(&client, &source, n))?;
                let until = Instant::now() + Duration::from_secs(30);
                last = loop {
                    match take_root(&node, &source) {
                        Ok(version) => break version,
                        // The folds may be behind for a moment: the same take works later.
                        Err(fault) if fault.contains("folded") && Instant::now() < until => {
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        Err(fault) => return Err(format!("version {n}: {fault}")),
                    }
                };
            }
            node.block_on(async {
                let clone = create_root(&client, Some("/work"), false, Some(&last)).await?;
                mounted(&client, &clone, "/work").await?;
                let (root, data) = counters(&client, &clone).await?;
                let n = MANY_VERSIONS;
                ensure!(
                    root == n && (data == n || data + 1 == n),
                    "version {n} reads root {root} and data {data}"
                );
                client.delete_sandbox(&clone).await.ctx("kill the clone")?;
                client
                    .delete_sandbox(&source)
                    .await
                    .ctx("kill the source")?;
                Ok(())
            })
        })(),
    );

    // Step 5: a root that keeps versions with no data disk, and what such a version is not.
    step(
        "a root that keeps versions alone",
        (|| {
            let client = node.client()?;
            let alone = node.block_on(create_root(&client, None, true, None))?;
            node.block_on(async {
                let (code, out) = sh(
                    &client,
                    &alone,
                    "printf %s alone > /var/lib/counter && sync",
                )
                .await?;
                ensure!(code == 0, "the guest did not write its root: {out}");
                Ok::<_, String>(())
            })?;
            let version = take_root(&node, &alone)?;
            // A pause to memory on the node, and the versions stay.
            node.block_on(crate::further::pause_resume(
                &client,
                &alone,
                json!({"retention": "node_local"}),
            ))?;
            let (listed, _) = list(&node, &alone)?;
            ensure!(
                listed == vec![version.clone()],
                "the list after the pause is {listed:?}"
            );
            // A clone of a clone: each has the files of the version it began as.
            node.block_on(async {
                let child = create_root(&client, None, true, Some(&version)).await?;
                let (_, out) = sh(&client, &child, "cat /var/lib/counter").await?;
                ensure!(out.trim() == "alone", "the clone's root reads {out:?}");
                sh(
                    &client,
                    &child,
                    "printf %s child > /var/lib/counter && sync",
                )
                .await?;
                let of_child = take_root(&node, &child)?;
                let grandchild = create_root(&client, None, false, Some(&of_child)).await?;
                let (_, out) = sh(&client, &grandchild, "cat /var/lib/counter").await?;
                ensure!(out.trim() == "child", "the clone of a clone reads {out:?}");
                client.delete_sandbox(&grandchild).await.ctx("kill it")?;
                client.delete_sandbox(&child).await.ctx("kill it")?;
                Ok::<_, String>(())
            })?;
            // A take without the root on a sandbox that keeps versions of its root alone holds
            // the root all the same: there is nothing else to hold.
            let plain = take(&node, &alone)?;
            ensure!(plain != version, "a second take answered the first version");
            // A root that begins as a version of a data disk alone starts nothing.
            node.block_on(async {
                let data = create(&client, "/work", None).await?;
                mounted(&client, &data, "/work").await?;
                let of_data = take(&node, &data)?;
                match create_root(&client, None, true, Some(&of_data)).await {
                    Err(fault) => ensure!(
                        fault.contains("400") || fault.contains("invalid"),
                        "a root from a version of a data disk was refused as: {fault}"
                    ),
                    Ok(_) => return Err("a root began as a version with no root".to_owned()),
                }
                client.delete_sandbox(&data).await.ctx("kill it")?;
                client.delete_sandbox(&alone).await.ctx("kill it")?;
                Ok(())
            })
        })(),
    );

    if faults.is_empty() {
        Ok(())
    } else {
        Err(faults.join("; "))
    }
}
