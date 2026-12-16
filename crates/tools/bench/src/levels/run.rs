//! The run of one level against the node, and the report it makes.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_sdk::SandboxId;
use agentrun_sdk::models::{CreateSandboxRequest, WarmProfileRequest};
use serde_json::{Value, json};
use snafu::ResultExt as _;
use tokio::task::JoinSet;

use crate::authority::{Authority, Conditions, decide};
use crate::host::{self, Host, Pressure};
use crate::levels::args::{Level, LevelArgs};
use crate::levels::error::{NodeSnafu, ReadFileSnafu, Result, UsageSnafu};
use crate::levels::metrics;
use crate::levels::node::{Created, Node, create_request};
use crate::levels::report::{LevelReport, Population};
use crate::levels::stock;

/// Runs the level `args` names and answers its report.
pub fn run(args: &LevelArgs) -> Result<LevelReport> {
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
    runtime.block_on(run_level(args, &token, control))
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

async fn run_level(args: &LevelArgs, token: &str, control: Option<String>) -> Result<LevelReport> {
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
    if node
        .metrics()
        .await
        .map(|scrape| scrape.is_empty())
        .unwrap_or(true)
    {
        report
            .notes
            .push("no control bearer: no phases, counters or stocks are read".to_owned());
    }
    let first = node.metrics().await?;
    report.stocks_at_start = stock::stocks(&first);
    let others_at_start = other_benches();
    let pressure_at_start = Pressure::read();
    let started = Instant::now();
    let origin = Origin::start(&node, args)?;
    let outcome = match args.level {
        Level::Template => template(&node, args, &mut report).await,
        Level::Snapshot => snapshot(&node, args, &mut report).await,
        Level::Warm => warm(&node, args, &mut report).await,
        Level::Exec => exec(&node, args, &mut report).await,
        Level::Supply => supply(&node, args, &mut report).await,
        Level::Density => density(&node, args, &mut report).await,
        Level::Arrival => arrival(&node, args, &mut report).await,
    };
    let origin_failures = origin.stop().await;
    outcome?;
    if origin_failures > 0 {
        report.notes.push(format!(
            "{origin_failures} create(s) of --origin-template failed beside the level"
        ));
    }
    report.wall_ms = started.elapsed().as_secs_f64() * 1000.0;
    let last = node.metrics().await?;
    report.moved = metrics::moved(&first, &last);
    let pressure_at_end = Pressure::read();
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
        stall_within_baseline: None,
        other_runs_seen: others.is_none_or(|(start, end)| start + end > 0),
    });
    host.shared = decision.authority != Authority::Exclusive;
    report.authority = decision.authority.as_str().to_owned();
    report.authority_reasons = decision
        .reasons
        .iter()
        .map(|reason| (*reason).to_owned())
        .collect();
    Ok(report)
}

/// The boot of `--template` at the run's shape.
fn boot_source(args: &LevelArgs) -> Value {
    json!({"kind": "boot", "template": args.template, "vcpus": args.vcpus, "mem_mib": args.mem_mib})
}

fn request(args: &LevelArgs, source: Value, warm: &str) -> Result<CreateSandboxRequest> {
    create_request(source, warm, args.paired_network, &args.toolkit_mounts)
}

fn served(report: &mut LevelReport, created: &Created) {
    *report
        .served_from
        .entry(created.served_from.clone())
        .or_insert(0) += 1;
}

/// One create alone, between two scrapes: its phases.
async fn create_alone(
    node: &Node,
    request: &CreateSandboxRequest,
    report: &mut LevelReport,
) -> Result<Created> {
    let before = node.metrics().await?;
    let created = node.create(request).await?;
    let after = node.metrics().await?;
    report.phases = metrics::phases(&before, &after);
    Ok(created)
}

/// Fails a create the level's way did not serve.
fn expect_served(created: &Created, way: &str) -> Result<()> {
    if created.served_from == way {
        Ok(())
    } else {
        NodeSnafu {
            what: format!("a create of the level's {way}"),
            reason: format!("served from `{}`", created.served_from),
        }
        .fail()
    }
}

/// Sequential creates by `request`, each served `way`: `--warmup` unmeasured, then `--samples`
/// measured, each deleted outside its span; the first measured one alone gives the phases.
async fn sequential(
    node: &Node,
    args: &LevelArgs,
    request: &CreateSandboxRequest,
    way: &str,
    report: &mut LevelReport,
) -> Result<()> {
    let mut spans = Vec::with_capacity(args.samples as usize);
    for round in 0..args.warmup + args.samples {
        let created = if round == args.warmup {
            create_alone(node, request, report).await?
        } else {
            node.create(request).await?
        };
        node.delete(&created.id).await?;
        expect_served(&created, way)?;
        if round >= args.warmup {
            served(report, &created);
            spans.push(created.span);
        }
    }
    report
        .populations
        .insert("create".to_owned(), Population::of(&spans));
    Ok(())
}

async fn template(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let request = request(args, boot_source(args), "never")?;
    sequential(node, args, &request, "template", report).await
}

/// A restore of `--from-snapshot`, else of the template's startup snapshot.
fn restore_source(args: &LevelArgs) -> Value {
    match &args.from_snapshot {
        Some(snapshot) => {
            json!({"kind": "restore", "from": {"kind": "snapshot", "snapshot": snapshot}, "template": args.template})
        }
        None => json!({"kind": "restore", "from": {"kind": "startup"}, "template": args.template}),
    }
}

async fn snapshot(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let requests = vec![request(args, restore_source(args), "never")?];
    if args.concurrency == 1 {
        return sequential(node, args, &requests[0], "snapshot", report).await;
    }
    for _ in 0..args.warmup {
        let created = node.create(&requests[0]).await?;
        node.delete(&created.id).await?;
        expect_served(&created, "snapshot")?;
    }
    report
        .notes
        .push("a burst: its phases come from no single create".to_owned());
    let (spans, rate) = burst(node, &requests, args.samples, args.concurrency).await?;
    report.rate_per_sec = rate;
    report
        .served_from
        .insert("snapshot".to_owned(), spans.len() as u64);
    report
        .populations
        .insert("create".to_owned(), Population::of(&spans));
    Ok(())
}

/// `total` creates kept `depth` deep, each deleted once it answers; the requests taken in turn.
/// The rate window opens at the first completion after the burst's start and closes at the
/// last; the rate is the completions after the first over it.
async fn burst(
    node: &Node,
    requests: &[CreateSandboxRequest],
    total: u32,
    depth: u32,
) -> Result<(Vec<Duration>, Option<f64>)> {
    let next = Arc::new(AtomicU64::new(0));
    let requests: Arc<Vec<CreateSandboxRequest>> = Arc::new(requests.to_vec());
    let mut workers = JoinSet::new();
    for _ in 0..depth {
        let node = node.clone();
        let next = next.clone();
        let requests = requests.clone();
        workers.spawn(async move {
            let mut done: Vec<(Instant, Duration)> = Vec::new();
            loop {
                let n = next.fetch_add(1, Ordering::AcqRel);
                if n >= u64::from(total) {
                    return Ok::<_, crate::levels::error::LevelsError>(done);
                }
                let request = &requests[n as usize % requests.len()];
                let created = node.create(request).await?;
                done.push((Instant::now(), created.span));
                node.delete(&created.id).await?;
            }
        });
    }
    let mut completions: Vec<(Instant, Duration)> = Vec::new();
    while let Some(joined) = workers.join_next().await {
        let done = joined.map_err(|error| {
            NodeSnafu {
                what: "a burst's worker",
                reason: error.to_string(),
            }
            .build()
        })??;
        completions.extend(done);
    }
    completions.sort_by_key(|(at, _)| *at);
    let rate = match (completions.first(), completions.last()) {
        (Some((first, _)), Some((last, _))) if completions.len() > 1 && last > first => {
            Some((completions.len() - 1) as f64 / last.duration_since(*first).as_secs_f64())
        }
        _ => None,
    };
    Ok((
        completions.into_iter().map(|(_, span)| span).collect(),
        rate,
    ))
}

/// The warm profile of the run's source and depth.
fn warm_profile(args: &LevelArgs) -> Result<WarmProfileRequest> {
    let source = match args.warm_source.as_str() {
        "startup" => {
            json!({"kind": "restore", "from": {"kind": "startup"}, "template": args.template})
        }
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

/// Takes of the warm stock: each round builds `--pool-size` outside the spans, timed apart, then
/// takes them; a take the stock did not serve aborts the run.
async fn warm(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    node.set_warm_profile(&args.warm_profile, &warm_profile(args)?)
        .await?;
    let take = request(args, boot_source(args), "prefer")?;
    let bound = Duration::from_secs(args.pool_wait_secs);
    let mut builds = Vec::new();
    let mut spans = Vec::new();
    let mut taken = 0u32;
    let outcome = async {
        while taken < args.warmup + args.samples {
            builds.push(
                stock::wait_warm(node, &args.warm_profile, u64::from(args.pool_size), bound)
                    .await?,
            );
            for _ in 0..args.pool_size {
                if taken >= args.warmup + args.samples {
                    break;
                }
                let created = if taken == args.warmup {
                    create_alone(node, &take, report).await?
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
        Ok(())
    }
    .await;
    node.delete_warm_profile(&args.warm_profile).await;
    outcome?;
    report
        .populations
        .insert("build".to_owned(), Population::of(&builds));
    report
        .populations
        .insert("create".to_owned(), Population::of(&spans));
    Ok(())
}

/// Execs in one guest: `--sandbox`, else one booted for the level.
async fn exec(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let (id, created) = match &args.sandbox {
        Some(id) => (
            SandboxId::parse(id).map_err(|error| {
                UsageSnafu {
                    message: format!("--sandbox {id}: {error}"),
                }
                .build()
            })?,
            false,
        ),
        None => (
            node.create(&request(args, boot_source(args), "never")?)
                .await?
                .id,
            true,
        ),
    };
    let mut spans = Vec::new();
    let outcome = async {
        for round in 0..args.warmup + args.samples {
            let span = node
                .exec(&id, &args.exec_argv, args.sandbox_user.as_deref())
                .await?;
            if round >= args.warmup {
                spans.push(span);
            }
        }
        Ok(())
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

/// The stock's supply: each round takes `--pool-size` as fast as they answer, then times the
/// refill to full.
async fn supply(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    node.set_warm_profile(&args.warm_profile, &warm_profile(args)?)
        .await?;
    let take = request(args, boot_source(args), "prefer")?;
    let bound = Duration::from_secs(args.pool_wait_secs);
    let full = u64::from(args.pool_size);
    let mut refills = Vec::new();
    let outcome = async {
        stock::wait_warm(node, &args.warm_profile, full, bound).await?;
        for round in 0..args.warmup + args.samples {
            let mut ids = Vec::new();
            for _ in 0..args.pool_size {
                ids.push(node.create(&take).await?.id);
            }
            let refill = stock::wait_warm(node, &args.warm_profile, full, bound).await?;
            for id in &ids {
                node.delete(id).await?;
            }
            if round >= args.warmup {
                refills.push(refill);
            }
        }
        Ok(())
    }
    .await;
    node.delete_warm_profile(&args.warm_profile).await;
    outcome?;
    report
        .populations
        .insert("refill".to_owned(), Population::of(&refills));
    Ok(())
}

/// Batches of `--batch-size` creates at once: `--warmup` unmeasured batches, then one measured;
/// `--density-settle-secs` before each batch. The batch time is its slowest create's answer.
async fn density(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let request = request(args, boot_source(args), "never")?;
    let settle = Duration::from_secs(args.density_settle_secs);
    for batch in 0..=args.warmup {
        tokio::time::sleep(settle).await;
        let started = Instant::now();
        let mut creates = JoinSet::new();
        for _ in 0..args.batch_size {
            let node = node.clone();
            let request = request.clone();
            creates.spawn(async move { node.create(&request).await });
        }
        let mut created: Vec<Created> = Vec::new();
        let mut failed = None;
        while let Some(joined) = creates.join_next().await {
            match joined {
                Ok(Ok(one)) => created.push(one),
                Ok(Err(error)) => failed = failed.or(Some(error)),
                Err(error) => {
                    failed = failed.or(Some(
                        NodeSnafu {
                            what: "a density create",
                            reason: error.to_string(),
                        }
                        .build(),
                    ));
                }
            }
        }
        let batch_time = started.elapsed();
        for one in &created {
            node.delete(&one.id).await?;
        }
        if let Some(error) = failed {
            return Err(error);
        }
        if batch == args.warmup {
            for one in &created {
                served(report, one);
            }
            let spans: Vec<Duration> = created.iter().map(|one| one.span).collect();
            report
                .populations
                .insert("create".to_owned(), Population::of(&spans));
            report
                .populations
                .insert("batch".to_owned(), Population::of(&[batch_time]));
        }
    }
    Ok(())
}

/// Creates sent at each of `--arrival-rates` a second, open loop: `--samples` at each rate, each
/// deleted once it answers. The rate reported is the last rate's achieved one.
async fn arrival(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let request = request(args, boot_source(args), "never")?;
    let rates = args
        .rates()
        .map_err(|message| UsageSnafu { message }.build())?;
    for rate in rates {
        let gap = Duration::from_secs_f64(1.0 / rate);
        let started = Instant::now();
        let mut creates = JoinSet::new();
        for n in 0..args.samples {
            let at = started + gap.mul_f64(f64::from(n));
            let node = node.clone();
            let request = request.clone();
            creates.spawn(async move {
                tokio::time::sleep_until(at.into()).await;
                let created = node.create(&request).await?;
                node.delete(&created.id).await?;
                Ok::<_, crate::levels::error::LevelsError>(created.span)
            });
        }
        let mut spans = Vec::new();
        while let Some(joined) = creates.join_next().await {
            spans.push(joined.map_err(|error| {
                NodeSnafu {
                    what: "an arrival create",
                    reason: error.to_string(),
                }
                .build()
            })??);
        }
        let wall = started.elapsed().as_secs_f64();
        report.rate_per_sec = (wall > 0.0).then(|| spans.len() as f64 / wall);
        report
            .populations
            .insert(format!("rate_{rate}"), Population::of(&spans));
    }
    Ok(())
}

/// The creates of `--origin-template` kept `--origin-concurrency` in flight beside the level.
struct Origin {
    stop: Arc<AtomicBool>,
    failures: Arc<AtomicU64>,
    workers: JoinSet<()>,
}

impl Origin {
    fn start(node: &Node, args: &LevelArgs) -> Result<Origin> {
        let stop = Arc::new(AtomicBool::new(false));
        let failures = Arc::new(AtomicU64::new(0));
        let mut workers = JoinSet::new();
        if let (Some(template), true) = (&args.origin_template, args.origin_concurrency > 0) {
            let source = json!({"kind": "boot", "template": template, "vcpus": args.vcpus, "mem_mib": args.mem_mib});
            let request = request(args, source, "never")?;
            for _ in 0..args.origin_concurrency {
                let node = node.clone();
                let request = request.clone();
                let stop = stop.clone();
                let failures = failures.clone();
                workers.spawn(async move {
                    while !stop.load(Ordering::Acquire) {
                        match node.create(&request).await {
                            Ok(created) => {
                                let _ = node.delete(&created.id).await;
                            }
                            Err(_) => {
                                failures.fetch_add(1, Ordering::AcqRel);
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                        }
                    }
                });
            }
        }
        Ok(Origin {
            stop,
            failures,
            workers,
        })
    }

    /// Stops the creates beside the level; answers how many failed.
    async fn stop(mut self) -> u64 {
        self.stop.store(true, Ordering::Release);
        while self.workers.join_next().await.is_some() {}
        self.failures.load(Ordering::Acquire)
    }
}
