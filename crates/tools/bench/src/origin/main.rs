//! `agentrun-bench-origin-restore`: the cold-cell bench. A producer node makes checkpoints of a
//! filled guest and publishes them to the origin; their heads are pushed to a consumer node; then
//! a burst of restores is sent at once, straight to the consumer's `:restore` route, over
//! connections opened before it. `restore_us` runs to each restore's answer. The report is JSON
//! (to `--output`, else standard output) and text (to standard error).
//!
//! Exit codes: 0 passed; 1 a restore, a read-back or a probe failed; 2 the flags were refused;
//! 3 the run failed before it had a number.

#![forbid(unsafe_code)]

use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_allocator as _;
use agentrun_bench::levels::report::Population;
use clap::Parser as _;
use snafu::ResultExt as _;

use agentrun_bench::origin::args::OriginArgs;
use agentrun_bench::origin::error::{
    EXIT_CHECK_FAILED, EXIT_FAILED, EXIT_PASSED, EXIT_USAGE, ReadFileSnafu, Result,
};
use agentrun_bench::origin::report::{self, BurstReport, OriginReport};
use agentrun_bench::origin::steps::{self, Endpoint};
use agentrun_bench::origin::{beside, metrics, placed, restart, sample};

fn main() -> ExitCode {
    let args = OriginArgs::parse();
    if let Err(message) = args.check() {
        eprintln!("agentrun-bench-origin-restore: {message}");
        return ExitCode::from(EXIT_USAGE);
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("agentrun-bench-origin-restore: the runtime: {error}");
            return ExitCode::from(EXIT_FAILED);
        }
    };
    let report = match runtime.block_on(run(Arc::new(args.clone()))) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("agentrun-bench-origin-restore: {error}\n{error:?}");
            return ExitCode::from(error.exit_code());
        }
    };
    eprintln!("{}", report::text(&report));
    let json = match serde_json::to_string_pretty(&report) {
        Ok(json) => json + "\n",
        Err(error) => {
            eprintln!("agentrun-bench-origin-restore: the report: {error}");
            return ExitCode::from(EXIT_FAILED);
        }
    };
    let written = match &args.output {
        Some(path) => {
            std::fs::write(path, &json).map_err(|error| format!("{}: {error}", path.display()))
        }
        None => std::io::stdout()
            .lock()
            .write_all(json.as_bytes())
            .map_err(|error| error.to_string()),
    };
    if let Err(error) = written {
        eprintln!("agentrun-bench-origin-restore: cannot write the report: {error}");
        return ExitCode::from(EXIT_FAILED);
    }
    let failed = report
        .bursts
        .iter()
        .any(|burst| burst.failed > 0 || burst.read_back_failed > 0)
        || report
            .restarts
            .iter()
            .any(|restart| restart.probes_failed > 0);
    ExitCode::from(if failed {
        EXIT_CHECK_FAILED
    } else {
        EXIT_PASSED
    })
}

/// A bearer read from its file.
fn token(path: Option<&Path>) -> Result<Option<String>> {
    path.map(|path| {
        std::fs::read_to_string(path)
            .map(|text| text.trim().to_owned())
            .context(ReadFileSnafu { path })
    })
    .transpose()
}

fn required(path: Option<&Path>, flag: &str) -> Result<String> {
    token(path)?.ok_or_else(|| {
        agentrun_bench::origin::error::UsageSnafu {
            message: format!("{flag} is required"),
        }
        .build()
    })
}

async fn run(args: Arc<OriginArgs>) -> Result<OriginReport> {
    let started = Instant::now();
    let within = Duration::from_secs(args.fill_wait_secs.max(60));
    let consumer_token = token(args.consumer_token_file.as_deref())?;
    let producer = Arc::new(Endpoint::new(
        "producer",
        &args.producer,
        required(
            args.producer_control_token_file.as_deref(),
            "--producer-control-token-file",
        )?,
        token(args.producer_token_file.as_deref())?.as_deref(),
        args.producer_instance.as_deref(),
        within,
    )?);
    let consumer = Arc::new(Endpoint::new(
        "consumer",
        &args.consumer,
        required(
            args.consumer_control_token_file.as_deref(),
            "--consumer-control-token-file",
        )?,
        consumer_token.as_deref(),
        args.consumer_instance.as_deref(),
        within,
    )?);
    let instance = consumer.instance.ok_or_else(|| {
        agentrun_bench::origin::error::UsageSnafu {
            message: "--consumer-instance is required",
        }
        .build()
    })?;
    let remote_metrics = agentrun_bench::levels::node::http_address(&args.consumer_remote_metrics)
        .map_err(|source| {
            agentrun_bench::origin::error::node("--consumer-remote-metrics", source)
        })?;
    let sources = sample::Sources {
        control: consumer.address,
        control_token: consumer.control.clone(),
        remote: remote_metrics,
        host_memory: args.host_memory,
        remote_cpu_command: args.remote_cpu_command.clone(),
    };
    let mut report = OriginReport {
        schema: report::SCHEMA,
        cell: args.cell.clone(),
        started_at: jiff::Timestamp::now().to_string(),
        arguments: serde_json::to_value(&*args).unwrap_or(serde_json::Value::Null),
        source_profile: args.source_profile.clone(),
        fetch_config: args
            .fetch_config
            .as_ref()
            .map(|path| path.display().to_string()),
        ..OriginReport::default()
    };
    report.notes.push(
        "a restore ends at its answer: the node answers once the guest is ready, so no read of its operation's disposition follows".to_owned(),
    );

    let checkpoints = steps::make_checkpoints(producer.clone(), args.clone()).await?;
    report.checkpoints = checkpoints
        .iter()
        .map(|checkpoint| checkpoint.report.clone())
        .collect();
    let mut extra_checkpoints = Vec::new();
    let outcome = measure(
        &args,
        &consumer,
        instance,
        remote_metrics,
        &sources,
        &checkpoints,
        &mut report,
        &mut extra_checkpoints,
    )
    .await;

    // Everything the run made ends, whatever the measurement's outcome: the sources first, then
    // the releases.
    for problem in steps::release(&producer, &checkpoints).await {
        report.notes.push(problem);
    }
    if !extra_checkpoints.is_empty() {
        let (cycled, recaptured): (Vec<_>, Vec<_>) = extra_checkpoints
            .into_iter()
            .partition(|(on_cycler, _)| *on_cycler);
        if let Some(cycler) = cycler_endpoint(&args, within)? {
            let made: Vec<_> = cycled
                .into_iter()
                .map(|(_, checkpoint)| checkpoint)
                .collect();
            for problem in steps::release(&cycler, &made).await {
                report.notes.push(problem);
            }
        }
        let made: Vec<_> = recaptured
            .into_iter()
            .map(|(_, checkpoint)| checkpoint)
            .collect();
        for problem in steps::release(&consumer, &made).await {
            report.notes.push(problem);
        }
    }
    outcome?;
    report.wall_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(report)
}

fn cycler_endpoint(args: &OriginArgs, within: Duration) -> Result<Option<Arc<Endpoint>>> {
    let Some(cycler) = &args.cycler else {
        return Ok(None);
    };
    Ok(Some(Arc::new(Endpoint::new(
        "cycler",
        cycler,
        required(
            args.cycler_control_token_file.as_deref(),
            "--cycler-control-token-file",
        )?,
        token(args.cycler_token_file.as_deref())?.as_deref(),
        args.cycler_instance.as_deref(),
        within,
    )?)))
}

#[allow(clippy::too_many_arguments)]
async fn measure(
    args: &Arc<OriginArgs>,
    consumer: &Arc<Endpoint>,
    instance: agentrun_identity::Uuid,
    remote_metrics: std::net::SocketAddr,
    sources: &sample::Sources,
    checkpoints: &[steps::Checkpoint],
    report: &mut OriginReport,
    extra: &mut Vec<(bool, steps::Checkpoint)>,
) -> Result<()> {
    if args.predistribute != "none" {
        let settled = steps::push(consumer, args, checkpoints).await?;
        report.push_settle_ms = Some(settled.as_secs_f64() * 1000.0);
    }
    if args.late_settle_secs > 0 {
        tokio::time::sleep(Duration::from_secs(args.late_settle_secs)).await;
    }
    if args.warm_restore {
        let planned = steps::plan(args, checkpoints, instance, 1)?;
        let restores = steps::burst(consumer, &planned, args.connect_in_burst).await?;
        if let Some(reason) = restores.iter().find_map(|restore| restore.reason.clone()) {
            return Err(agentrun_bench::origin::error::check(
                "the warm restore",
                reason,
            ));
        }
        report.warm_restore_us = restores
            .first()
            .map(|restore| u64::try_from(restore.span().as_micros()).unwrap_or(u64::MAX));
        let made = vec![(planned[0].sandbox.clone(), planned[0].tenant.clone())];
        steps::kill_all(consumer, &made).await;
        return Ok(());
    }
    let rounds = args.warmup + args.samples;
    for round in 0..rounds {
        let last = round + 1 == rounds;
        let planned = steps::plan(args, checkpoints, instance, args.concurrency as usize)?;
        if let Some(command) = &args.before_burst {
            steps::shell("--before-burst", command).await?;
        }
        let before = sample::take(sources).await;
        let beside = (last && args.publish_beside_mib > 0)
            .then(|| tokio::spawn(beside::publish(consumer.clone(), args.clone())));
        let restores = steps::burst(consumer, &planned, args.connect_in_burst).await?;
        let after = sample::take(sources).await;
        let mut burst = BurstReport::of(&restores);
        burst.counters = metrics::reduce(
            (&before.control, &after.control),
            (&before.remote, &after.remote),
        );
        burst.phases = agentrun_bench::levels::metrics::phases(&before.control, &after.control);
        burst.host_before = before.host;
        burst.host_after = after.host;
        burst.processes_after = after.processes.clone();
        burst.remote_cpu_secs = after
            .remote_cpu_secs
            .zip(before.remote_cpu_secs)
            .map(|(end, start)| end - start);
        let restored: Vec<(String, String)> = planned
            .iter()
            .zip(&restores)
            .filter(|(_, restore)| restore.ok)
            .map(|(one, _)| (one.sandbox.clone(), one.tenant.clone()))
            .collect();
        let made: Vec<(String, String)> = planned
            .iter()
            .map(|one| (one.sandbox.clone(), one.tenant.clone()))
            .collect();
        let rest = after_burst(
            args,
            consumer,
            remote_metrics,
            sources,
            checkpoints,
            &restored,
            &after,
            last,
            &mut burst,
            report,
            extra,
        )
        .await;
        if let Some(beside) = beside {
            match beside.await {
                Ok(Ok(span)) => report.beside_publish_ms = Some(span.as_secs_f64() * 1000.0),
                Ok(Err(error)) => report.notes.push(format!("the beside archive: {error}")),
                Err(error) => report
                    .notes
                    .push(format!("the beside archive's task: {error}")),
            }
        }
        let failed_kills = steps::kill_all(consumer, &made).await;
        if failed_kills > 0 {
            report
                .notes
                .push(format!("{failed_kills} restored guest(s) were not killed"));
        }
        rest?;
        if round >= args.warmup {
            report.bursts.push(burst);
        }
    }
    if args.placed_creates > 0 {
        let token = consumer
            .node
            .as_ref()
            .map(|_| ())
            .and(args.consumer_token_file.as_deref())
            .ok_or_else(|| {
                agentrun_bench::origin::error::node(
                    "the placed creates",
                    "no --consumer-token-file",
                )
            })?;
        let token = required(Some(token), "--consumer-token-file")?;
        let placed = placed::run(args, &token).await?;
        report.placed = Some(Population::of(&placed.creates));
        report.placed_usable = placed.usable.map(|usable| Population::of(&usable));
    }
    if let Some(cycler) = cycler_endpoint(args, Duration::from_secs(args.fill_wait_secs.max(60)))? {
        let (times, made) = beside::cycles(&cycler, args, &checkpoints[0]).await?;
        report.cycles = times;
        extra.extend(made.into_iter().map(|checkpoint| (true, checkpoint)));
    }
    Ok(())
}

/// What follows a burst before its guests end: the read-back, the tail, the resizes, the
/// recapture, the restarts and the outage creates.
#[allow(clippy::too_many_arguments)]
async fn after_burst(
    args: &OriginArgs,
    consumer: &Arc<Endpoint>,
    remote_metrics: std::net::SocketAddr,
    sources: &sample::Sources,
    checkpoints: &[steps::Checkpoint],
    restored: &[(String, String)],
    after: &sample::Sample,
    last: bool,
    burst: &mut BurstReport,
    report: &mut OriginReport,
    extra: &mut Vec<(bool, steps::Checkpoint)>,
) -> Result<()> {
    if !args.skip_burst_read_back && args.remote_kill.is_none() {
        let ids: Vec<String> = restored
            .iter()
            .map(|(sandbox, _)| sandbox.clone())
            .collect();
        let (spans, failed) = steps::read_back(consumer, &ids, args.disk_reread).await?;
        burst.read_back = Some(Population::of(&spans));
        burst.read_back_failed = failed;
    }
    if args.probe_tail_secs > 0 {
        tokio::time::sleep(Duration::from_secs(args.probe_tail_secs)).await;
    }
    let tail = sample::take(sources).await;
    burst.tail_counters = metrics::reduce(
        (&after.control, &tail.control),
        (&after.remote, &tail.remote),
    );
    if !last {
        return Ok(());
    }
    if args.resize_after_restore {
        report.resize = Some(resize_all(args, consumer, restored).await?);
    }
    if args.verify_recapture
        && let Some(first) = restored.first()
    {
        let (span, made) = beside::recapture(consumer, args, first).await?;
        report.recapture_ms = Some(span.as_secs_f64() * 1000.0);
        extra.push((false, made));
    }
    if args.remote_kill.is_some() {
        for _ in 0..args.restarts.max(1) {
            report.restarts.push(
                restart::remote(args, consumer, remote_metrics, restored, checkpoints).await?,
            );
        }
    }
    if args.control_kill.is_some() {
        report
            .restarts
            .push(restart::control(args, consumer, restored, checkpoints).await?);
    }
    if args.outage_creates > 0 {
        let spans = beside::outage_creates(consumer, args).await?;
        report.outage_creates = Some(Population::of(&spans));
    }
    Ok(())
}

/// Each restored guest resizes to its maximum once it answers.
async fn resize_all(
    args: &OriginArgs,
    consumer: &Arc<Endpoint>,
    restored: &[(String, String)],
) -> Result<Population> {
    let mut spans = Vec::new();
    for (sandbox, tenant) in restored {
        let start = Instant::now();
        consumer
            .verb(
                sandbox,
                "resize",
                &serde_json::json!({
                    "mutation": steps::mutation(tenant),
                    "budget_ms": 30_000,
                    "vcpus": args.vcpus_max,
                    "mem_mib": args.mem_max_mib,
                    "limits": {"disk": null, "egress": null},
                }),
            )
            .await?;
        spans.push(start.elapsed());
    }
    Ok(Population::of(&spans))
}
