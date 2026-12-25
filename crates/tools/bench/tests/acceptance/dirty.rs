//! v06.dirty-record and v09.late-harvest: a running guest's drive, read by four readers whose
//! DMA dirties memory on every queue, while a forced move's rounds harvest the dirty record.

use std::io::{BufRead as _, Seek as _};
use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::UploadOptions;
use agentrun_sdk::{Client, SandboxId};
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::node::TEMPLATE;
use crate::runner::Outcome;
use crate::steps::{Ctx, exec, id_of, model};

/// Readers, one per queue of a 4-vCPU guest's drive.
const READERS: usize = 4;

/// Writes the readers' files and their sums.
const READER_SETUP: &str = "for i in 0 1 2 3; do \
       dd if=/dev/urandom of=/var/tmp/dirty.file.$i bs=1M count=4 2>/dev/null; \
       md5sum /var/tmp/dirty.file.$i | cut -d' ' -f1 > /dev/shm/dirty.sum.$i; done; sync; \
     rm -f /dev/shm/dirty.reads /dev/shm/dirty.stop /dev/shm/dirty.done.*";

/// One reader: drops the page cache, sums its file, logs the sum, until the stop file.
const READER: &str = "#!/bin/sh\n\
i=$1\n\
while [ ! -e /dev/shm/dirty.stop ]; do\n\
  echo 1 > /proc/sys/vm/drop_caches\n\
  echo \"$i $(md5sum /var/tmp/dirty.file.$i | cut -d' ' -f1)\" >> /dev/shm/dirty.reads\n\
  sleep 1\n\
done\n\
touch /dev/shm/dirty.done.$i\n";

/// How long the late harvest is held.
const STALL: Duration = Duration::from_secs(3);

/// The reads logged so far.
async fn reads(client: &Client, id: &SandboxId) -> Result<usize, String> {
    let (_, out) = exec(
        client,
        id,
        &[
            "/bin/sh",
            "-c",
            "cat /dev/shm/dirty.reads 2>/dev/null | wc -l",
        ],
    )
    .await?;
    Ok(out.trim().parse().unwrap_or(0))
}

async fn until_reads(
    client: &Client,
    id: &SandboxId,
    wanted: usize,
    bound: Duration,
) -> Result<usize, String> {
    let deadline = Instant::now() + bound;
    loop {
        let read = reads(client, id).await?;
        if read >= wanted {
            return Ok(read);
        }
        ensure!(
            Instant::now() < deadline,
            "the readers logged {read} reads, not {wanted}, in {} s",
            bound.as_secs()
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// A two-node cell and a 4-vCPU guest whose readers run; the reads logged before the move. No
/// round of the cell's moves is short enough to be the last, so the rounds end at their bound,
/// whatever the host's speed.
fn readers_running() -> Result<(Cell, Client, SandboxId, usize), String> {
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        replicas: 1,
        round_residual_ms: 1,
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let (id, before) = cell.block_on(async {
        let created = client
            .create_sandbox(&model(json!({
                "source": {"kind": "boot", "template": TEMPLATE, "vcpus": READERS, "mem_mib": 512}
            }))?)
            .await
            .ctx("a 4-vCPU boot")?;
        let id = id_of(&created)?;
        let agent = client.agent(&id).await.ctx("connect to the guest agent")?;
        agent
            .upload_bytes(
                "/dev/shm/dirty-reader.sh",
                READER.as_bytes(),
                &UploadOptions {
                    mode: Some(0o755),
                    ..UploadOptions::default()
                },
            )
            .await
            .ctx("upload the reader")?;
        let (code, out) = exec(&client, &id, &["/bin/sh", "-c", READER_SETUP]).await?;
        ensure!(code == 0, "the readers' setup answered {code}: {out}");
        let start = (0..READERS)
            .map(|i| format!("setsid /dev/shm/dirty-reader.sh {i} >/dev/null 2>&1 &"))
            .collect::<Vec<_>>()
            .join(" ");
        let (code, out) = exec(&client, &id, &["/bin/sh", "-c", &start]).await?;
        ensure!(code == 0, "the readers' start answered {code}: {out}");
        let before = until_reads(&client, &id, READERS, Duration::from_secs(60)).await?;
        Ok::<_, String>((id, before))
    })?;
    Ok((cell, client, id, before))
}

/// A forced move of `id` off node `source` to the other: `force_complete` at its timeout.
fn migrate_forced(
    cell: &Cell,
    id: &SandboxId,
    source: usize,
    key: &str,
) -> Result<crate::raw::Answer, String> {
    let other = &cell.nodes[1 - source].setup.name;
    let request = json!({
        "sandbox_id": id.to_string(),
        "target_node_id": other,
        "source_node_id": null,
        "on_timeout": "force_complete"
    });
    crate::raw::conforms::<agentrun_internal_api::models::MigrationRequest>(&request, "migration")?;
    crate::raw::call_within(
        cell.replicas[0].address,
        "POST",
        "/internal/v1/migrations",
        crate::cell::MIGRATOR_TOKEN,
        &[("idempotency-key", key)],
        Some(&request),
        Duration::from_secs(60),
    )
}

/// After the move: the readers read on, stop, and every logged sum is its file's, in the target
/// as before. `before` reads were logged before the move.
fn readers_held(cell: &Cell, client: &Client, id: &SandboxId, before: usize) -> Outcome {
    cell.block_on(async {
        let moved = reads(client, id).await?;
        let after = until_reads(client, id, moved + READERS, Duration::from_secs(30)).await?;
        let (code, _) = exec(client, id, &["/bin/sh", "-c", "touch /dev/shm/dirty.stop"]).await?;
        ensure!(code == 0, "the stop answered {code}");
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let (_, out) = exec(client, id, &["/bin/sh", "-c", "ls /dev/shm/dirty.done.* 2>/dev/null | wc -l"]).await?;
            if out.trim().parse::<usize>().unwrap_or(0) >= READERS {
                break;
            }
            ensure!(Instant::now() < deadline, "the readers did not stop within 60 s");
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let (_, sums) = exec(
            client,
            id,
            &["/bin/sh", "-c", "for i in 0 1 2 3; do echo \"$i $(cat /dev/shm/dirty.sum.$i) $(md5sum /var/tmp/dirty.file.$i | cut -d' ' -f1)\"; done"],
        )
        .await?;
        let mut wanted = [String::new(), String::new(), String::new(), String::new()];
        for line in sums.lines() {
            let fields: Vec<&str> = line.split_whitespace().collect();
            ensure!(fields.len() == 3, "a sum line `{line}`");
            let at: usize = fields[0].parse().ctx("a reader")?;
            ensure!(
                fields[1] == fields[2],
                "reader {at}'s file sums {} in the target, not {}",
                fields[2],
                fields[1]
            );
            wanted[at] = fields[1].to_owned();
        }
        let agent = client.agent(id).await.ctx("connect to the moved guest")?;
        let logged = agent
            .download_bytes("/dev/shm/dirty.reads")
            .await
            .ctx("download the reads")?;
        for line in String::from_utf8_lossy(&logged).lines() {
            let fields: Vec<&str> = line.split_whitespace().collect();
            ensure!(fields.len() == 2, "a read line `{line}`");
            let at: usize = fields[0].parse().ctx("a reader")?;
            ensure!(
                wanted.get(at).is_some_and(|sum| sum == fields[1]),
                "reader {at} read a sum {} of its file, not {}",
                fields[1],
                wanted.get(at).cloned().unwrap_or_default()
            );
        }
        ensure!(
            moved > before + 2,
            "the readers logged {moved} reads by the move's end, {before} before it: they stalled across it"
        );
        ensure!(after >= moved + READERS, "the readers logged {after} reads after the move");
        Ok(())
    })
}

pub fn dirty_record() -> Outcome {
    crate::real::needs_real(
        "the dirty record is a real VMM's, harvested by a real move's rounds while a real guest's drive DMAs",
    )?;
    let (cell, client, id, before) = readers_running()?;
    let rounds = crate::rest::differential_moved(&cell, &client, &id, |cell, source| {
        migrate_forced(cell, &id, source, "v06-dirty-record")
    })?
    .ok_or("the source logged no rounds of the forced move")?;
    readers_held(&cell, &client, &id, before)?;
    ensure!(
        rounds >= 3,
        "the forced move took {rounds} rounds, though none is short enough to be the last"
    );
    Ok(())
}

/// What the stall of a move's second harvest did.
#[derive(Debug, Default)]
struct Stall {
    /// The VMM was stopped at the second harvest.
    stopped: bool,
    /// The harvest had no answer when it was stopped.
    pending: bool,
}

/// Tails the VMM's log from its end; at its second `/dirty-pages/harvest` request stops the VMM
/// for [`STALL`], then lets it go on.
fn stall_round_two(log: std::path::PathBuf, pid: u32, bound: Duration) -> Stall {
    let mut stall = Stall::default();
    let Ok(mut file) = std::fs::File::open(&log) else {
        return stall;
    };
    let _ = file.seek(std::io::SeekFrom::End(0));
    let mut reader = std::io::BufReader::new(file);
    let deadline = Instant::now() + bound;
    let mut seen = 0;
    let mut line = Vec::new();
    while Instant::now() < deadline {
        line.clear();
        // A line is read as bytes: a VMM's log line need not be UTF-8.
        match reader.read_until(b'\n', &mut line) {
            // The answer follows the request within a millisecond or so: the tail polls as often.
            Ok(0) | Err(_) => std::thread::sleep(Duration::from_millis(1)),
            Ok(_) if String::from_utf8_lossy(&line).contains("/dirty-pages/harvest") => {
                seen += 1;
                if seen == 2 {
                    let Some(target) = rustix::process::Pid::from_raw(pid as i32) else {
                        return stall;
                    };
                    stall.stopped =
                        rustix::process::kill_process(target, rustix::process::Signal::STOP)
                            .is_ok();
                    // What the log holds once the VMM stopped: an answer after the request means
                    // the harvest was answered first, and the stall injects nothing.
                    stall.pending = !answered(&mut reader);
                    std::thread::sleep(STALL);
                    let _ = rustix::process::kill_process(target, rustix::process::Signal::CONT);
                    return stall;
                }
            }
            Ok(_) => {}
        }
    }
    stall
}

/// Whether the rest of a VMM's log answers a request: a line of its answer's status. The rest is
/// read as bytes, so a part that is not UTF-8 never hides an answer that follows it.
fn answered(rest: &mut impl std::io::Read) -> bool {
    let mut after = Vec::new();
    let _ = rest.read_to_end(&mut after);
    String::from_utf8_lossy(&after).contains("Status code")
}

/// The stall's own check: an answer is seen past bytes that are not UTF-8, and no answer is no
/// answer.
fn answered_self_check() -> Outcome {
    let tail = |bytes: &[u8]| answered(&mut std::io::Cursor::new(bytes.to_vec()));
    ensure!(
        tail(b"\xff\xfe a binary dump\n... Status code: 204\n"),
        "an answer after bytes that are not UTF-8 is not seen"
    );
    ensure!(
        tail(b"Status code: 204\n"),
        "an answer of a UTF-8 tail is not seen"
    );
    ensure!(
        !tail(b"\xff\xfe a request with no answer\n"),
        "a tail with no answer reads as answered"
    );
    Ok(())
}

pub fn late_harvest() -> Outcome {
    answered_self_check()?;
    crate::real::refused_on(
        &[crate::real::Backend::CloudHypervisor],
        "the late harvest is Firecracker's `PUT /dirty-pages/harvest`",
    )?;
    crate::real::needs_real("the harvest is a real VMM's")?;
    let (cell, client, id, before) = readers_running()?;
    let mut stall = None;
    let mut from = 0;
    let mut source_at = 0;
    let rounds = crate::rest::differential_moved(&cell, &client, &id, |cell, source| {
        source_at = source;
        let vmm = crate::further::vmm_of(&cell.nodes[source], &id)?;
        let log = cell.nodes[source]
            .configuration
            .node
            .system_dir
            .join("vms")
            .join(vmm.backend_id.to_string())
            .join("vmm.log");
        from = cell.nodes[source].control_log().len();
        let pid = vmm.pid;
        stall = Some(std::thread::spawn(move || {
            stall_round_two(log, pid, Duration::from_secs(120))
        }));
        migrate_forced(cell, &id, source, "v09-late-harvest")
    })?;
    readers_held(&cell, &client, &id, before)?;
    let stall = stall
        .ok_or("the move never started")?
        .join()
        .map_err(|_| "the stall's thread panicked".to_owned())?;
    ensure!(
        stall.stopped && stall.pending,
        "the scenario injected nothing: {stall:?}"
    );
    let log = cell.nodes[source_at].control_log();
    let failed = log
        .get(from..)
        .unwrap_or_default()
        .lines()
        .any(|line| line.contains("a round failed") && line.contains(&id.to_string()));
    ensure!(failed, "the source logged no failed round of the move");
    ensure!(
        rounds.is_none_or(|rounds| rounds < 3),
        "the move took {rounds:?} rounds: the late harvest waited the snapshot bound, not the control bound (issue 0090)"
    );
    Ok(())
}
