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
//! The node runs two data directories, the second on `AGENTRUN_ACCEPTANCE_DATA_DISK` where it is
//! set, and a starts lane of 256.

mod app;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use agentrun_sdk::{Client, PageQuery, SandboxId};
use serde_json::json;
use tokio::task::JoinSet;

use crate::ensure;
use crate::node::{Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{exec, id_of};
use app::{AppTemplate, Kit};

const CREATES: usize = 1000;
const VCPUS: u32 = 2;
const MEM_MIB: u64 = 4096;
const CREATE_BOUND: Duration = Duration::from_secs(1200);
/// How long a guest may take to be usable after its create answered.
const USABLE_BOUND: Duration = Duration::from_secs(300);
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

/// A create retried while the node asks for it, up to the bound.
async fn create(client: &Client, template: &str, deadline: Instant) -> Result<SandboxId, String> {
    let request = startup_restore(template)?;
    loop {
        match client.create_sandbox(&request).await {
            Ok(created) => return id_of(&created),
            Err(error) => {
                let text = format!("{} {error}", error.status().unwrap_or(0));
                if (text.starts_with("503") || text.contains("retry")) && Instant::now() < deadline
                {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                return Err(text);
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

/// One guest of the burst: its create, then its readiness and usability.
async fn guest(
    client: Client,
    template: AppTemplate,
    ports: Ports,
    start: Instant,
    deadline: Instant,
) -> Result<Times, (Option<SandboxId>, String)> {
    let id = create(&client, &template.name, deadline)
        .await
        .map_err(|error| (None, error))?;
    let created = start.elapsed();
    checks(&client, &template, ports, start, id, created)
        .await
        .map_err(|error| (Some(id), error))
}

/// A created guest's readiness and usability.
async fn checks(
    client: &Client,
    template: &AppTemplate,
    ports: Ports,
    start: Instant,
    id: SandboxId,
    created: Duration,
) -> Result<Times, String> {
    let bound = Instant::now() + USABLE_BOUND;
    let ready = match ports {
        Some((gateway, _)) => loop {
            if app::ready(client, &id, gateway).await {
                break start.elapsed();
            }
            if Instant::now() > bound {
                return Err(format!(
                    "{id}: the gateway answered no ping within {USABLE_BOUND:?}"
                ));
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        },
        None => created,
    };
    let (code, _) = exec(client, &id, &["sh", "-c", "true"]).await?;
    ensure!(code == 0, "{id}: a shell command answered {code}");
    let shell = start.elapsed();
    let wrong_template = match ports {
        Some((_, business)) => app::business_id(client, &id, business).await? != template.id,
        None => {
            let read = client
                .get_sandbox(&id)
                .await
                .map_err(|e| format!("{id}: {e}"))?;
            let read = serde_json::to_value(&read).map_err(|e| e.to_string())?;
            !read["template"]
                .as_str()
                .is_some_and(|name| name.contains(&template.name))
        }
    };
    let usable = start.elapsed();
    Ok(Times {
        id,
        create: created,
        ready,
        shell,
        usable,
        wrong_template,
    })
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
    let read_back = match cache {
        Cache::Cold => 0,
        Cache::FirstReads => app::read_first(data_dirs),
    };
    eprintln!(
        "burst {arm}-{CREATES} cache {}: {evicted} files evicted, {read_back} bytes of first reads read back",
        cache.as_str()
    );
    let (times, failed, wall) = node.block_on(async {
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
        let mut failed = Vec::new();
        while let Some(answer) = guests.join_next().await {
            match answer {
                Ok(Ok(one)) => times.push(one),
                Ok(Err((id, error))) => failed.push((id, error)),
                Err(error) => failed.push((None, error.to_string())),
            }
        }
        let wall = times
            .iter()
            .map(|times| times.create)
            .max()
            .unwrap_or_default();
        (times, failed, wall)
    });
    let unusable: Vec<SandboxId> = failed.iter().filter_map(|(id, _)| *id).collect();
    let created = times.len() + unusable.len();
    println!(
        "{}",
        report_line(arm, templates.len(), wall, &times, created)
    );
    if !failed.is_empty() {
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

/// The second data directory, on the second disk where one is named.
fn second_data_dir(name: &str) -> Result<Option<PathBuf>, String> {
    let Some(disk) = std::env::var_os(app::DATA_DISK) else {
        return Ok(None);
    };
    let dir = PathBuf::from(disk).join(format!("agentrun-burst-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(Some(dir))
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
    raise_open_files();
    let kit = Kit::from_env()?;
    let mut setup = NodeSetup::standalone("node-a");
    let plane = crate::slot::plane(&setup.name)?;
    // Two data directories, one on each disk: the first on the harness's scratch, the second on
    // the named data disk.
    let first = tempfile::tempdir().map_err(|e| e.to_string())?;
    let second = second_data_dir(&setup.name)?;
    let mut data_dirs = vec![first.path().to_path_buf()];
    data_dirs.extend(second.iter().cloned());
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
    if let Some(second) = second {
        let _ = std::fs::remove_dir_all(second);
    }
    outcome
}
