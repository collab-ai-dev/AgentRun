//! r1.burst.1000: 1,000 creates at once of 2 vCPU / 4 GiB startup checkpoints on one node of
//! the release's host class.
//!
//! Two arms: `spread` sends its creates over the kit's twenty application templates in turn, and
//! `one` all over one of them. Each arm runs twice: `cold`, every file of the node evicted from
//! the page cache first, and `first-reads`, evicted and then each flat image's first reads read
//! back in. Only the node's own files are evicted: the host is shared, and its whole cache is not
//! the run's to drop. The connections stand before each burst.
//!
//! Three times a guest, each from the burst's start: `create` (the node API's answer), `ready`
//! (the gateway answers a ping through the node's ingress) and `usable` (a shell command and the
//! business service's id both answer). After the burst, a 120 s idle window; then each guest's
//! own mark is read back; then 1,000 deletes at once, and every VMM must end.
//!
//! Before the first burst each template is probed once: a create, followed until usable, then
//! deleted, and its flat memory image must hold first reads within a minute.
//!
//! Every call of a guest is bounded and asked again a [`POLL`] apart until [`USABLE_BOUND`]. A
//! create the node refuses for capacity fails at once (within a burst nothing frees any); another
//! retryable refusal is sent again and counted. Each burst prints how many were, and its failures
//! by class.
//!
//! The node runs two data directories, one on each of the host's two data disks: under the run's
//! directory and under `AGENTRUN_ACCEPTANCE_DATA_DISK`, and a starts lane of 256.

mod app;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::DataPlaneTarget;
use agentrun_sdk::models::Sandbox;
use agentrun_sdk::{Client, PageQuery, SandboxId};
use serde_json::json;
use tokio::task::JoinSet;

use crate::ensure;
use crate::node::{Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{exec, id_of};
use app::{AppTemplate, Kit, class_of};

const CREATES: usize = 1000;
const VCPUS: u32 = 2;
const MEM_MIB: u64 = 4096;
const CREATE_BOUND: Duration = Duration::from_secs(1200);
/// How long a guest may take to be usable after its create answered.
const USABLE_BOUND: Duration = Duration::from_secs(300);
/// The pause between two asks of a guest's step.
const POLL: Duration = Duration::from_millis(100);
/// How long a probed template's flat memory image may take to hold its first reads.
const FIRST_READS_BOUND: Duration = Duration::from_secs(60);
/// The failure classes a burst prints, the most frequent first.
const CLASSES_SHOWN: usize = 8;
/// The release's host class.
const HOST_MEMORY_GIB: u64 = 256;
/// Sandboxes marked, read or deleted at once outside the burst.
const WAVE: usize = 100;
/// The starts lane's places.
const STARTS_LANE: u32 = 256;

fn mem_available() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .unwrap_or_default()
        .lines()
        .find_map(|line| {
            line.strip_prefix("MemAvailable:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
        .map_or(0, |kib| kib << 10)
}

/// Raises the soft limit of open files to the hard one: a thousand guests' connections.
fn raise_open_files() {
    let limit = rustix::process::getrlimit(rustix::process::Resource::Nofile);
    let _ = rustix::process::setrlimit(
        rustix::process::Resource::Nofile,
        rustix::process::Rlimit {
            current: limit.maximum,
            maximum: limit.maximum,
        },
    );
}

/// The page cache a burst starts with.
#[derive(Clone, Copy, Debug)]
enum Cache {
    /// Every file of the node evicted.
    Cold,
    /// Evicted, then each flat image's first reads read back in.
    FirstReads,
}

impl Cache {
    const fn as_str(self) -> &'static str {
        match self {
            Cache::Cold => "cold",
            Cache::FirstReads => "first-reads",
        }
    }
}

/// A create of `template`'s startup checkpoint that takes no stock.
fn startup_restore(template: &str) -> Result<agentrun_sdk::models::CreateSandboxRequest, String> {
    serde_json::from_value(json!({
        "source": {"kind": "restore", "from": {"kind": "startup"}, "template": template},
        "delivery": {"warm": "never"}
    }))
    .map_err(|e| e.to_string())
}

/// Asks `$step` (an expression that awaits to a `Result<_, String>`) until it answers, a [`POLL`]
/// apart, until `$deadline`: its answer, or the last error it gave.
macro_rules! until {
    ($deadline:expr, $step:expr) => {
        loop {
            let error = match $step {
                Ok(answer) => break Ok(answer),
                Err(error) => error,
            };
            if Instant::now() + POLL >= $deadline {
                break Err::<_, String>(error);
            }
            tokio::time::sleep(POLL).await;
        }
    };
}

/// A create of `template`'s startup checkpoint, sent again while the node answers it retryable
/// for a reason the burst can outlast (a full lane), up to `deadline`; `retried` counts those
/// answers. A refusal for capacity is the create's failure at once: within a burst nothing frees
/// any, so the same answer would come until the deadline.
async fn create(
    client: &Client,
    template: &str,
    deadline: Instant,
    retried: &mut usize,
) -> Result<Sandbox, String> {
    let request = startup_restore(template)?;
    loop {
        match client.create_sandbox(&request).await {
            Ok(created) => return Ok(created),
            Err(error) => {
                let retryable =
                    error.status() == Some(503) || error.body().is_some_and(|body| body.retryable);
                let capacity = crate::steps::code_of(&error) == "capacity_unavailable";
                if retryable && !capacity && Instant::now() < deadline {
                    *retried += 1;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                return Err(class_of(&error));
            }
        }
    }
}

/// One guest's times, each from the burst's start.
#[derive(Clone, Debug)]
struct Times {
    id: SandboxId,
    create: Duration,
    ready: Duration,
    shell: Duration,
    usable: Duration,
    wrong_template: bool,
}

/// The ports the kit's guests answer on: the gateway's and the business service's.
type Ports = Option<(u16, u16)>;

/// Why a guest of the burst failed: its sandbox where it was created, and the failure's class.
type Failed = (Option<SandboxId>, String);

/// One guest of the burst: its create, then its readiness and usability; with how many times
/// its create was answered retryable.
async fn guest(
    client: Client,
    template: AppTemplate,
    ports: Ports,
    start: Instant,
    deadline: Instant,
) -> (usize, Result<Times, Failed>) {
    let mut retried = 0;
    let created = match create(&client, &template.name, deadline, &mut retried).await {
        Ok(created) => created,
        Err(class) => return (retried, Err((None, format!("create: {class}")))),
    };
    let id = match id_of(&created) {
        Ok(id) => id,
        Err(error) => return (retried, Err((None, error))),
    };
    let answered = start.elapsed();
    let checked = checks(&client, &template, ports, start, &created, answered)
        .await
        .map_err(|class| (Some(id), class));
    (retried, checked)
}

/// A created guest's readiness and usability, each step asked until it answers, within
/// [`USABLE_BOUND`] of the create's answer; a failure answers its step and class.
async fn checks(
    client: &Client,
    template: &AppTemplate,
    ports: Ports,
    start: Instant,
    created: &Sandbox,
    answered: Duration,
) -> Result<Times, String> {
    let id = id_of(created)?;
    let deadline = Instant::now() + USABLE_BOUND;
    // The record's own target serves every call; a record without one asks the API for it.
    let mut target = match DataPlaneTarget::from_record(created) {
        Ok(Some(target)) => target,
        Ok(None) | Err(_) => until!(
            deadline,
            client
                .data_plane(&id)
                .await
                .map_err(|error| format!("the data plane: {}", class_of(&error)))
        )?,
    };
    let ready = match ports {
        Some((gateway, _)) => {
            until!(deadline, app::ping(client, &mut target, gateway).await)
                .map_err(|class| format!("ready: {class}"))?;
            start.elapsed()
        }
        None => answered,
    };
    until!(deadline, shell(client, &id).await).map_err(|class| format!("shell: {class}"))?;
    let shell = start.elapsed();
    let wrong_template = match ports {
        Some((_, business)) => {
            until!(
                deadline,
                app::business_id(client, &mut target, business).await
            )
            .map_err(|class| format!("business id: {class}"))?
                != template.id
        }
        None => {
            let read = until!(
                deadline,
                client
                    .get_sandbox(&id)
                    .await
                    .map_err(|error| class_of(&error))
            )
            .map_err(|class| format!("read: {class}"))?;
            let read = serde_json::to_value(&read).map_err(|e| e.to_string())?;
            !read["template"]
                .as_str()
                .is_some_and(|name| name.contains(&template.name))
        }
    };
    let usable = start.elapsed();
    Ok(Times {
        id,
        create: answered,
        ready,
        shell,
        usable,
        wrong_template,
    })
}

/// A shell command in the guest answers 0, within [`app::CALL`].
async fn shell(client: &Client, id: &SandboxId) -> Result<(), String> {
    match tokio::time::timeout(app::CALL, exec(client, id, &["sh", "-c", "true"])).await {
        Ok(Ok((0, _))) => Ok(()),
        Ok(Ok((code, _))) => Err(format!("a shell command answered {code}")),
        Ok(Err(error)) => Err(error),
        Err(_) => Err(format!(
            "a shell command had no answer within {} s",
            app::CALL.as_secs()
        )),
    }
}

/// Nearest-rank p50, p99 and the largest, in milliseconds.
fn spread_of(mut spans: Vec<Duration>) -> (u128, u128, u128) {
    spans.sort_unstable();
    let rank = |q: f64| -> u128 {
        if spans.is_empty() {
            return 0;
        }
        let at = ((q * spans.len() as f64).ceil() as usize).clamp(1, spans.len());
        spans[at - 1].as_millis()
    };
    (
        rank(0.50),
        rank(0.99),
        spans.last().map_or(0, Duration::as_millis),
    )
}

/// The burst's report line, in the shape a wrapper greps.
fn report_line(
    arm: &str,
    templates: usize,
    wall: Duration,
    times: &[Times],
    created: usize,
) -> String {
    let part = |name: &str, pick: fn(&Times) -> Duration| {
        let (p50, p99, max) = spread_of(times.iter().map(pick).collect());
        format!("{name} p50 {p50} p99 {p99} max {max} ms")
    };
    format!(
        "burst {arm}-{CREATES}: {CREATES} creates over {templates} templates in {} ms: {created} created, {} usable, {} wrong_template; {}; {}; {}; {}",
        wall.as_millis(),
        times.len(),
        times.iter().filter(|times| times.wrong_template).count(),
        part("create", |times| times.create),
        part("ready", |times| times.ready),
        part("shell", |times| times.shell),
        part("usable", |times| times.usable),
    )
}

/// Each guest's own mark written, the idle window, then each mark read back: every guest shows
/// its own. A read that does not parse is read once more.
async fn marks(client: &Client, ids: &[SandboxId]) -> Vec<String> {
    let mut faults = Vec::new();
    let base = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |now| now.as_secs())
        << 20;
    for (wave, chunk) in ids.chunks(WAVE).enumerate() {
        let mut writes = JoinSet::new();
        for (n, id) in chunk.iter().enumerate() {
            let (client, id) = (client.clone(), *id);
            let command = app::write_mark(base + (wave * WAVE + n) as u64);
            writes.spawn(async move {
                let argv: Vec<&str> = command.iter().map(String::as_str).collect();
                exec(&client, &id, &argv).await
            });
        }
        while let Some(written) = writes.join_next().await {
            if !matches!(written, Ok(Ok((0, _)))) {
                faults.push(format!("a mark was not written: {written:?}"));
            }
        }
    }
    tokio::time::sleep(app::IDLE_WINDOW).await;
    let mut seen = BTreeSet::new();
    for (wave, chunk) in ids.chunks(WAVE).enumerate() {
        let mut reads = JoinSet::new();
        for (n, id) in chunk.iter().enumerate() {
            let (client, id) = (client.clone(), *id);
            let wanted = base + (wave * WAVE + n) as u64;
            reads.spawn(async move {
                let command = app::read_mark();
                let argv: Vec<&str> = command.iter().map(String::as_str).collect();
                for _ in 0..2 {
                    let (code, out) = exec(&client, &id, &argv).await?;
                    if code == 0
                        && let Some([mark, _, _]) = app::parse_mark(&out)
                    {
                        return Ok((id, wanted, mark));
                    }
                }
                Err(format!("{id}: its mark read did not parse twice"))
            });
        }
        while let Some(read) = reads.join_next().await {
            match read {
                Ok(Ok((id, wanted, mark))) => {
                    if mark != wanted {
                        faults.push(format!("{id} shows mark {mark}, not its own {wanted}"));
                    }
                    if !seen.insert(mark) {
                        faults.push(format!("{id} shows a mark another guest shows"));
                    }
                }
                Ok(Err(error)) => faults.push(error),
                Err(error) => faults.push(error.to_string()),
            }
        }
    }
    faults
}

/// One burst of an arm: answers its faults.
fn run_burst(
    node: &Node,
    client: &Client,
    arm: &str,
    templates: &[AppTemplate],
    ports: Ports,
    cache: Cache,
    data_dirs: &[PathBuf],
) -> Vec<String> {
    let mut faults = Vec::new();
    let mut roots = vec![node.configuration.node.system_dir.clone()];
    roots.extend(data_dirs.iter().cloned());
    let evicted = app::evict(&roots);
    let (images, read_back) = match cache {
        Cache::Cold => (0, 0),
        Cache::FirstReads => match app::read_first(data_dirs) {
            Ok(read) => read,
            Err(error) => {
                faults.push(format!("{arm} {}: {error}", cache.as_str()));
                return faults;
            }
        },
    };
    eprintln!(
        "burst {arm}-{CREATES} cache {}: {evicted} files evicted, {read_back} bytes ({} MiB) of the \
         first reads of {images} flat images read back",
        cache.as_str(),
        read_back >> 20
    );
    let (times, failed, retried, wall) = node.block_on(async {
        // The connections stand before the burst.
        let mut warm = JoinSet::new();
        for _ in 0..CREATES.min(WAVE * 4) {
            let client = client.clone();
            warm.spawn(async move { client.list_templates(&PageQuery::default()).await.map(drop) });
        }
        while warm.join_next().await.is_some() {}
        let start = Instant::now();
        let deadline = start + CREATE_BOUND;
        let mut guests = JoinSet::new();
        for n in 0..CREATES {
            guests.spawn(guest(
                client.clone(),
                templates[n % templates.len()].clone(),
                ports,
                start,
                deadline,
            ));
        }
        let mut times = Vec::new();
        let mut failed: Vec<Failed> = Vec::new();
        let mut retried = Vec::new();
        while let Some(answer) = guests.join_next().await {
            match answer {
                Ok((again, outcome)) => {
                    retried.push(again);
                    match outcome {
                        Ok(one) => times.push(one),
                        Err(failure) => failed.push(failure),
                    }
                }
                Err(error) => failed.push((None, format!("the guest's task: {error}"))),
            }
        }
        let wall = times
            .iter()
            .map(|times| times.create)
            .max()
            .unwrap_or_default();
        (times, failed, retried, wall)
    });
    let unusable: Vec<SandboxId> = failed.iter().filter_map(|(id, _)| *id).collect();
    let created = times.len() + unusable.len();
    println!(
        "{}",
        report_line(arm, templates.len(), wall, &times, created)
    );
    println!(
        "burst {arm}-{CREATES} cache {}: {} creates were answered retryable before the node took \
         them or refused them, {} times in all",
        cache.as_str(),
        retried.iter().filter(|again| **again > 0).count(),
        retried.iter().sum::<usize>()
    );
    if !failed.is_empty() {
        println!(
            "burst {arm}-{CREATES} cache {}: failures by class: {}",
            cache.as_str(),
            classes(&failed)
        );
        faults.push(format!(
            "{arm} {}: {} guests failed, the first: {:?}",
            cache.as_str(),
            failed.len(),
            failed
                .iter()
                .take(3)
                .map(|(_, error)| error)
                .collect::<Vec<_>>()
        ));
    }
    let wrong = times.iter().filter(|times| times.wrong_template).count();
    if wrong > 0 {
        faults.push(format!(
            "{arm} {}: {wrong} guests answered another template",
            cache.as_str()
        ));
    }
    let ids: Vec<SandboxId> = times.iter().map(|times| times.id).collect();
    faults.extend(node.block_on(marks(client, &ids)));
    let deleted = node.block_on(async {
        let start = Instant::now();
        let mut deletes = JoinSet::new();
        for id in ids.iter().chain(&unusable) {
            let (client, id) = (client.clone(), *id);
            deletes.spawn(async move { client.delete_sandbox(&id).await.map(drop) });
        }
        while deletes.join_next().await.is_some() {}
        start.elapsed()
    });
    println!(
        "burst {arm}-{CREATES} cache {}: {} deletes at once in {} ms",
        cache.as_str(),
        ids.len() + unusable.len(),
        deleted.as_millis()
    );
    if crate::node::until(
        "every VMM ends after the deletes",
        Duration::from_secs(300),
        || node.live_vmms() == 0,
    )
    .is_err()
    {
        faults.push(format!(
            "{arm} {}: {} VMMs are left 300 s after the deletes",
            cache.as_str(),
            node.live_vmms()
        ));
    }
    faults
}

/// The [`CLASSES_SHOWN`] most frequent classes of `failed`, each with its count.
fn classes(failed: &[Failed]) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, class) in failed {
        *counts.entry(class.as_str()).or_default() += 1;
    }
    let mut counts: Vec<(&str, usize)> = counts.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    counts
        .iter()
        .take(CLASSES_SHOWN)
        .map(|(class, count)| format!("{count} {class}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The node's data directories, one on each of the host's two data disks: under the run's
/// directory and under `AGENTRUN_ACCEPTANCE_DATA_DISK`. A thousand writable disks of the
/// templates' size are more than one disk sells. Both are removed at the run's end, even when the
/// scenario never answers.
fn two_data_disks() -> Result<[tempfile::TempDir; 2], String> {
    use std::os::unix::fs::MetadataExt as _;
    let Some(second) = std::env::var_os(app::DATA_DISK) else {
        return Err(format!(
            "{}1,000 guests' disks want the host's two data disks; {} names no directory on \
             the second",
            crate::real::NEEDS_HOST,
            app::DATA_DISK
        ));
    };
    // The VMMs run as accounts of their own, which open their disks by path.
    if let Some(closed) = std::path::Path::new(&second)
        .ancestors()
        .find(|dir| std::fs::metadata(dir).is_ok_and(|meta| meta.mode() & 0o001 == 0))
    {
        return Err(format!(
            "{}: {} is not searchable by other users, so a VMM account opens no disk under it; \
             name a directory of the disk where it is",
            app::DATA_DISK,
            closed.display()
        ));
    }
    let first = crate::node::short_dir("bd")?;
    let second = crate::node::dir_under(std::path::Path::new(&second), "bd")?;
    let device = |dir: &tempfile::TempDir| {
        std::fs::metadata(dir.path())
            .map(|meta| meta.dev())
            .map_err(|e| format!("{}: {e}", dir.path().display()))
    };
    if device(&first)? == device(&second)? {
        return Err(format!(
            "{}{} ({}) is on the disk of the run's directory",
            crate::real::NEEDS_HOST,
            app::DATA_DISK,
            second.path().display()
        ));
    }
    Ok([first, second])
}

/// Probes each template once before the bursts: a create followed until usable, then deleted;
/// then the node must hold a flat memory image with first reads for each template probed so far,
/// within [`FIRST_READS_BOUND`] of the probe. Without them, the first-reads arms would read
/// nothing back and run cold. An image names its chain, not its template, so the count names the
/// first template it falls short at.
fn probe_each(
    node: &Node,
    client: &Client,
    templates: &[AppTemplate],
    ports: Ports,
    data_dirs: &[PathBuf],
) -> Outcome {
    for (probed, template) in templates.iter().enumerate() {
        node.block_on(async {
            let start = Instant::now();
            let (_, probed) = guest(
                client.clone(),
                template.clone(),
                ports,
                start,
                start + USABLE_BOUND,
            )
            .await;
            match probed {
                Ok(times) => {
                    let _ = client.delete_sandbox(&times.id).await;
                    ensure!(
                        !times.wrong_template,
                        "the probe of {} answered another template",
                        template.name
                    );
                    Ok(())
                }
                Err((id, class)) => {
                    if let Some(id) = id {
                        let _ = client.delete_sandbox(&id).await;
                    }
                    Err(format!("the probe of {}: {class}", template.name))
                }
            }
        })?;
        crate::node::until("", FIRST_READS_BOUND, || {
            app::flat_images(data_dirs).len() > probed
        })
        .map_err(|_| {
            format!(
                "{} has no flat memory image with first reads {} s after its probe: the node \
                 holds {} for the {} templates probed",
                template.name,
                FIRST_READS_BOUND.as_secs(),
                app::flat_images(data_dirs).len(),
                probed + 1
            )
        })?;
    }
    crate::node::until("every probe's VMM ends", Duration::from_secs(60), || {
        node.live_vmms() == 0
    })
}

pub fn burst_1000() -> Outcome {
    crate::real::needs_real(
        "the pass condition is a count of real KVM guests on the release's host class",
    )?;
    if mem_available() < HOST_MEMORY_GIB << 30 {
        return Err(format!(
            "{}1,000 guests of 4 GiB want a host of {HOST_MEMORY_GIB} GiB; this one has {} GiB available",
            crate::real::NEEDS_HOST,
            mem_available() >> 30
        ));
    }
    let disks = two_data_disks()?;
    raise_open_files();
    let kit = Kit::from_env()?;
    let mut setup = NodeSetup::standalone("node-a");
    let plane = crate::slot::plane(&setup.name)?;
    let data_dirs: Vec<PathBuf> = disks.iter().map(|dir| dir.path().to_path_buf()).collect();
    // 4,096 transit generations; an overcommit of 9 admits only about 850 guests.
    setup.extra = format!(
        "\n[node]\ndata_dirs = [{}]\n[node.lanes]\nstarts = {STARTS_LANE}\n[admission]\nmax_network_slots = 1100\n[capacity.memory]\novercommit = 16\n[network.native]\nipv4_cidr = \"10.{}.0.0/19\"\n",
        data_dirs
            .iter()
            .map(|dir| format!("{:?}", dir.display().to_string()))
            .collect::<Vec<_>>()
            .join(", "),
        40 + plane
    );
    if let Some(kit) = &kit {
        setup
            .extra
            .push_str(&kit.node_lines(crate::real::backend())?);
    }
    let outcome = (|| {
        let mut node = Node::new(setup)?;
        node.start()?;
        let mut faults = Vec::new();
        let (arms, ports): (Vec<(&str, Vec<AppTemplate>)>, Ports) = match &kit {
            Some(kit) => (
                vec![
                    ("spread", kit.templates.clone()),
                    ("one", kit.templates[..1].to_vec()),
                ],
                Some((kit.gateway_port, kit.business_port)),
            ),
            None => {
                faults.push(format!(
                    "the spread arm is not run: no kit of application templates ({} is not set)",
                    app::APP_TEMPLATES
                ));
                (
                    vec![(
                        "one",
                        vec![AppTemplate {
                            name: TEMPLATE.to_owned(),
                            id: String::new(),
                        }],
                    )],
                    None,
                )
            }
        };
        // Each template's startup checkpoint, taken after its guest settles.
        let mut built = BTreeSet::new();
        for (_, templates) in &arms {
            for template in templates {
                if !built.insert(template.name.clone()) {
                    continue;
                }
                let answer = crate::raw::call_within(
                    node.api,
                    "POST",
                    &format!("/v1/templates/{}/startup", template.name),
                    crate::node::ADMIN_TOKEN,
                    &[],
                    Some(&json!({"vcpus": VCPUS, "mem_mib": MEM_MIB})),
                    Duration::from_secs(600),
                )?;
                ensure!(
                    answer.status == 200 && answer.body["built_at"].is_number(),
                    "the startup build of {} answered {} {}",
                    template.name,
                    answer.status,
                    answer.body
                );
            }
        }
        let client = node.client()?;
        // Each template once, before any burst: usable, and its first reads held.
        let mut probed = BTreeSet::new();
        let each: Vec<AppTemplate> = arms
            .iter()
            .flat_map(|(_, templates)| templates.iter())
            .filter(|template| probed.insert(template.name.clone()))
            .cloned()
            .collect();
        probe_each(&node, &client, &each, ports, &data_dirs)?;
        for (arm, templates) in &arms {
            for cache in [Cache::Cold, Cache::FirstReads] {
                faults.extend(run_burst(
                    &node, &client, arm, templates, ports, cache, &data_dirs,
                ));
            }
        }
        ensure!(faults.is_empty(), "{}", faults.join("; "));
        Ok(())
    })();
    drop(disks);
    outcome
}
