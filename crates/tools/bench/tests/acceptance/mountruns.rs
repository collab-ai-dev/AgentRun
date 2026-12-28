//! r2.live-mounts.*: what becomes of a guest's writes to a volume on the ways a sandbox goes on
//! elsewhere or later. A page that a program stored through a mapping, which makes no call the
//! server could hear of, is in the store when the pause or the move is done; the mount server is
//! killed under two guests that write; two restores of a startup checkpoint share a volume; a
//! sandbox that nobody uses leaves its volume with its pause.

use std::path::Path;
use std::time::{Duration, Instant};

use agentrun_mount_server::fake_s3::FakeS3;
use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::{pause, sh};
use crate::livemounts::{
    ACCESS_KEY, BUCKET, MountServer, UPLOAD_BOUND, create, create_request, credentials,
    mount_lines, provider_mount, until_nfs, until_stored,
};
use crate::node::{Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{Ctx, model, state, until_running, until_state};

const PAGE: usize = 4096;
/// The byte a mapping's program stores in each page.
const MARK: u8 = 0x5a;

/// Stores one byte in each page of a file through a shared mapping and keeps the mapping and the
/// descriptor: the kernel writes such a file when its last descriptor closes, which would hide a
/// loss. With `sync` it has the system write everything before it says that it is done.
const MAPPER: &str = r#"
import mmap, os, sys, time
path, size, sync = sys.argv[1], int(sys.argv[2]), sys.argv[3] == "sync"
fd = os.open(path, os.O_RDWR | os.O_CREAT)
os.ftruncate(fd, size)
pages = mmap.mmap(fd, size, mmap.MAP_SHARED)
for at in range(0, size, 4096):
    pages[at] = 0x5a
if sync:
    os.sync()
open("/tmp/stored", "w").close()
while True:
    time.sleep(60)
"#;

/// Has the kernel keep dirty pages for as long as it can.
const KEEP_DIRTY: &str = "echo 90 > /proc/sys/vm/dirty_ratio && echo 80 > /proc/sys/vm/dirty_background_ratio \
    && echo 360000 > /proc/sys/vm/dirty_expire_centisecs && echo 0 > /proc/sys/vm/dirty_writeback_centisecs";

fn needs_a_guest() -> Outcome {
    crate::real::needs_real(
        "a live mount is an NFS mount a real guest makes from the node's mount server",
    )?;
    crate::real::refused_on(
        &[crate::real::Backend::CloudHypervisor],
        "the live mount's guest transport is Firecracker's",
    )
}

/// Writes `text` to the guest's file `path`.
pub(crate) async fn put(client: &Client, id: &SandboxId, path: &str, text: &str) -> Outcome {
    let (code, _) = sh(
        client,
        id,
        &format!("cat > {path} <<'END-OF-FILE'\n{text}\nEND-OF-FILE"),
    )
    .await?;
    ensure!(code == 0, "writing {path} in the guest answered {code}");
    Ok(())
}

/// Starts [`MAPPER`] over `size` bytes of `path` and waits until every page is stored; answers
/// the KiB of the guest's memory that no disk and no server holds yet.
async fn map(
    client: &Client,
    id: &SandboxId,
    path: &str,
    size: usize,
    sync: bool,
) -> Result<u64, String> {
    let mode = if sync { "sync" } else { "keep" };
    put(client, id, "/tmp/mapper.py", MAPPER).await?;
    let start = format!(
        "rm -f /tmp/stored; nohup python3 /tmp/mapper.py {path} {size} {mode} > /tmp/mapper.log 2>&1 < /dev/null & echo $! > /tmp/mapper.pid; \
         i=0; while [ ! -e /tmp/stored ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done; \
         [ -e /tmp/stored ] || cat /tmp/mapper.log; grep -E '^(Dirty|Writeback|NFS_Unstable):' /proc/meminfo"
    );
    let (code, said) = sh(client, id, &start).await?;
    ensure!(code == 0, "the mapping's program answered {code}: {said}");
    ensure!(said.starts_with("Dirty:"), "the mapping's program: {said}");
    let of = |name: &str| {
        let line = said.lines().find(|line| line.starts_with(name));
        line.and_then(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok())
            .unwrap_or(0)
    };
    println!(
        "{path}: {}",
        said.split_whitespace().collect::<Vec<_>>().join(" ")
    );
    Ok(of("Dirty:") + of("Writeback:") + of("NFS_Unstable:"))
}

/// Whether the store holds each of the `size` bytes that [`MAPPER`] stored.
fn holds_all(store: &FakeS3, key: &str, size: usize) -> Outcome {
    let bytes = store
        .get(key)
        .ok_or_else(|| format!("the store has no {key}; its keys: {:?}", store.keys()))?;
    ensure!(
        bytes.len() == size,
        "{key} has {} of {size} bytes",
        bytes.len()
    );
    let lost = bytes.chunks(PAGE).filter(|page| page[0] != MARK).count();
    ensure!(lost == 0, "{lost} pages of {key} were lost");
    Ok(())
}

/// Reads a file of a mount from its start in pieces of 64 KiB under each read-ahead window that it
/// is told, three times and with nothing of it cached in the guest. For each it says the times,
/// the calls of a read and the mean time of a call.
const READ_AHEAD: &str = r#"
import os, sys, time
at, name, windows = sys.argv[1], sys.argv[2], sys.argv[3:]
device = [l.split()[2] for l in open("/proc/self/mountinfo") if l.split()[4] == at][-1]
knob = f"/sys/class/bdi/{device}/read_ahead_kb"
def reads():
    mine = False
    for line in open("/proc/self/mountstats"):
        if line.startswith("device "):
            mine = f" {at} " in line
        elif mine and line.strip().startswith("READ:"):
            fields = line.split()
            return int(fields[1]), int(fields[7])
    return 0, 0
own = open(knob).read().strip()
for window in [own] + windows:
    with open(knob, "w") as f:
        f.write(window)
    before, times = reads(), []
    for _ in range(3):
        with open("/proc/sys/vm/drop_caches", "w") as f:
            f.write("3")
        begun = time.monotonic()
        with open(f"{at}/{name}", "rb", buffering=0) as f:
            while f.read(65536):
                pass
        times.append(round((time.monotonic() - begun) * 1000))
    after = reads()
    calls = after[0] - before[0]
    mean = (after[1] - before[1]) / max(calls, 1)
    print(f"{window} KiB: {sorted(times)} ms, {calls // 3} calls of {mean:.2f} ms")
with open(knob, "w") as f:
    f.write(own)
"#;

async fn resume(client: &Client, id: &SandboxId) -> Outcome {
    let resumed = client
        .resume_sandbox(id, &model(json!({}))?)
        .await
        .ctx("resume")?;
    ensure!(
        state(&resumed) == "running",
        "the resume answers `{}`",
        state(&resumed)
    );
    Ok(())
}

/// A sandbox of 1 vCPU and `mem_mib` whose live mounts its captures keep, with 30 s to write back.
fn kept_request(mounts: Vec<Value>, mem_mib: u64) -> Value {
    let mut request = create_request(mounts, "remount_on_resume");
    request["source"]["vcpus"] = json!(1);
    request["source"]["mem_mib"] = json!(mem_mib);
    request["live_fs"]["hold_budget_ms"] = json!(30_000);
    request
}

/// A standalone node over `store`, whose mounts the test tenant's credential opens; `lines` are
/// added to its file.
fn node(store: &FakeS3, creds: &Path, lines: &str) -> Result<Node, String> {
    credentials(creds, crate::node::TENANT, store)?;
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = format!("{}{lines}", mount_lines(creds, store)?);
    let mut node = Node::new(setup)?;
    node.start()?;
    Ok(node)
}

pub fn mapped_pages() -> Outcome {
    needs_a_guest()?;
    let store = FakeS3::start(BUCKET, ACCESS_KEY);
    let dir = crate::node::short_dir("lm")?;
    let node = node(&store, &dir.path().join("credentials"), "")?;
    let server = MountServer::of(&node);
    let client = node.client()?;
    node.block_on(async {
        let mounts = vec![provider_mount("work", "/mnt/work", "exclusive", None)];
        let id = create(&client, kept_request(mounts, 1_024)).await?;
        until_nfs(&client, &id, "/mnt/work").await?;
        // A program that opens its file anew at each write meets no error over the pauses.
        sh(&client, &id, &writer("/mnt/work/loop.log", 100_000)).await?;
        // Without its `sync` nothing but the pause itself writes the page; with it the store has
        // the page before; the large file is more than a write-back in passing would carry.
        for (name, size, sync) in [
            ("page", PAGE, false),
            ("synced", PAGE, true),
            ("large", 128 << 20, false),
        ] {
            let key = format!("runs/work/{name}.bin");
            if name == "large" {
                let (code, _) = sh(&client, &id, KEEP_DIRTY).await?;
                ensure!(code == 0, "the guest's kernel takes no dirty limit: {code}");
            }
            let dirty = map(&client, &id, &format!("/mnt/work/{name}.bin"), size, sync).await?;
            if sync {
                crate::node::until("the synced page reaches the store", UPLOAD_BOUND, || {
                    holds_all(&store, &key, size).is_ok()
                })?;
            }
            if name == "large" {
                let wanted = size as u64 / 1024 * 9 / 10;
                ensure!(dirty >= wanted, "only {dirty} KiB were left to write");
            }
            let asked = Instant::now();
            let paused = pause(&client, &id, json!({})).await?;
            ensure!(paused == "paused", "{name}: the pause answers `{paused}`");
            println!("{name}: {dirty} KiB to write, paused in {:?}", asked.elapsed());
            holds_all(&store, &key, size)?;
            ensure!(server.sessions() == 0, "{} sessions while paused", server.sessions());
            resume(&client, &id).await?;
            until_nfs(&client, &id, "/mnt/work").await?;
            let (_, marks) = sh(
                &client,
                &id,
                &format!("tr -d '\\000' < /mnt/work/{name}.bin | wc -c; kill $(cat /tmp/mapper.pid) && echo runs; true"),
            )
            .await?;
            let wanted = format!("{}\nruns\n", size / PAGE);
            ensure!(marks == wanted, "{name}: the resumed guest reads {marks:?}");
            let at = written(&client, &id).await?;
            tokio::time::sleep(Duration::from_secs(1)).await;
            let on = written(&client, &id).await?;
            ensure!(on > at, "{name}: the writer stands at {at} after the resume");
        }
        sh(&client, &id, "kill $(cat /tmp/writer.pid); sync").await?;
        put(&client, &id, "/tmp/ahead.py", READ_AHEAD).await?;
        let ahead = "python3 /tmp/ahead.py /mnt/work large.bin 128 512 1024 4096 2>&1";
        let (_, said) = sh(&client, &id, ahead).await?;
        println!("read-ahead, the mount's own window first:\n{said}");
        let at = written(&client, &id).await?;
        client.delete_sandbox(&id).await.ctx("the kill")?;
        server.until_sessions(0, Duration::from_secs(15))?;
        let log = store.get("runs/work/loop.log").unwrap_or_default();
        let log = String::from_utf8_lossy(&log).into_owned();
        let gone = log.lines().enumerate().find(|(at, line)| *line != at.to_string());
        ensure!(gone.is_none(), "the writer's file is not what it wrote at {gone:?}");
        ensure!(log.lines().count() >= at, "{} of {at} lines are stored", log.lines().count());
        for (name, size) in [("page", PAGE), ("synced", PAGE), ("large", 128 << 20)] {
            holds_all(&store, &format!("runs/work/{name}.bin"), size)?;
        }
        Ok(())
    })
}

/// Appends its number to `path` ten times a second, `lines` times, opening the file anew for each,
/// and says how far it is. It ends at the first write that fails.
fn writer(path: &str, lines: usize) -> String {
    format!(
        "nohup sh -c 'i=0; while [ $i -lt {lines} ]; do echo $i >> {path} || {{ echo $i > /tmp/failed; exit 1; }}; \
         i=$((i+1)); echo $i > /tmp/at; sleep 0.1; done; echo done > /tmp/done' > /tmp/writer.log 2>&1 < /dev/null & echo $! > /tmp/writer.pid"
    )
}

/// How many lines the writer of `id` was told are written.
async fn written(client: &Client, id: &SandboxId) -> Result<usize, String> {
    let (_, said) = sh(
        client,
        id,
        "cat /tmp/failed 2>/dev/null && echo failed; cat /tmp/at",
    )
    .await?;
    ensure!(!said.contains("failed"), "a write failed: {said}");
    said.trim()
        .parse()
        .map_err(|_| format!("the writer is at {said:?}"))
}

fn descriptors(pid: u32) -> usize {
    std::fs::read_dir(format!("/proc/{pid}/fd")).map_or(0, Iterator::count)
}

pub fn server_killed() -> Outcome {
    needs_a_guest()?;
    const LINES: usize = 150;
    let store = FakeS3::start(BUCKET, ACCESS_KEY);
    let dir = crate::node::short_dir("lm")?;
    let node = node(&store, &dir.path().join("credentials"), "")?;
    let server = MountServer::of(&node);
    let client = node.client()?;
    let shared = || {
        vec![provider_mount(
            "shared",
            "/mnt/shared",
            "shared_write",
            None,
        )]
    };
    node.block_on(async {
        let one = create(&client, kept_request(shared(), 256)).await?;
        let two = create(&client, kept_request(shared(), 256)).await?;
        for (id, name) in [(&one, "one"), (&two, "two")] {
            until_nfs(&client, id, "/mnt/shared").await?;
            sh(
                &client,
                id,
                &writer(&format!("/mnt/shared/{name}.log"), LINES),
            )
            .await?;
        }
        ensure!(
            server.sessions() == 1,
            "one volume has {} sessions",
            server.sessions()
        );
        tokio::time::sleep(Duration::from_secs(3)).await;
        let [daemon] = server.daemons()[..] else {
            return Err(format!("{:?} mount servers run", server.daemons()));
        };
        let pid = rustix::process::Pid::from_raw(daemon.cast_signed()).ok_or("no process")?;
        rustix::process::kill_process(pid, rustix::process::Signal::KILL).ctx("the kill")?;
        let killed = Instant::now();
        crate::node::until("another mount server runs", Duration::from_secs(15), || {
            server.daemons().iter().any(|&other| other != daemon)
        })?;
        let served = killed.elapsed();
        // What each is told is written now, it is told by the new server.
        let at = [written(&client, &one).await?, written(&client, &two).await?];
        for (id, at) in [&one, &two].into_iter().zip(at) {
            while written(&client, id).await? < (at + 3).min(LINES) {
                ensure!(
                    killed.elapsed() < Duration::from_secs(30),
                    "a writer stands at {at}"
                );
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
        println!(
            "another server ran after {served:?}, both writers went on after {:?}",
            killed.elapsed()
        );
        let ended = Instant::now() + Duration::from_secs(60);
        for id in [&one, &two] {
            while sh(&client, id, "cat /tmp/done 2>/dev/null; true")
                .await?
                .1
                .trim()
                != "done"
            {
                written(&client, id).await?;
                ensure!(Instant::now() < ended, "a writer did not end");
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
        let lines: Vec<String> = (0..LINES).map(|at| at.to_string()).collect();
        let lines = lines.join("\n");
        // Each reads the other's through the one server.
        for (id, name) in [(&one, "two"), (&two, "one")] {
            let (_, read) = sh(&client, id, &format!("cat /mnt/shared/{name}.log")).await?;
            ensure!(read.trim() == lines, "{name}.log reads {read:?}");
        }
        let restarted = node
            .metrics()?
            .sum("agentrun_mount_servers_restarted_total");
        ensure!(restarted >= 1.0, "{restarted} restarts are counted");
        for id in [&one, &two] {
            client.delete_sandbox(id).await.ctx("the kill")?;
        }
        server.until_sessions(0, Duration::from_secs(15))?;
        for name in ["one", "two"] {
            until_stored(
                &store,
                &format!("runs/shared/{name}.log"),
                &lines,
                Duration::from_secs(5),
            )?;
        }
        // A sandbox leaves nothing of itself in the server.
        let [daemon] = server.daemons()[..] else {
            return Err(format!("{:?} mount servers run", server.daemons()));
        };
        let before = descriptors(daemon);
        for _ in 0..3 {
            let id = create(&client, kept_request(shared(), 256)).await?;
            until_nfs(&client, &id, "/mnt/shared").await?;
            client.delete_sandbox(&id).await.ctx("the kill")?;
        }
        server.until_sessions(0, Duration::from_secs(15))?;
        crate::node::until(
            "the server's descriptors are as before",
            Duration::from_secs(15),
            || descriptors(daemon) <= before,
        )
        .map_err(|error| format!("{error}: {before}, now {}", descriptors(daemon)))?;
        ensure!(server.caches() == 0, "{} caches are left", server.caches());
        ensure!(server.daemons() == [daemon], "the server ended meanwhile");
        Ok(())
    })
}

/// The restores that [`first_mount`] times with a live mount, and as many without one.
const FIRST_MOUNTS: usize = 10;

/// The median and the 90th percentile of `times`.
fn middle_and_high(times: &mut [f64]) -> (f64, f64) {
    times.sort_by(f64::total_cmp);
    let at = |share: usize| times.get((times.len() * share).div_ceil(100).max(1) - 1);
    let of = |share| at(share).copied().unwrap_or_default();
    (of(50), of(90))
}

/// r2.live-mounts.first-mount: what a live mount adds to a restore of a startup checkpoint, whose
/// guest makes it with pages that nothing of this run touched. One guest at a time; the first of
/// each kind is not counted. The times are printed, and prove nothing.
pub fn first_mount() -> Outcome {
    needs_a_guest()?;
    let store = FakeS3::start(BUCKET, ACCESS_KEY);
    let dir = crate::node::short_dir("lm")?;
    let node = node(&store, &dir.path().join("credentials"), "")?;
    let client = node.client()?;
    crate::further::build_startup(&node)?;
    const PHASES: [&str; 3] = ["network_served", "live_mount_guest", "live_mount_syscall"];
    let mut times: std::collections::BTreeMap<(bool, &str), Vec<f64>> = Default::default();
    node.block_on(async {
        for round in 0..=FIRST_MOUNTS {
            for mounted in [false, true] {
                let mut request = if mounted {
                    let mount = provider_mount("first", "/mnt/first", "exclusive", Some(true));
                    create_request(vec![mount], "detach_on_pause")
                } else {
                    json!({})
                };
                request["source"] =
                    json!({"kind": "restore", "from": {"kind": "startup"}, "template": TEMPLATE});
                request["delivery"] = json!({"warm": "never"});
                let before = node.metrics()?;
                let asked = Instant::now();
                let id = create(&client, request).await?;
                let took = asked.elapsed().as_secs_f64() * 1_000.0;
                let after = node.metrics()?;
                if mounted {
                    until_nfs(&client, &id, "/mnt/first").await?;
                }
                client.delete_sandbox(&id).await.ctx("the kill")?;
                if round == 0 {
                    continue;
                }
                times.entry((mounted, "the create")).or_default().push(took);
                for phase in PHASES {
                    if let Some(took) = after.phase_since(&before, phase) {
                        times.entry((mounted, phase)).or_default().push(took);
                    }
                }
            }
        }
        for ((mounted, what), times) in &mut times {
            let (middle, high) = middle_and_high(times);
            let with = if *mounted { "with" } else { "without" };
            println!(
                "{with} a live mount, {what}: median {middle:.1} ms, 90th percentile {high:.1} ms"
            );
        }
        Ok(())
    })
}

pub fn startup_and_idle() -> Outcome {
    needs_a_guest()?;
    let store = FakeS3::start(BUCKET, ACCESS_KEY);
    let dir = crate::node::short_dir("lm")?;
    let node = node(
        &store,
        &dir.path().join("credentials"),
        "\n[lifecycle]\nsweep_interval_secs = 2\n",
    )?;
    let server = MountServer::of(&node);
    let client = node.client()?;
    crate::further::build_startup(&node)?;
    node.block_on(async {
        // Two restores of the startup checkpoint, which holds no mount, share one volume.
        let restored = || {
            let mounts = vec![provider_mount(
                "shared",
                "/mnt/shared",
                "shared_write",
                None,
            )];
            let mut request = create_request(mounts, "remount_on_resume");
            request["source"] =
                json!({"kind": "restore", "from": {"kind": "startup"}, "template": TEMPLATE});
            request["delivery"] = json!({"warm": "never"});
            request
        };
        let before = node.metrics()?;
        let asked = Instant::now();
        let one = create(&client, restored()).await?;
        println!("a restore with a live mount took {:?}", asked.elapsed());
        let first = node.metrics()?;
        println!("  in ms: {}", first.phases_since(&before));
        let two = create(&client, restored()).await?;
        println!(
            "the next of the volume, in ms: {}",
            node.metrics()?.phases_since(&first)
        );
        for id in [&one, &two] {
            until_nfs(&client, id, "/mnt/shared").await?;
        }
        ensure!(
            server.sessions() == 1,
            "one volume has {} sessions",
            server.sessions()
        );
        for (from, to, name) in [(&one, &two, "one"), (&two, &one, "two")] {
            sh(
                &client,
                from,
                &format!("echo {name} > /mnt/shared/{name}.txt"),
            )
            .await?;
            let (_, read) = sh(&client, to, &format!("cat /mnt/shared/{name}.txt")).await?;
            ensure!(read.trim() == name, "the other restore reads {read:?}");
        }
        for name in ["one", "two"] {
            until_stored(
                &store,
                &format!("runs/shared/{name}.txt"),
                name,
                UPLOAD_BOUND,
            )?;
        }
        client.delete_sandbox(&one).await.ctx("the first kill")?;
        let (_, read) = sh(&client, &two, "cat /mnt/shared/one.txt").await?;
        ensure!(
            read.trim() == "one",
            "the restore that is left reads {read:?}"
        );
        ensure!(
            server.sessions() == 1,
            "the volume in use has {} sessions",
            server.sessions()
        );
        client.delete_sandbox(&two).await.ctx("the second kill")?;
        server.until_sessions(0, Duration::from_secs(15))?;

        // An idle sandbox pauses by itself. The bounds that its mount names are the kernel's.
        let mut mount = provider_mount("idle", "/mnt/idle", "exclusive", Some(true));
        mount["cache_secs"] = json!(600);
        mount["cache_lookups"] = json!("positive");
        let mut request = create_request(vec![mount], "remount_on_resume");
        request["lifecycle"] = json!({"idle_timeout_secs": 10, "on_expiry": "pause"});
        let id = create(&client, request).await?;
        let options = until_nfs(&client, &id, "/mnt/idle").await?;
        for wanted in ["acregmax=600", "acdirmax=600", "nocto"] {
            ensure!(
                options.iter().any(|o| o == wanted),
                "the mount lacks {wanted}: {options:?}"
            );
        }
        ensure!(
            options.iter().any(|o| o.starts_with("lookupcache=pos")),
            "the mount caches the names that are missing: {options:?}"
        );
        sh(
            &client,
            &id,
            "echo before > /mnt/idle/grows.txt; cat /mnt/idle/grows.txt",
        )
        .await?;
        until_state(&client, &id, &["paused"], Duration::from_secs(90)).await?;
        server.until_sessions(0, Duration::from_secs(15))?;
        let grown = store.get("runs/idle/grows.txt").unwrap_or_default();
        ensure!(
            grown == b"before\n",
            "the store holds {:?}",
            String::from_utf8_lossy(&grown)
        );
        store.put("runs/idle/grows.txt", b"longer than before\n");
        resume(&client, &id).await?;
        until_nfs(&client, &id, "/mnt/idle").await?;
        let (_, read) = sh(&client, &id, "cat /mnt/idle/grows.txt").await?;
        ensure!(
            read == "longer than before\n",
            "the resumed guest reads {read:?}"
        );
        client.delete_sandbox(&id).await.ctx("the kill")?;
        server.until_sessions(0, Duration::from_secs(15))
    })
}

pub fn moved() -> Outcome {
    needs_a_guest()?;
    const SIZE: usize = 64 << 20;
    let store = FakeS3::start(BUCKET, ACCESS_KEY);
    let dir = crate::node::short_dir("lm")?;
    let creds = dir.path().join("credentials");
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        replicas: 1,
        node: mount_lines(&creds, &store)?,
        ..CellSetup::default()
    })?;
    let tenant = cell.tenant.ok_or("no tenant")?;
    credentials(&creds, tenant.as_str(), &store)?;
    let servers: Vec<MountServer> = cell.nodes.iter().map(MountServer::of).collect();
    let client = cell.client(0)?;
    let base = cell.registered_base()?;
    let mounts = || {
        let mut kept = provider_mount("kept", "/mnt/kept", "exclusive", Some(true));
        kept["cache_secs"] = json!(600);
        kept["cache_lookups"] = json!("positive");
        vec![
            provider_mount("work", "/mnt/work", "shared_write", None),
            kept,
        ]
    };
    let id = cell.block_on(async {
        // A bound on a mount that caches nothing is refused before any node is asked.
        let mut wrong = mounts();
        wrong[0]["cache_secs"] = json!(600);
        let mut request = kept_request(wrong, 512);
        request["source"]["template"] = json!(base);
        match client.create_sandbox(&model(request)?).await {
            Ok(_) => return Err("a bound on an uncached mount was taken".to_owned()),
            Err(error) => ensure!(
                crate::steps::code_of(&error) == "invalid_request",
                "a bound on an uncached mount answers {error}"
            ),
        }
        ensure!(
            servers.iter().all(|s| s.sessions() == 0),
            "the refusal left a server"
        );
        let mut request = kept_request(mounts(), 512);
        request["source"]["template"] = json!(base);
        create(&client, request).await
    })?;
    let source = crate::rest::owner_node(&cell, &id).ok_or("no node runs the sandbox")?;
    let target = 1 - source;
    let sessions = || [servers[source].sessions(), servers[target].sessions()];
    ensure!(
        sessions() == [2, 0],
        "the nodes have {:?} sessions",
        sessions()
    );
    let options = cell.block_on(async {
        until_nfs(&client, &id, "/mnt/work").await?;
        let options = until_nfs(&client, &id, "/mnt/kept").await?;
        sh(
            &client,
            &id,
            "echo work > /mnt/work/a.txt; echo kept > /mnt/kept/a.txt",
        )
        .await?;
        for name in ["work", "kept"] {
            until_stored(&store, &format!("runs/{name}/a.txt"), name, UPLOAD_BOUND)?;
        }
        let (code, _) = sh(&client, &id, KEEP_DIRTY).await?;
        ensure!(code == 0, "the guest's kernel takes no dirty limit: {code}");
        let dirty = map(&client, &id, "/mnt/kept/mapped.bin", SIZE, false).await?;
        let wanted = SIZE as u64 / 1024 * 9 / 10;
        ensure!(dirty >= wanted, "only {dirty} KiB were left to write");
        Ok::<_, String>(options)
    })?;
    let without_port = |options: &[String]| -> Vec<String> {
        let own = |o: &&String| !(o.contains("port=") || o.contains("addr="));
        options.iter().filter(own).cloned().collect()
    };
    let asked = Instant::now();
    let answer = cell.migrate(
        &id.to_string(),
        &cell.nodes[target].setup.name,
        "live-mounts",
    )?;
    ensure!(
        answer.status < 300,
        "the move is refused: {} {}",
        answer.status,
        answer.body
    );
    crate::node::until(
        "the target holds the sandbox",
        Duration::from_secs(120),
        || crate::rest::owner_node(&cell, &id) == Some(target),
    )?;
    cell.block_on(async {
        until_running(&client, &id, Duration::from_secs(60)).await?;
        println!("moved in {:?}", asked.elapsed());
        crate::node::until("each server is on the target", Duration::from_secs(30), || {
            sessions() == [0, 2]
        })
        .map_err(|error| format!("{error}: {:?}", sessions()))?;
        holds_all(&store, "runs/kept/mapped.bin", SIZE)?;
        let after = until_nfs(&client, &id, "/mnt/kept").await?;
        ensure!(
            without_port(&after) == without_port(&options),
            "the mount is another after the move: {after:?}, not {options:?}"
        );
        let used = |what: &str| {
            format!(
                "cat /mnt/work/a.txt /mnt/kept/a.txt && tr -d '\\000' < /mnt/kept/mapped.bin | wc -c \
                 && echo {what} > /mnt/work/{what}.txt && echo {what} > /mnt/kept/{what}.txt"
            )
        };
        let wanted = format!("work\nkept\n{}\n", SIZE / PAGE);
        let (code, read) = sh(&client, &id, &used("moved")).await?;
        ensure!(code == 0 && read == wanted, "the moved guest: {code} {read:?}");

        // Archived, it is on no node; it comes back with both volumes.
        let archived = json!({"retention": "archived"});
        client
            .pause_sandbox(&id, &model(archived)?)
            .await
            .ctx("an archived pause")?;
        crate::steps::until_archived(&client, &id, Duration::from_secs(120)).await?;
        for name in ["work", "kept"] {
            until_stored(&store, &format!("runs/{name}/moved.txt"), "moved", Duration::from_secs(5))?;
        }
        crate::node::until("no server is left", Duration::from_secs(15), || sessions() == [0, 0])?;
        resume(&client, &id).await?;
        until_nfs(&client, &id, "/mnt/kept").await?;
        until_nfs(&client, &id, "/mnt/work").await?;
        let (code, read) = sh(&client, &id, &used("back")).await?;
        ensure!(code == 0 && read == wanted, "the resumed guest: {code} {read:?}");
        client.delete_sandbox(&id).await.ctx("the kill")?;
        crate::node::until("no server is left", Duration::from_secs(15), || sessions() == [0, 0])?;
        for name in ["work", "kept"] {
            until_stored(&store, &format!("runs/{name}/back.txt"), "back", Duration::from_secs(5))?;
        }
        Ok(())
    })
}
