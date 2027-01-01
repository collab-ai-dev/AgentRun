//! r1.guest.gives-back, r1.guest.reclaims-files and r1.guest.reclaim-restarts: the memory that a
//! guest frees, and the file pages it no longer reads, leave the host. They judge what the host
//! holds and what the guest's page cache holds, never a setting.

use std::time::{Duration, Instant};

use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::ensure;
use crate::further::{pause_resume, scratch_mount_declaration, sh, vmm_of};
use crate::node::{Node, TEMPLATE};
use crate::runner::{Outcome, Scenario};
use crate::steps::{Ctx, id_of, model, state};

const MIB: u64 = 1 << 20;
/// The memory each pattern writes in the guest.
const FILL_MIB: u64 = 384;
/// When the host's side is read after the guest freed its files, in seconds.
const READINGS: [u64; 5] = [3, 10, 20, 35, 50];

pub fn catalog() -> Vec<Scenario> {
    vec![
        Scenario::run(
            "r1.guest.gives-back",
            "R1",
            "Memory a guest frees comes back to the host, in runs and in pieces of 32 KiB, booted and restored",
            gives_back,
        )
        .within(Duration::from_secs(600)),
        Scenario::run(
            "r1.guest.reclaims-files",
            "R1",
            "Cold file pages leave the guest, also one whose memory grows, and again after its pacer stopped the reclaim",
            reclaims_files,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "r1.guest.reclaim-restarts",
            "R1",
            "A reclaim stopped in the middle of a pass takes file pages again once it starts",
            reclaim_restarts,
        )
        .within(Duration::from_secs(600)),
    ]
}

/// What the guest frees, and how much of it the host must have back.
struct Pattern {
    what: &'static str,
    file_kib: u64,
    /// One file of this many stays.
    keep_one_of: u64,
    /// The share of what was freed that comes back, in percent.
    back: u64,
}

const PATTERNS: [Pattern; 2] = [
    // A huge page that stays whole for its last part keeps these.
    Pattern {
        what: "runs of 960 KiB",
        file_kib: 64,
        keep_one_of: 16,
        back: 75,
    },
    // A block of reports above 32 KiB keeps these. A piece that starts between two blocks of
    // 16 KiB gives back only half.
    Pattern {
        what: "pieces of 32 KiB",
        file_kib: 32,
        keep_one_of: 2,
        back: 40,
    },
];

/// The VMM's anonymous memory, and the part of it in huge pages, in bytes.
fn anonymous(node: &Node, id: &SandboxId) -> Result<(u64, u64), String> {
    let pid = vmm_of(node, id)?.pid;
    let path = format!("/proc/{pid}/smaps_rollup");
    let text = std::fs::read_to_string(&path).ctx("the VMM's smaps_rollup")?;
    let kib = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| rest.trim().trim_end_matches(" kB").parse::<u64>().ok())
            .ok_or_else(|| format!("{path} names no {name}"))
    };
    Ok((kib("Anonymous:")? << 10, kib("AnonHugePages:")? << 10))
}

/// Runs `script` in the guest, which must end well: what it printed.
async fn run(client: &Client, id: &SandboxId, script: &str) -> Result<String, String> {
    let (code, out) = sh(client, id, script).await?;
    ensure!(code == 0, "`{script}` exits {code}: {out}");
    Ok(out.trim().to_owned())
}

async fn secs(secs: u64) {
    tokio::time::sleep(Duration::from_secs(secs)).await;
}

async fn create(
    client: &Client,
    class: &str,
    vcpus: u32,
    mem_mib: u64,
    grows_to: Option<u64>,
    mounts: Value,
) -> Result<SandboxId, String> {
    let mut source = json!({
        "kind": "boot", "template": TEMPLATE, "vcpus": vcpus, "mem_mib": mem_mib,
    });
    if let Some(max_mib) = grows_to {
        source["mem_resize"] = json!({"mode": "grow", "max_mib": max_mib});
    }
    let created = client
        .create_sandbox(&model(
            json!({"source": source, "class": class, "mounts": mounts}),
        )?)
        .await
        .ctx("create a guest")?;
    ensure!(
        state(&created) == "running",
        "the guest answers `{}`",
        state(&created)
    );
    id_of(&created)
}

/// Fills a tmpfs with files of one size, deletes all but one of every so many, and reads what the
/// VMM holds before, full, and after. `judged` false only does it.
async fn free_pattern(
    node: &Node,
    client: &Client,
    id: &SandboxId,
    when: &str,
    pattern: &Pattern,
    judged: bool,
) -> Outcome {
    let (rest, _) = anonymous(node, id)?;
    run(
        client,
        id,
        &format!(
            "mkdir -p /mnt/fill && mount -t tmpfs -o size={FILL_MIB}m,nr_inodes=0 fill /mnt/fill && \
             cd /mnt/fill && head -c {} /dev/urandom | split -b {}k -a 4 - f; ls | wc -l",
            FILL_MIB * MIB,
            pattern.file_kib
        ),
    )
    .await?;
    let (peak, huge) = anonymous(node, id)?;
    run(
        client,
        id,
        &format!(
            "cd /mnt/fill && ls | awk 'NR % {}' | xargs rm -f",
            pattern.keep_one_of
        ),
    )
    .await?;
    let freed = FILL_MIB * MIB / pattern.keep_one_of * (pattern.keep_one_of - 1);
    let mut line = format!(
        "{when}, {}: {} MiB at rest, {} full ({} huge), {} freed; after",
        pattern.what,
        rest / MIB,
        peak / MIB,
        huge / MIB,
        freed / MIB
    );
    let since = Instant::now();
    let mut last = peak;
    for at in READINGS {
        tokio::time::sleep(Duration::from_secs(at).saturating_sub(since.elapsed())).await;
        let (now, huge) = anonymous(node, id)?;
        line.push_str(&format!(" {at} s {} ({} huge)", now / MIB, huge / MIB));
        last = now;
    }
    eprintln!("{line}");
    run(client, id, "umount /mnt/fill").await?;
    // The next pattern starts from a guest at rest.
    secs(12).await;
    let back = peak.saturating_sub(last);
    ensure!(
        !judged || back * 100 >= freed * pattern.back,
        "of {} MiB freed in {} the host has {} back, below {} %: {line}",
        freed / MIB,
        pattern.what,
        back / MIB,
        pattern.back
    );
    Ok(())
}

/// A process takes 256 MiB, touches each page and exits: within 30 s the VMM is back near where
/// it was.
async fn free_process(node: &Node, client: &Client, id: &SandboxId, when: &str) -> Outcome {
    let (rest, _) = anonymous(node, id)?;
    let took = "dd if=/dev/zero of=/dev/null bs=256M count=1 2>/dev/null";
    run(client, id, took).await?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let (now, _) = anonymous(node, id)?;
        if now <= rest + 64 * MIB {
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "{when}: 30 s after a process of 256 MiB ended the VMM holds {} MiB, {} before it",
            now / MIB,
            rest / MIB
        );
        secs(1).await;
    }
}

fn gives_back() -> Outcome {
    crate::real::needs_real("a simulated guest holds no memory")?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let host = |path: &str| {
        std::fs::read_to_string(path).map_or_else(|e| e.to_string(), |t| t.trim().to_owned())
    };
    node.block_on(async {
        let id = create(&client, "latency_sensitive", 2, 2_048, None, json!([])).await?;
        secs(15).await;
        // Without `always` the run says little about huge pages, and below 1,048,576 mappings the
        // guest reports coarser blocks and the pieces fail.
        eprintln!(
            "guest kernel {}; host huge pages {}, vm.max_map_count {}",
            run(&client, &id, "uname -r").await?,
            host("/sys/kernel/mm/transparent_hugepage/enabled"),
            host("/proc/sys/vm/max_map_count"),
        );
        for pattern in &PATTERNS {
            free_pattern(&node, &client, &id, "booted", pattern, true).await?;
        }
        free_process(&node, &client, &id, "booted").await?;
        pause_resume(&client, &id, json!({})).await?;
        // What a restored guest takes first replaces pages of its image: only what it gives back
        // and takes again is memory that the VMM mapped anew.
        free_pattern(
            &node,
            &client,
            &id,
            "first after the resume",
            &PATTERNS[0],
            false,
        )
        .await?;
        for pattern in &PATTERNS {
            free_pattern(&node, &client, &id, "restored", pattern, true).await?;
        }
        free_process(&node, &client, &id, "restored").await?;
        client.delete_sandbox(&id).await.ctx("kill the guest")?;
        Ok(())
    })
}

/// The guest's file pages, in bytes.
async fn file_pages(client: &Client, id: &SandboxId) -> Result<u64, String> {
    let script = "awk '/^(Active|Inactive)\\(file\\):/ {kib += $2} END {print kib}' /proc/meminfo";
    let kib = run(client, id, script).await?;
    kib.parse::<u64>()
        .map(|kib| kib << 10)
        .map_err(|e| format!("the guest's file pages {kib:?}: {e}"))
}

/// Waits until the guest's file pages are at most `wanted`.
async fn until_file_pages(
    client: &Client,
    id: &SandboxId,
    wanted: u64,
    within: Duration,
    what: &str,
) -> Outcome {
    let since = Instant::now();
    loop {
        let now = file_pages(client, id).await?;
        if now <= wanted {
            eprintln!("{what}: {} MiB after {:?}", now / MIB, since.elapsed());
            return Ok(());
        }
        ensure!(
            since.elapsed() < within,
            "{what}: {} MiB of file pages after {within:?}, not {}",
            now / MIB,
            wanted / MIB
        );
        secs(5).await;
    }
}

const MODULE: &str = "/sys/module/damon_reclaim/parameters";
const CONTEXT: &str = "/sys/kernel/mm/damon/admin/kdamonds/0/state";

/// Whether the guest's reclaim runs: the kernel's module or the agent's context.
pub(crate) async fn reclaims(client: &Client, id: &SandboxId) -> Result<bool, String> {
    let script = format!("cat {MODULE}/enabled {CONTEXT} 2>/dev/null; true");
    let found = run(client, id, &script).await?;
    Ok(found.lines().any(|line| line == "Y" || line == "on"))
}

/// Writes 32 MiB of file pages, twice what a reclaim starts at, and waits for the guest's reclaim
/// to run: its pacer looks every 30 s.
pub(crate) async fn starts_reclaim(client: &Client, id: &SandboxId, what: &str) -> Outcome {
    write_file(client, id, "/var/tmp/grown", 32).await?;
    let since = Instant::now();
    while !reclaims(client, id).await? {
        ensure!(
            since.elapsed() < Duration::from_secs(75),
            "{what}: 32 MiB of new file pages have not started the guest's reclaim after {:?}",
            since.elapsed()
        );
        secs(1).await;
    }
    Ok(())
}

/// Where a guest has room for files that a template's own root may not hold: its scratch disk.
const LARGE: &str = "/scratch";

/// Writes a file of `mib` MiB at `path`, on the disk when it answers.
async fn write_file(client: &Client, id: &SandboxId, path: &str, mib: u64) -> Outcome {
    let script = format!(
        "exec 2>&1; mkdir -p /var/tmp && head -c {} /dev/urandom > {path} && sync",
        mib * MIB
    );
    run(client, id, &script).await.map(drop)
}

fn reclaims_files() -> Outcome {
    const FILE_MIB: u64 = 384;
    crate::real::needs_real("a simulated guest runs no kernel")?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    node.block_on(async {
        let disk = || json!([scratch_mount_declaration()]);
        // Both of its files count as its memory where the node's state lies on a RAM disk: a loop
        // device charges what it writes to the VM that asked for it.
        let fixed = create(&client, "best_effort", 1, 2_048, None, disk()).await?;
        let grows = create(&client, "best_effort", 1, 1_024, Some(1_280), disk()).await?;
        let half_gone = async |id: &SandboxId, name: &str, within: u64, what: &str| {
            let before = file_pages(&client, id).await?;
            write_file(&client, id, &format!("{LARGE}/{name}"), FILE_MIB).await?;
            let wanted = before + FILE_MIB * MIB / 2;
            until_file_pages(&client, id, wanted, Duration::from_secs(within), what).await
        };
        let (one, other) = tokio::join!(
            half_gone(&fixed, "cold", 120, "the guest of fixed memory"),
            half_gone(&grows, "cold", 120, "the guest whose memory grows"),
        );
        one.and(other)?;
        client
            .delete_sandbox(&grows)
            .await
            .ctx("kill the growing guest")?;

        // Each question makes the guest read a shell's pages again: asked every few seconds, it
        // never looks quiet to its pacer.
        let since = Instant::now();
        while reclaims(&client, &fixed).await? {
            ensure!(
                since.elapsed() < Duration::from_secs(240),
                "the pacer has not stopped the reclaim after {:?}",
                since.elapsed()
            );
            secs(45).await;
        }
        eprintln!("the pacer stopped the reclaim within {:?}", since.elapsed());
        run(&client, &fixed, &format!("rm -f {LARGE}/cold")).await?;
        half_gone(&fixed, "again", 180, "after the pacer's stop").await?;
        client
            .delete_sandbox(&fixed)
            .await
            .ctx("kill the fixed guest")?;
        Ok(())
    })
}

fn reclaim_restarts() -> Outcome {
    crate::real::needs_real("a simulated guest runs no kernel")?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    node.block_on(async {
        let disk = json!([scratch_mount_declaration()]);
        let id = create(&client, "best_effort", 1, 2_048, None, disk).await?;
        let mut left = 0;
        for attempt in 1..=3 {
            // The pacer has seen the module run once.
            secs(35).await;
            // More than one second of the quota, so the pass ends at the quota's place.
            let stopped = run(
                &client,
                &id,
                &format!(
                    "count={MODULE}/bytes_reclaimed_regions; before=$(cat $count); \
                     head -c {} /dev/urandom > {LARGE}/pass{attempt} || exit 1; i=0; \
                     while [ $i -lt 900 ]; do \
                       if [ \"$(cat $count)\" != \"$before\" ]; then echo N > {MODULE}/enabled; echo caught; exit 0; fi; \
                       sleep 0.1; i=$((i + 1)); \
                     done; echo missed",
                    768 * MIB
                ),
            )
            .await?;
            left = file_pages(&client, &id).await?;
            eprintln!("pass {attempt}: {stopped}, {} MiB of file pages left", left / MIB);
            if stopped == "caught" && left > 256 * MIB {
                break;
            }
            ensure!(attempt < 3, "the pass could not be caught");
            let again = format!("echo Y > {MODULE}/enabled; rm -f {LARGE}/pass{attempt}");
            run(&client, &id, &again).await?;
        }
        // The pacer's next look finds the module stopped, and what comes above its floor starts a
        // reclaim.
        secs(35).await;
        write_file(&client, &id, &format!("{LARGE}/more"), 64).await?;
        let since = Instant::now();
        while !reclaims(&client, &id).await? {
            ensure!(
                since.elapsed() < Duration::from_secs(90),
                "no reclaim runs {:?} after the file pages grew",
                since.elapsed()
            );
            secs(3).await;
        }
        let within = Duration::from_secs(120);
        until_file_pages(&client, &id, left / 2, within, "after the stopped pass").await?;
        client.delete_sandbox(&id).await.ctx("kill the guest")?;
        Ok(())
    })
}
