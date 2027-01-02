//! further.22-writes-through-a-remote-outage: what the guests of a node keep while the process
//! that serves their memory and their disks' bases is away.
//!
//! A few guests start from one startup checkpoint on the node that did not build it, so they
//! share a memory device and the device under their disks. Each writes a file of its own, reads the
//! image and reads through its disk, all with direct I/O, without a pause. The remote process is killed and
//! started again some seconds later, then stopped in order and started again. The host's cache of
//! the devices is dropped as the process goes, so what the guests read then is what only the
//! process has: such a read waits. No request of a guest may fail, none may wait for much longer
//! than the outage, and nothing may read other bytes than it has to. The guests must be the same ones after it: the same VMM, the same files
//! and devices open in it, the same boot of the guest. In the end each guest is paused and
//! resumed, and its last round is read back from the disk that it then has.

use std::collections::BTreeSet;
use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentrun_sdk::models::CreateSandboxRequest;
use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::{major_minor, sh};
use crate::isolation::{GUEST_PROGRAM, run_program};
use crate::node::Node;
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model};

/// Of how many CPUs one guest is started, and the fewest and the most of them.
const CPUS_A_GUEST: usize = 8;
const GUESTS: std::ops::RangeInclusive<usize> = 2..=4;
/// How long the node has no remote process.
const OUTAGE: Duration = Duration::from_secs(4);
/// How long the guests write before the first outage, between the two and after the last.
const SPELL: Duration = Duration::from_secs(8);
/// The longest that a request may take: the outage, the start of the next process, and a bound
/// of a loaded host.
const LONGEST: Duration = Duration::from_secs(40);
/// Where a guest keeps its files.
const DIR: &str = "/var/tmp/outage";

/// What makes a guest the same one.
#[derive(Clone, Debug, PartialEq)]
struct Identity {
    pid: u32,
    /// When the VMM started, in ticks since the host's boot.
    started: String,
    executable: String,
    /// The files of its disks and the devices that the VMM holds open.
    open: BTreeSet<String>,
    boot: String,
}

/// The devices that the VMM `pid` holds open, opened for this process too.
#[cfg(target_os = "linux")]
pub(crate) fn devices(pid: u32) -> Result<Vec<std::fs::File>, String> {
    let fds = std::fs::read_dir(format!("/proc/{pid}/fd")).ctx("the VMM's descriptors")?;
    fds.flatten()
        .map(|fd| fd.path())
        .filter(|path| std::fs::metadata(path).is_ok_and(|meta| meta.file_type().is_block_device()))
        .map(|path| std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display())))
        .collect()
}

/// Drops what the host's page cache holds of `devices` and nobody maps.
#[cfg(target_os = "linux")]
pub(crate) fn forget_cached(devices: &[std::fs::File]) -> Outcome {
    for device in devices {
        rustix::fs::fadvise(device, 0, None, rustix::fs::Advice::DontNeed)
            .map_err(|e| format!("drop a device's cache: {e}"))?;
    }
    Ok(())
}

/// The devices of a served disk are ublk devices, which Linux alone has.
#[cfg(not(target_os = "linux"))]
pub(crate) fn devices(_pid: u32) -> Result<Vec<std::fs::File>, String> {
    Err("no ublk device is on this host".to_owned())
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn forget_cached(_devices: &[std::fs::File]) -> Outcome {
    Ok(())
}

fn open_files(pid: u32) -> Result<BTreeSet<String>, String> {
    let mut open = BTreeSet::new();
    let fds = std::fs::read_dir(format!("/proc/{pid}/fd")).ctx("the VMM's descriptors")?;
    for fd in fds.flatten() {
        let Ok(meta) = std::fs::metadata(fd.path()) else {
            continue;
        };
        let name = std::fs::read_link(fd.path())
            .unwrap_or_default()
            .display()
            .to_string();
        if meta.file_type().is_block_device() {
            let (major, minor) = major_minor(meta.rdev());
            // Numbered anew for each disk of the host: a device of the same name is told apart.
            let sequence =
                std::fs::read_to_string(format!("/sys/dev/block/{major}:{minor}/diskseq"))
                    .unwrap_or_default();
            open.insert(format!("disk {major}:{minor} number {}", sequence.trim()));
        } else if meta.is_file() && meta.len() > 0 && !name.starts_with("/memfd:") {
            open.insert(format!("file {}:{}", meta.dev(), meta.ino()));
        }
    }
    Ok(open)
}

async fn identity(node: &Node, client: &Client, id: &SandboxId) -> Result<Identity, String> {
    let pid = crate::further::vmm_of(node, id)?.pid;
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ctx("the VMM's state")?;
    // The name in parentheses may hold spaces: the fields are counted from its end.
    let started = stat
        .rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().nth(19))
        .ok_or("the VMM's state names no start")?
        .to_owned();
    let executable = std::fs::read_link(format!("/proc/{pid}/exe")).ctx("the VMM's program")?;
    let (code, boot) = sh(client, id, "cat /proc/sys/kernel/random/boot_id").await?;
    ensure!(code == 0, "the guest's boot ID answered {code}");
    Ok(Identity {
        pid,
        started,
        executable: executable.display().to_string(),
        open: open_files(pid)?,
        boot: boot.trim().to_owned(),
    })
}

/// The disk that guest `id` writes to: the one of its virtio disks that takes writes. Where its
/// node is hidden from the command, one is made.
async fn written_disk(client: &Client, id: &SandboxId) -> Result<String, String> {
    let script = format!(
        "mkdir -p {DIR}; for d in /sys/block/vd*; do [ \"$(cat $d/ro)\" = 0 ] || continue; \
         [ -b {DIR}/disk ] || mknod {DIR}/disk b $(tr ':' ' ' < $d/dev); echo {DIR}/disk; break; done"
    );
    let (code, said) = sh(client, id, &script).await?;
    ensure!(
        code == 0 && !said.trim().is_empty(),
        "the guest names no disk that it writes to ({code}): {said}"
    );
    Ok(said.trim().to_owned())
}

fn guests() -> usize {
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    (cpus / CPUS_A_GUEST).clamp(*GUESTS.start(), *GUESTS.end())
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// The slots of guest number `guest` after its round `round`.
pub(crate) async fn held(client: &Client, id: &SandboxId, guest: usize, round: u64) -> Outcome {
    let (file, guest) = (format!("{DIR}/slots"), guest.to_string());
    let round = round.to_string();
    let args = [
        "outage-check",
        "--dir",
        DIR,
        "--file",
        &file,
        "--guest",
        &guest,
        "--round",
        &round,
    ];
    let slots = run_program(client, id, &args).await?;
    ensure!(
        slots["wrong"] == json!(0) && slots["failed"] == json!(0) && slots["done"] != json!(0),
        "guest {guest} does not hold its round {round}: {slots}"
    );
    Ok(())
}

/// What is wrong with a guest's report: a request that failed, that read other bytes or that took
/// longer than `most`.
pub(crate) fn faults(guest: usize, report: &Value, most: Duration) -> Vec<String> {
    let mut faults = Vec::new();
    for kind in ["writes", "reads", "disk_reads"] {
        let requests = &report[kind];
        if requests["failed"] != json!(0) || requests["wrong"] != json!(0) {
            faults.push(format!("guest {guest}: {kind} went wrong: {requests}"));
        }
        let longest = requests["longest_ms"].as_f64().unwrap_or(f64::MAX);
        if longest > most.as_secs_f64() * 1e3 {
            faults.push(format!(
                "guest {guest}: one of its {kind} took {longest} ms"
            ));
        }
        if requests["done"].as_u64().unwrap_or(0) == 0 {
            faults.push(format!("guest {guest} made no {kind}"));
        }
    }
    faults
}

/// Starts a few guests from the startup checkpoint of `template` on the node that did not build it,
/// each with its writer and its readers, one of them of the files below `read`. Answers the node
/// and the guests.
pub(crate) fn start_writers(
    cell: &Cell,
    client: &Client,
    template: &agentrun_sdk::TemplateName,
    read: &str,
) -> Result<(usize, Vec<SandboxId>), String> {
    let built = cell
        .nodes
        .iter()
        .position(|node| node.control_log_holds("a startup checkpoint's first reads are recorded"))
        .ok_or("no node logged the build's recorded reads")?;
    let name = cell.nodes[built].setup.name.clone();
    let answer = crate::rest::evacuate(cell, &name, 30)?;
    ensure!(
        answer.status < 300,
        "the evacuation of {name} is refused: {} {}",
        answer.status,
        answer.body
    );
    let reader = 1 - built;
    cell.block_on(async {
        let request: CreateSandboxRequest = model(json!({"source": {
            "kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()
        }}))?;
        let mut ids = Vec::new();
        for guest in 0..guests() {
            let id = id_of(
                &client
                    .create_sandbox(&request)
                    .await
                    .ctx("a startup restore")?,
            )?;
            crate::isolation::install(client, &id).await?;
            let disk = written_disk(client, &id).await?;
            let script = format!(
                "(nohup {GUEST_PROGRAM} outage --dir {DIR} --file {DIR}/slots --disk {disk} \
                 --image {read} --guest {guest} > {DIR}/report 2> {DIR}/error < /dev/null &)"
            );
            let (code, said) = sh(client, &id, &script).await?;
            ensure!(
                code == 0,
                "the writer of guest {guest} did not start: {said}"
            );
            ids.push(id);
        }
        Ok((reader, ids))
    })
}

/// Ends the writers and the readers of `ids`, and answers each guest's report.
pub(crate) fn end_writers(
    cell: &Cell,
    client: &Client,
    ids: &[SandboxId],
) -> Result<Vec<Value>, String> {
    cell.block_on(async {
        let mut reports = Vec::new();
        for (guest, id) in ids.iter().enumerate() {
            let script = format!(
                "touch {DIR}/stop; for i in $(seq 1 600); do [ -s {DIR}/report ] && break; \
                 sleep 0.1; done; cat {DIR}/report {DIR}/error"
            );
            let (_, said) = sh(client, id, &script).await?;
            let report: Value = serde_json::from_str(said.lines().next().unwrap_or_default())
                .map_err(|e| format!("guest {guest} reported no JSON ({e}): {said}"))?;
            reports.push(report);
        }
        Ok(reports)
    })
}

pub fn writes_through_an_outage() -> Outcome {
    crate::real::needs_real("a guest's memory and disk are served by a remote process of its own")?;
    let mut cell = Cell::new(&CellSetup {
        nodes: 2,
        ..CellSetup::default()
    })?;
    let (client, template) = crate::r2::prepare_startup(&cell, "base")?;
    let (reader, ids) = start_writers(&cell, &client, &template, "/usr")?;
    std::thread::sleep(SPELL);
    let all = |cell: &Cell| -> Result<Vec<Identity>, String> {
        cell.block_on(async {
            let mut all = Vec::new();
            for id in &ids {
                all.push(identity(&cell.nodes[reader], &client, id).await?);
            }
            Ok(all)
        })
    };
    let before = all(&cell)?;
    ensure!(
        before
            .iter()
            .all(|one| one.open.iter().any(|open| open.starts_with("disk "))),
        "a guest has no device of the remote process open, so an outage would show nothing: {before:?}"
    );

    let mut served = Vec::new();
    for one in &before {
        served.extend(devices(one.pid)?);
    }
    let mut outages = Vec::new();
    for killed in [true, false] {
        let node = &mut cell.nodes[reader];
        let from = unix_ms();
        if killed {
            crate::r2::end_remote(node)?;
        } else {
            node.stop_remote();
        }
        forget_cached(&served)?;
        std::thread::sleep(OUTAGE);
        let to = unix_ms();
        node.start_remote()?;
        outages.push((from, to));
        std::thread::sleep(SPELL);
    }
    drop(served);
    let mut wrong = Vec::new();
    for (guest, (one, other)) in before.iter().zip(all(&cell)?).enumerate() {
        if *one != other {
            wrong.push(format!(
                "guest {guest} is another one: {one:?}, then {other:?}"
            ));
        }
    }

    let reports = end_writers(&cell, &client, &ids)?;
    for (guest, report) in reports.iter().enumerate() {
        wrong.extend(faults(guest, report, LONGEST));
        let ended: Vec<u64> = report["rounds_ended_ms"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .collect();
        let within = outages.iter().map(|(from, to)| {
            ended
                .iter()
                .filter(|at| (*from + 500..*to).contains(*at))
                .count()
        });
        eprintln!(
            "guest {guest}: round {}, writes {}, reads {}, disk reads {}, {} passes over {} \
             pieces; rounds ended within each outage: {:?}",
            report["round"],
            report["writes"],
            report["reads"],
            report["disk_reads"],
            report["passes"],
            report["pieces"],
            within.collect::<Vec<_>>()
        );
    }

    let waited = |report: &Value| report["disk_reads"]["waited"].as_u64().unwrap_or(0);
    if reports.iter().map(waited).sum::<u64>() == 0 {
        wrong.push("no read of a guest waited, so the outages reached none".to_owned());
    }

    cell.block_on(async {
        for (guest, (id, report)) in ids.iter().zip(&reports).enumerate() {
            let round = report["round"].as_u64().unwrap_or(0);
            held(&client, id, guest, round).await?;
            crate::further::pause_resume(&client, id, json!({})).await?;
            held(&client, id, guest, round)
                .await
                .map_err(|error| format!("after a pause and a resume, {error}"))?;
        }
        Ok::<_, String>(())
    })?;
    let lost = cell.nodes[reader].log_lines("control", "a backing was lost");
    if !lost.is_empty() {
        wrong.push(format!("a guest ended for a lost backing: {lost:?}"));
    }
    ensure!(wrong.is_empty(), "{}", wrong.join("; "));
    Ok(())
}
