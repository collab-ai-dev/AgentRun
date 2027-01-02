//! The run of one level against the node, and the report it makes.
//!
//! Every level first checks that no warm stock but its own is held or being built on the node,
//! then runs `--warmup` unmeasured rounds and its measured ones. The first error aborts the run:
//! the client retries nothing, a refusal is not retried and a failure is not tolerated. A
//! sequential level scrapes the node's metrics around each measured create, outside its span:
//! its phases, its named phases and which pool served it come from those deltas.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_sdk::SandboxId;
use agentrun_sdk::data_plane::{Confinement, RunAs, SandboxOptions};
use agentrun_sdk::models::{CreateSandboxRequest, WarmProfileRequest};
use serde_json::{Value, json};
use snafu::ResultExt as _;
use tokio::task::JoinSet;

use crate::authority::{Authority, Conditions, decide};
use crate::host::{self, Host, Pressure, StallPpm};
use crate::levels::args::{DensityStart, Level, LevelArgs};
use crate::levels::baseline::Baseline;
use crate::levels::churn;
use crate::levels::error::{EXIT_USAGE, LevelsError, NodeSnafu, ReadFileSnafu, Result, UsageSnafu};
use crate::levels::metrics::{self, NamedPhase, PoolServed};
use crate::levels::node::{Created, Node, build_startup, create_request, exec_request};
use crate::levels::pause;
use crate::levels::report::{
    BurstFigures, CreateCounts, DensityFigures, LevelReport, Population, RateFigures,
};
use crate::levels::stock;

/// The note a warm or arrival report carries: the node keeps refilling its stock beside the
/// takes, which a stock nothing refills would not.
pub const REFILL_NOTE: &str = "the warm profile route keeps at least one of its stock wanted, so the node refills the stock beside the takes: no stock nothing refills can be held";

/// The user of a sandboxed command where the run names none: every guest's password file has it.
const SANDBOXED_USER: &str = "nobody";
/// How long a sandboxed command may run.
const SANDBOXED_BOUND: Duration = Duration::from_secs(60);

/// Runs the level `args` names and answers its report; `baseline` bounds its stall. A run its
/// first error ended has a report too, which says so in `failure`: it holds no figure, and what
/// the creates came to until then.
pub fn run(args: &LevelArgs, baseline: Option<&Baseline>) -> Result<LevelReport> {
    args.check()
        .map_err(|message| UsageSnafu { message }.build())?;
    let token = secret(args.token.as_deref(), args.token_file.as_deref())?.ok_or_else(|| {
        UsageSnafu {
            message: "name the tenant's bearer with --token or --token-file",
        }
        .build()
    })?;
    let control = secret(
        args.control_token.as_deref(),
        args.control_token_file.as_deref(),
    )?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            NodeSnafu {
                what: "the bench's runtime",
                reason: error.to_string(),
            }
            .build()
        })?;
    runtime.block_on(run_level(args, &token, control, baseline))
}

/// A bearer given on the command line or in a file.
fn secret(value: Option<&str>, file: Option<&Path>) -> Result<Option<String>> {
    match (value, file) {
        (Some(value), _) => Ok(Some(value.to_owned())),
        (None, Some(path)) => std::fs::read_to_string(path)
            .map(|text| Some(text.trim().to_owned()))
            .context(ReadFileSnafu { path }),
        (None, None) => Ok(None),
    }
}

/// Other benches on the host: the node under measurement and its VMMs are expected.
fn other_benches() -> Option<usize> {
    let me = std::process::id();
    host::other_runs().map(|seen| {
        seen.iter()
            .filter(|process| process.pid != me && process.name.contains("agentrun-bench"))
            .count()
    })
}

/// The warm profile of a level that stocks one; the others run beside no stock at all.
fn own_profile(args: &LevelArgs) -> Option<&str> {
    matches!(args.level, Level::Warm | Level::Arrival).then_some(args.warm_profile.as_str())
}

async fn run_level(
    args: &LevelArgs,
    token: &str,
    control: Option<String>,
    baseline: Option<&Baseline>,
) -> Result<LevelReport> {
    let node = Node::new(
        &args.endpoint,
        token,
        control,
        args.remote_metrics.as_deref(),
        Duration::from_secs(args.create_timeout_secs),
    )?;
    let mut report = LevelReport::new(args.level);
    report.commit = args.commit.clone();
    report.arguments = serde_json::to_value(args).unwrap_or(Value::Null);
    report.started_at = jiff::Timestamp::now().to_string();
    let mut host = Host::read(args.exclusive_host);
    report.host_key = host.key(args.concurrency);
    if !node.reads_metrics() {
        report.notes.push(
            "no control bearer: no phases, pool attributions, counters or stocks are read"
                .to_owned(),
        );
    }
    let first = node.metrics().await?;
    report.stocks_at_start = stock::stocks(&first);
    stock::require_no_stock(&node, own_profile(args)).await?;
    let others_at_start = other_benches();
    let pressure_at_start = Pressure::read();
    let started = Instant::now();
    let origin = Origin::start(&node, args)?;
    let quiet = args.origin_concurrency == 0;
    if !quiet {
        report.notes.push(
            "creates of --origin-template ran beside the level: its named phases are not read"
                .to_owned(),
        );
    }
    let outcome = match args.level {
        Level::Template => template(&node, args, quiet, &mut report).await,
        Level::Snapshot => snapshot(&node, args, quiet, &mut report).await,
        Level::Warm => warm(&node, args, &mut report).await,
        Level::Exec | Level::SandboxedExec => exec(&node, args, &mut report).await,
        Level::Supply => supply(&node, args, &mut report).await,
        Level::Density => density(&node, args, &mut report).await,
        Level::Arrival => arrival(&node, args, &mut report).await,
        Level::Fanout => fanout(&node, args, &mut report).await,
        Level::Churn => {
            let request = request(args, boot_source(args), "never")?;
            churn::churn(&node, args, request, &mut report).await
        }
        Level::Pause => pause::pause(&node, args, &mut report).await,
        unported => UsageSnafu {
            message: format!(
                "not yet ported: --level {}: {}",
                unported.as_str(),
                unported.unported().unwrap_or("this build does not run it")
            ),
        }
        .fail(),
    };
    report.beside = origin.stop().await;
    report.creates = node.creates();
    if let Err(error) = outcome {
        if error.exit_code() == EXIT_USAGE {
            return Err(error);
        }
        report.failure = Some(error.to_string());
        report.wall_ms = started.elapsed().as_secs_f64() * 1000.0;
        report.authority = Authority::NotAuthoritative.as_str().to_owned();
        report.authority_reasons = vec!["the run failed".to_owned()];
        return Ok(report);
    }
    let wall = started.elapsed();
    report.wall_ms = wall.as_secs_f64() * 1000.0;
    let last = node.metrics().await?;
    report.moved = metrics::moved(&first, &last);
    let pressure_at_end = Pressure::read();
    report.stall_ppm = StallPpm::between(
        pressure_at_start.as_ref(),
        pressure_at_end.as_ref(),
        u64::try_from(wall.as_micros()).unwrap_or(u64::MAX),
    );
    report.pressure_at_start = pressure_at_start;
    report.pressure_at_end = pressure_at_end;
    report.judge_target(args.target());
    let others = others_at_start.zip(other_benches());
    let decision = decide(&Conditions {
        debug_build: cfg!(debug_assertions),
        linux: cfg!(target_os = "linux"),
        nested_guest: host.nested_guest,
        // The node under measurement runs real VMMs; a simulated node's report says so in its
        // phases, which the bench does not judge.
        simulated_vmm: false,
        attested_exclusive: args.exclusive_host,
        pressure_readable: pressure_at_start.as_ref().is_some_and(Pressure::complete)
            && pressure_at_end.as_ref().is_some_and(Pressure::complete),
        stall_within_baseline: baseline.and_then(|baseline| baseline.stall_within(&report)),
        other_runs_seen: others.is_none_or(|(start, end)| start + end > 0),
    });
    let mut authority = decision.authority;
    let mut reasons: Vec<String> = decision
        .reasons
        .iter()
        .map(|reason| (*reason).to_owned())
        .collect();
    if args.level == Level::Density && !args.density_counts() {
        authority = Authority::NotAuthoritative;
        reasons.push("a density run counts only guests of 2 vCPUs and 2048 MiB".to_owned());
    }
    host.shared = authority != Authority::Exclusive;
    report.host = serde_json::to_value(&host).unwrap_or(Value::Null);
    report.authority = authority.as_str().to_owned();
    report.authority_reasons = reasons;
    Ok(report)
}

/// The boot of `--template` at the run's shape.
fn boot_source(args: &LevelArgs) -> Value {
    json!({"kind": "boot", "template": args.template, "vcpus": args.vcpus, "mem_mib": args.mem_mib})
}

fn request(args: &LevelArgs, source: Value, warm: &str) -> Result<CreateSandboxRequest> {
    let members = args
        .members()
        .map_err(|message| UsageSnafu { message }.build())?;
    create_request(source, warm, args.paired_network, members)
}

fn served(report: &mut LevelReport, created: &Created) {
    *report
        .served_from
        .entry(created.served_from.clone())
        .or_insert(0) += 1;
}

/// Whether a create served `served_from` is the level's way `way`.
pub fn served_way(served_from: &str, way: &str) -> std::result::Result<(), String> {
    if served_from == way {
        Ok(())
    } else {
        Err(format!(
            "a create of the level's {way} was served from `{served_from}`"
        ))
    }
}

/// Fails a create the level's way did not serve.
fn expect_served(created: &Created, way: &str) -> Result<()> {
    served_way(&created.served_from, way).map_err(|reason| {
        NodeSnafu {
            what: format!("the level's check of sandbox {}", created.id),
            reason,
        }
        .build()
    })
}

/// The named phases of a level.
pub fn named_phases(level: Level) -> &'static [NamedPhase] {
    match level {
        Level::Snapshot => &metrics::SNAPSHOT_PHASES,
        Level::Template => &metrics::TEMPLATE_PHASES,
        _ => &[],
    }
}

/// What the scrapes around measured creates gathered.
#[derive(Debug, Default)]
struct Scraped {
    named: BTreeMap<&'static str, Vec<Duration>>,
}

/// One measured create: the node's metrics around it, outside its span, give its phases, its
/// named phases (where `read_named`) and which pool served it.
async fn measured_create(
    node: &Node,
    request: &CreateSandboxRequest,
    named: &[NamedPhase],
    read_named: bool,
    scraped: &mut Scraped,
    report: &mut LevelReport,
) -> Result<Created> {
    let before = if node.reads_metrics() {
        Some(node.metrics().await?)
    } else {
        None
    };
    let created = node.create(request).await?;
    let after = if node.reads_metrics() {
        Some(node.metrics().await?)
    } else {
        None
    };
    let pool = metrics::pool_served(before.as_ref(), after.as_ref());
    *report
        .pool_served
        .entry(pool.as_str().to_owned())
        .or_insert(0) += 1;
    if let (Some(before), Some(after)) = (&before, &after) {
        metrics::add_phases(&mut report.phases, metrics::phases(before, after));
        if read_named {
            for phase in named {
                if let Some(took) = metrics::named_phase(before, after, phase) {
                    scraped.named.entry(phase.name).or_default().push(took);
                }
            }
        }
    }
    Ok(created)
}

/// The named phases' populations, and a note for each one not read in every measured create.
pub fn phase_populations(
    named: &[NamedPhase],
    read: &BTreeMap<&'static str, Vec<Duration>>,
    measured: usize,
) -> (BTreeMap<String, Population>, Vec<String>) {
    let mut populations = BTreeMap::new();
    let mut notes = Vec::new();
    for phase in named {
        let samples = read.get(phase.name).map_or(&[][..], Vec::as_slice);
        if samples.len() < measured {
            notes.push(format!(
                "the named phase {} was read in {} of {measured} measured creates",
                phase.name,
                samples.len()
            ));
        }
        if !samples.is_empty() {
            populations.insert(phase.name.to_owned(), Population::of(samples));
        }
    }
    (populations, notes)
}

/// Sequential creates by `request`, each served `way`: `--warmup` unmeasured, then the measured
/// ones, each deleted outside its span.
async fn sequential(
    node: &Node,
    args: &LevelArgs,
    request: &CreateSandboxRequest,
    way: &str,
    read_named: bool,
    report: &mut LevelReport,
) -> Result<()> {
    for _ in 0..args.warmup {
        let created = node.create(request).await?;
        node.delete(&created.id).await?;
        expect_served(&created, way)?;
    }
    let named = named_phases(args.level);
    let samples = args.samples() as usize;
    let mut scraped = Scraped::default();
    let mut spans = Vec::with_capacity(samples);
    for _ in 0..samples {
        let created =
            measured_create(node, request, named, read_named, &mut scraped, report).await?;
        node.delete(&created.id).await?;
        expect_served(&created, way)?;
        served(report, &created);
        spans.push(created.span);
    }
    report
        .populations
        .insert("create".to_owned(), Population::of(&spans));
    if read_named && node.reads_metrics() {
        let (populations, notes) = phase_populations(named, &scraped.named, samples);
        report.phase_populations = populations;
        report.notes.extend(notes);
    }
    Ok(())
}

/// Boots of `--template` that take no stock, each served from the template.
async fn template(
    node: &Node,
    args: &LevelArgs,
    read_named: bool,
    report: &mut LevelReport,
) -> Result<()> {
    let request = request(args, boot_source(args), "never")?;
    if args.concurrency > 1 {
        return burst_level(node, args, &request, "template", report).await;
    }
    sequential(node, args, &request, "template", read_named, report).await
}

/// The restore source of a snapshot: `startup` names the template's startup snapshot, anything
/// else an artifact.
pub fn restore_source(template: &str, snapshot: &str) -> Value {
    let from = if snapshot == STARTUP {
        json!({"kind": "startup"})
    } else {
        json!({"kind": "snapshot", "snapshot": snapshot})
    };
    json!({"kind": "restore", "from": from, "template": template})
}

/// `--from-snapshot`'s name of the template's startup snapshot.
pub const STARTUP: &str = "startup";
/// `--from-snapshot`'s name of a checkpoint the level takes itself.
pub const TAKE: &str = "take";

/// What a level restores: `--from-snapshot`, else the level's own: the snapshot level restores
/// the template's startup snapshot, the fanout level a checkpoint it takes.
pub fn snapshot_choice(args: &LevelArgs) -> &str {
    args.from_snapshot
        .as_deref()
        .unwrap_or(if args.level == Level::Fanout {
            TAKE
        } else {
            STARTUP
        })
}

/// The restore source of the level's snapshot. A checkpoint the level takes is built outside the
/// spans: a guest of the template booted at the run's shape, its snapshot taken (timed apart as
/// `build`), the guest deleted; the snapshot must answer an artifact.
async fn snapshot_source(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<Value> {
    let choice = snapshot_choice(args);
    if choice != TAKE {
        if choice != STARTUP {
            report.snapshot = Some(choice.to_owned());
        }
        return Ok(restore_source(&args.template, choice));
    }
    let source = node
        .create(&request(args, boot_source(args), "never")?)
        .await?;
    let started = Instant::now();
    let taken = node.snapshot(&source.id).await;
    let took = started.elapsed();
    node.delete(&source.id).await?;
    let artifact = taken?;
    if artifact.is_empty() {
        return NodeSnafu {
            what: "the level's checkpoint",
            reason: "the snapshot answered no artifact",
        }
        .fail();
    }
    report
        .populations
        .insert("build".to_owned(), Population::of(&[took]));
    report.snapshot = Some(artifact.clone());
    Ok(restore_source(&args.template, &artifact))
}

/// Restores of the level's snapshot, each served from it: sequential, or a closed-loop burst of
/// `--samples` kept `--concurrency` deep.
async fn snapshot(
    node: &Node,
    args: &LevelArgs,
    read_named: bool,
    report: &mut LevelReport,
) -> Result<()> {
    let source = snapshot_source(node, args, report).await?;
    let request = request(args, source, "never")?;
    if args.concurrency > 1 {
        return burst_level(node, args, &request, "snapshot", report).await;
    }
    sequential(node, args, &request, "snapshot", read_named, report).await
}

/// A closed-loop burst of `--samples` creates by `request` kept `--concurrency` deep, each served
/// `way`, after `--warmup` unmeasured ones. A burst reads no phases of a single create.
async fn burst_level(
    node: &Node,
    args: &LevelArgs,
    request: &CreateSandboxRequest,
    way: &'static str,
    report: &mut LevelReport,
) -> Result<()> {
    for _ in 0..args.warmup {
        let created = node.create(request).await?;
        node.delete(&created.id).await?;
        expect_served(&created, way)?;
    }
    let samples = u64::from(args.samples());
    let pool = if node.reads_metrics() {
        stock::pool_available(&node.metrics().await?)
    } else {
        None
    };
    if let Some(ready) = pool
        && samples as f64 <= ready
    {
        report.notes.push(format!(
            "the burst's {samples} samples fit in the process pool's {ready} ready processes: it measured the stock, not its refill"
        ));
    }
    report
        .notes
        .push("a burst: its phases come from no single create".to_owned());
    let (spans, offsets) = burst(node, request, samples, args.concurrency, way).await?;
    let mut figures = burst_figures(samples, args.concurrency, &offsets);
    figures.pool_available_at_start = pool;
    report.rate_per_sec = figures.rate_per_sec;
    report.burst = Some(figures);
    report
        .served_from
        .insert(way.to_owned(), spans.len() as u64);
    report
        .populations
        .insert("create".to_owned(), Population::of(&spans));
    Ok(())
}

/// A burst's figures from its completions, each its offset from the burst's start. The window
/// opens at the first completion and closes at the last; the rate is the completions after the
/// first over it.
pub fn burst_figures(samples: u64, concurrency: u32, completions: &[Duration]) -> BurstFigures {
    let first = completions.iter().min().copied();
    let last = completions.iter().max().copied();
    let window = match (first, last) {
        (Some(first), Some(last)) => last.saturating_sub(first),
        _ => Duration::ZERO,
    };
    let rate = (completions.len() > 1 && !window.is_zero())
        .then(|| (completions.len() - 1) as f64 / window.as_secs_f64());
    BurstFigures {
        samples,
        concurrency,
        window_ms: window.as_secs_f64() * 1000.0,
        wall_ms: last.unwrap_or_default().as_secs_f64() * 1000.0,
        rate_per_sec: rate,
        pool_available_at_start: None,
    }
}

/// `total` creates kept `depth` deep, closed loop: each worker creates, deletes, then sends the
/// next. A completion is a create and its kill both answered. The first error stops every worker
/// after its create in flight and its delete, then fails the burst. Answers each create's span
/// and each completion's offset from the burst's start.
async fn burst(
    node: &Node,
    request: &CreateSandboxRequest,
    total: u64,
    depth: u32,
    way: &'static str,
) -> Result<(Vec<Duration>, Vec<Duration>)> {
    let next = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let started = Instant::now();
    let mut workers = JoinSet::new();
    for _ in 0..depth {
        let node = node.clone();
        let next = next.clone();
        let stop = stop.clone();
        let request = request.clone();
        workers.spawn(async move {
            let mut done: Vec<(Duration, Duration)> = Vec::new();
            loop {
                if stop.load(Ordering::Acquire) || next.fetch_add(1, Ordering::AcqRel) >= total {
                    return Ok::<_, LevelsError>(done);
                }
                let outcome = async {
                    let created = node.create(&request).await?;
                    node.delete(&created.id).await?;
                    expect_served(&created, way)?;
                    Ok::<_, LevelsError>(created.span)
                }
                .await;
                match outcome {
                    Ok(span) => done.push((span, started.elapsed())),
                    Err(error) => {
                        stop.store(true, Ordering::Release);
                        return Err(error);
                    }
                }
            }
        });
    }
    let mut spans = Vec::new();
    let mut offsets = Vec::new();
    let mut failed = None;
    while let Some(joined) = workers.join_next().await {
        match joined {
            Ok(Ok(done)) => {
                for (span, offset) in done {
                    spans.push(span);
                    offsets.push(offset);
                }
            }
            Ok(Err(error)) => failed = failed.or(Some(error)),
            Err(error) => {
                failed = failed.or(Some(
                    NodeSnafu {
                        what: "a burst's worker",
                        reason: error.to_string(),
                    }
                    .build(),
                ));
            }
        }
    }
    match failed {
        Some(error) => Err(error),
        None => Ok((spans, offsets)),
    }
}

/// The warm profile of the run's source and depth.
fn warm_profile(args: &LevelArgs) -> Result<WarmProfileRequest> {
    let source = match args.warm_source.as_str() {
        "startup" => json!({"kind": "restore", "template": args.template}),
        _ => boot_source(args),
    };
    let mut profile = json!({"source": source, "count": args.pool_size});
    if args.paired_network {
        profile["network"] = crate::levels::node::native_network();
    }
    serde_json::from_value(profile.clone()).map_err(|error| {
        UsageSnafu {
            message: format!("the warm profile {profile}: {error}"),
        }
        .build()
    })
}

/// The source a take names: the warm profile's own, so the stock it built serves it.
pub fn take_source(args: &LevelArgs) -> Value {
    match args.warm_source.as_str() {
        "startup" => restore_source(&args.template, STARTUP),
        _ => boot_source(args),
    }
}

/// Takes of the warm stock: each round builds `--pool-size` outside the spans, timed apart, then
/// takes them; a take the stock did not serve aborts the run.
async fn warm(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    node.set_warm_profile(&args.warm_profile, &warm_profile(args)?)
        .await?;
    let take = request(args, take_source(args), "prefer")?;
    let bound = Duration::from_secs(args.pool_wait_secs);
    let total = args.warmup + args.samples();
    let mut builds = Vec::new();
    let mut spans = Vec::new();
    let mut scraped = Scraped::default();
    let mut taken = 0u32;
    let outcome = async {
        while taken < total {
            builds.push(
                stock::wait_warm(node, &args.warm_profile, u64::from(args.pool_size), bound)
                    .await?,
            );
            for _ in 0..args.pool_size {
                if taken >= total {
                    break;
                }
                let created = if taken >= args.warmup {
                    measured_create(node, &take, &[], false, &mut scraped, report).await?
                } else {
                    node.create(&take).await?
                };
                node.delete(&created.id).await?;
                expect_served(&created, "warm")?;
                if taken >= args.warmup {
                    served(report, &created);
                    spans.push(created.span);
                }
                taken += 1;
            }
        }
        Ok::<(), LevelsError>(())
    }
    .await;
    node.delete_warm_profile(&args.warm_profile).await;
    outcome?;
    report.notes.push(REFILL_NOTE.to_owned());
    report
        .populations
        .insert("build".to_owned(), Population::of(&builds));
    report
        .populations
        .insert("create".to_owned(), Population::of(&spans));
    Ok(())
}

/// The one guest of a level, `--sandbox` or one booted for it, and whether it was booted here.
pub(crate) async fn one_guest(node: &Node, args: &LevelArgs) -> Result<(SandboxId, bool)> {
    match &args.sandbox {
        Some(id) => {
            let id = SandboxId::parse(id).map_err(|error| {
                UsageSnafu {
                    message: format!("--sandbox {id}: {error}"),
                }
                .build()
            })?;
            Ok((id, false))
        }
        None => {
            let request = request(args, boot_source(args), "never")?;
            Ok((node.create(&request).await?.id, true))
        }
    }
}

/// Execs in one guest: `--sandbox`, else one booted for the level.
async fn exec(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let (id, created) = one_guest(node, args).await?;
    let mut request = exec_request(&args.exec_argv, args.sandbox_user.as_deref());
    if args.level == Level::SandboxedExec {
        request.run_as.get_or_insert_with(|| RunAs::User {
            name: SANDBOXED_USER.to_owned(),
        });
        let options = SandboxOptions::new(SANDBOXED_BOUND);
        request.confinement = Some(Confinement::Sandbox(options));
    }
    let mut spans = Vec::new();
    let outcome = async {
        for round in 0..args.warmup + args.samples() {
            let span = node.run(&id, &request).await?;
            if round >= args.warmup {
                spans.push(span);
            }
        }
        Ok::<(), LevelsError>(())
    }
    .await;
    if created {
        node.delete(&id).await?;
    }
    outcome?;
    report
        .populations
        .insert("exec".to_owned(), Population::of(&spans));
    Ok(())
}

/// `n` creates sent at once: the time from the first send to the last answer, what was created,
/// and the first failure. Nothing is deleted.
async fn send_batch(
    node: &Node,
    request: &CreateSandboxRequest,
    n: u32,
) -> (Duration, Vec<Created>, Option<LevelsError>) {
    let started = Instant::now();
    let mut creates = JoinSet::new();
    for _ in 0..n {
        let node = node.clone();
        let request = request.clone();
        creates.spawn(async move { node.create(&request).await });
    }
    let mut created = Vec::new();
    let mut failed = None;
    while let Some(joined) = creates.join_next().await {
        match joined {
            Ok(Ok(one)) => created.push(one),
            Ok(Err(error)) => failed = failed.or(Some(error)),
            Err(error) => {
                failed = failed.or(Some(
                    NodeSnafu {
                        what: "a batch's create",
                        reason: error.to_string(),
                    }
                    .build(),
                ));
            }
        }
    }
    (started.elapsed(), created, failed)
}

/// Deletes every sandbox of `created`; answers the first failure, after trying them all.
async fn delete_all(node: &Node, created: &[Created]) -> Result<()> {
    let mut failed = None;
    for one in created {
        if let Err(error) = node.delete(&one.id).await {
            failed = failed.or(Some(error));
        }
    }
    match failed {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Synchronous batches of `--batch-size` creates of the template sent at once: `--warmup`
/// unmeasured batches, then the measured ones, each deleted after it answered. A batch's time is
/// from its first send to its last answer; the rate is the measured sandboxes over the measured
/// batches' time.
async fn supply(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let request = request(args, boot_source(args), "never")?;
    let batch = args.batch();
    let mut walls = Vec::new();
    let mut spans = Vec::new();
    for round in 0..args.warmup + args.samples() {
        let (wall, created, failed) = send_batch(node, &request, batch).await;
        delete_all(node, &created).await?;
        if let Some(error) = failed {
            return Err(error);
        }
        for one in &created {
            expect_served(one, "template")?;
        }
        if round >= args.warmup {
            for one in &created {
                served(report, one);
                spans.push(one.span);
            }
            walls.push(wall);
        }
    }
    report.rate_per_sec = supply_rate(spans.len(), &walls);
    report
        .populations
        .insert("batch".to_owned(), Population::of(&walls));
    report
        .populations
        .insert("create".to_owned(), Population::of(&spans));
    Ok(())
}

/// Sandboxes a second of synchronous batches: the sandboxes over the batches' summed time.
pub fn supply_rate(sandboxes: usize, walls: &[Duration]) -> Option<f64> {
    let time: Duration = walls.iter().sum();
    (sandboxes > 0 && !time.is_zero()).then(|| sandboxes as f64 / time.as_secs_f64())
}

/// The host's available memory each sandbox of a batch gave up: the reading before it less the
/// reading once it idled, over its sandboxes.
pub fn per_sandbox_bytes(before: u64, after: u64, sandboxes: usize) -> i64 {
    let given = i128::from(before) - i128::from(after);
    let each = given / i128::try_from(sandboxes.max(1)).unwrap_or(1);
    i64::try_from(each).unwrap_or(if each < 0 { i64::MIN } else { i64::MAX })
}

/// The nearest-rank p50 of `values`; 0 for none.
pub fn p50(values: &[i64]) -> i64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    match sorted.len() {
        0 => 0,
        len => sorted[len.div_ceil(2) - 1],
    }
}

/// The host's `MemAvailable`, or the run's failure naming the step.
fn mem_available(step: &str) -> Result<u64> {
    host::mem_available().ok_or_else(|| {
        NodeSnafu {
            what: format!("the density level's reading {step}"),
            reason: "the host has no /proc/meminfo MemAvailable: the density level runs on the node's own host",
        }
        .build()
    })
}

/// What the VMMs of the node of `cgroup` are charged for: the sum of their leaves.
fn leaves_bytes(cgroup: &Path) -> Result<u64> {
    let vms = cgroup.join("vms");
    let leaves = std::fs::read_dir(&vms).context(ReadFileSnafu { path: &vms })?;
    Ok(leaves
        .flatten()
        .filter_map(|leaf| std::fs::read_to_string(leaf.path().join("memory.current")).ok())
        .filter_map(|text| text.trim().parse::<u64>().ok())
        .sum())
}

/// The host's available memory each idle sandbox gives up: `--warmup` unmeasured batches, then
/// the measured ones. Each batch: `--density-settle-secs` of sleep, a reading of `MemAvailable`,
/// `--batch-size` creates at once (the batch time), `--density-settle-secs` of idle, a second
/// reading, the deletes. The report holds each measured batch's figure and their p50, and the same
/// of the VMMs' leaves where `--cgroup` names the node's group.
async fn density(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let (source, way) = match args.density_start {
        DensityStart::Boot => (boot_source(args), "template"),
        DensityStart::Restore => {
            let admin = secret(
                args.admin_token.as_deref(),
                args.admin_token_file.as_deref(),
            )?
            .unwrap_or_default();
            let template = &args.template;
            build_startup(&args.endpoint, &admin, template, args.vcpus, args.mem_mib).await?;
            (restore_source(template, STARTUP), "snapshot")
        }
    };
    let request = request(args, source, "never")?;
    let cgroup = args.cgroup.as_deref();
    let mut leaf_figures = Vec::new();
    let batch = args.batch();
    let settle = Duration::from_secs(args.density_settle_secs);
    let mut figures = Vec::new();
    let mut walls = Vec::new();
    let mut spans = Vec::new();
    for round in 0..args.warmup + args.samples() {
        tokio::time::sleep(settle).await;
        let before = mem_available("before a batch")?;
        let leaves_before = cgroup.map(leaves_bytes).transpose()?;
        let (wall, created, failed) = send_batch(node, &request, batch).await;
        if let Some(error) = failed {
            delete_all(node, &created).await?;
            return Err(error);
        }
        tokio::time::sleep(settle).await;
        let after = mem_available("after a batch idled");
        let leaves = cgroup.map(leaves_bytes).transpose();
        delete_all(node, &created).await?;
        let (after, leaves) = (after?, leaves?);
        for one in &created {
            expect_served(one, way)?;
        }
        if round >= args.warmup {
            figures.push(per_sandbox_bytes(before, after, created.len()));
            if let Some((before, after)) = leaves_before.zip(leaves) {
                // What the leaves hold grows where the available memory falls.
                leaf_figures.push(per_sandbox_bytes(after, before, created.len()));
            }
            walls.push(wall);
            for one in &created {
                served(report, one);
                spans.push(one.span);
            }
        }
    }
    report.density = Some(DensityFigures {
        batch_size: batch,
        start: args.density_start,
        leaf_p50_bytes: (!leaf_figures.is_empty()).then(|| p50(&leaf_figures)),
        leaf_bytes: leaf_figures,
        p50_bytes: p50(&figures),
        per_sandbox_bytes: figures,
        counts: args.density_counts(),
    });
    report
        .populations
        .insert("batch".to_owned(), Population::of(&walls));
    report
        .populations
        .insert("create".to_owned(), Population::of(&spans));
    Ok(())
}

/// The arrival level's name of a rate: `25` for 25.0, `2.5` for 2.5.
pub fn rate_name(rate: f64) -> String {
    format!("{rate}")
}

/// Takes of the warm stock at each of `--arrival-rates` a second, open loop: before each rate
/// the stock of `--pool-size` is waited for (within `--pool-wait-secs`), then `--samples` takes
/// are sent on the rate's clock, each deleted once it answers. A take the stock could not serve
/// is answered by another way and counted by it; a failed take aborts the run.
async fn arrival(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let rates = args
        .rates()
        .map_err(|message| UsageSnafu { message }.build())?;
    node.set_warm_profile(&args.warm_profile, &warm_profile(args)?)
        .await?;
    let take = request(args, take_source(args), "prefer")?;
    let bound = Duration::from_secs(args.pool_wait_secs);
    let outcome = async {
        for rate in rates {
            stock::wait_warm(node, &args.warm_profile, u64::from(args.pool_size), bound).await?;
            let before = node.metrics().await?;
            let (spans, served_from, elapsed) = offered(node, &take, rate, args.samples()).await?;
            let after = node.metrics().await?;
            let moved = metrics::WARM_TAKES
                .iter()
                .map(|family| {
                    (
                        (*family).to_owned(),
                        metrics::delta(&before, &after, family, None),
                    )
                })
                .collect();
            let answered = (!elapsed.is_zero()).then(|| spans.len() as f64 / elapsed.as_secs_f64());
            report.rate_per_sec = answered;
            report.rates.insert(
                rate_name(rate),
                RateFigures {
                    offered_per_sec: rate,
                    answered_per_sec: answered.unwrap_or(0.0),
                    served_from,
                    moved,
                },
            );
            report
                .populations
                .insert(format!("take_{}", rate_name(rate)), Population::of(&spans));
        }
        Ok::<(), LevelsError>(())
    }
    .await;
    node.delete_warm_profile(&args.warm_profile).await;
    outcome?;
    report.notes.push(REFILL_NOTE.to_owned());
    Ok(())
}

/// `samples` takes sent `1 / rate` apart from one start, each deleted once it answered: their
/// spans, how they were served, and the time from the start to the last answer.
async fn offered(
    node: &Node,
    take: &CreateSandboxRequest,
    rate: f64,
    samples: u32,
) -> Result<(Vec<Duration>, BTreeMap<String, u64>, Duration)> {
    let gap = Duration::try_from_secs_f64(1.0 / rate).map_err(|error| {
        UsageSnafu {
            message: format!("--arrival-rates entry {rate}: {error}"),
        }
        .build()
    })?;
    let stop = Arc::new(AtomicBool::new(false));
    let started = Instant::now();
    let mut takes = JoinSet::new();
    for n in 0..samples {
        let at = started + gap.mul_f64(f64::from(n));
        let node = node.clone();
        let take = take.clone();
        let stop = stop.clone();
        takes.spawn(async move {
            tokio::time::sleep_until(at.into()).await;
            if stop.load(Ordering::Acquire) {
                return Ok(None);
            }
            let outcome = async {
                let created = node.create(&take).await?;
                node.delete(&created.id).await?;
                Ok::<_, LevelsError>(created)
            }
            .await;
            if outcome.is_err() {
                stop.store(true, Ordering::Release);
            }
            outcome.map(Some)
        });
    }
    let mut spans = Vec::new();
    let mut served_from = BTreeMap::new();
    let mut failed = None;
    while let Some(joined) = takes.join_next().await {
        match joined {
            Ok(Ok(Some(created))) => {
                spans.push(created.span);
                *served_from.entry(created.served_from).or_insert(0) += 1;
            }
            Ok(Ok(None)) => {}
            Ok(Err(error)) => failed = failed.or(Some(error)),
            Err(error) => {
                failed = failed.or(Some(
                    NodeSnafu {
                        what: "an arrival take",
                        reason: error.to_string(),
                    }
                    .build(),
                ));
            }
        }
    }
    let elapsed = started.elapsed();
    match failed {
        Some(error) => Err(error),
        None => Ok((spans, served_from, elapsed)),
    }
}

/// Restores of the level's snapshot up to `--samples`, none torn down until all are built: each
/// timed and served from the snapshot; then every one deleted.
async fn fanout(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let source = snapshot_source(node, args, report).await?;
    let request = request(args, source, "never")?;
    for _ in 0..args.warmup {
        let created = node.create(&request).await?;
        node.delete(&created.id).await?;
        expect_served(&created, "snapshot")?;
    }
    let mut held: Vec<Created> = Vec::new();
    let outcome = async {
        for _ in 0..args.samples() {
            let created = node.create(&request).await?;
            held.push(created.clone());
            expect_served(&created, "snapshot")?;
        }
        Ok::<(), LevelsError>(())
    }
    .await;
    let deleted = delete_all(node, &held).await;
    outcome?;
    deleted?;
    for created in &held {
        served(report, created);
    }
    let spans: Vec<Duration> = held.iter().map(|created| created.span).collect();
    report
        .populations
        .insert("create".to_owned(), Population::of(&spans));
    Ok(())
}

/// The creates of `--origin-template` kept `--origin-concurrency` in flight beside the level.
struct Origin {
    stop: Arc<AtomicBool>,
    /// The node as these creates use it: they are counted apart from the level's.
    node: Node,
    workers: JoinSet<()>,
}

impl Origin {
    fn start(node: &Node, args: &LevelArgs) -> Result<Origin> {
        let stop = Arc::new(AtomicBool::new(false));
        let node = node.counted_apart();
        let mut workers = JoinSet::new();
        if let (Some(template), true) = (&args.origin_template, args.origin_concurrency > 0) {
            let source = json!({"kind": "boot", "template": template, "vcpus": args.vcpus, "mem_mib": args.mem_mib});
            let request = request(args, source, "never")?;
            for _ in 0..args.origin_concurrency {
                let node = node.clone();
                let request = request.clone();
                let stop = stop.clone();
                workers.spawn(async move {
                    while !stop.load(Ordering::Acquire) {
                        match node.create(&request).await {
                            Ok(created) => {
                                let _ = node.delete(&created.id).await;
                            }
                            Err(_) => {
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                        }
                    }
                });
            }
        }
        Ok(Origin {
            stop,
            node,
            workers,
        })
    }

    /// Stops the creates beside the level; answers what they came to, where any ran.
    async fn stop(mut self) -> Option<CreateCounts> {
        if self.workers.is_empty() {
            return None;
        }
        self.stop.store(true, Ordering::Release);
        while self.workers.join_next().await.is_some() {}
        Some(self.node.creates())
    }
}

/// The pool attributions a report names, in the order the reference lists them.
pub const POOL_SERVED: [PoolServed; 5] = [
    PoolServed::Hit,
    PoolServed::Miss,
    PoolServed::Mixed,
    PoolServed::Unattributed,
    PoolServed::Unread,
];

#[cfg(test)]
#[path = "run.test.rs"]
mod tests;
