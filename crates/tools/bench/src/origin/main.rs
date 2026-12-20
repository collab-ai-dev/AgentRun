//! `agentrun-bench-origin-restore`: the cold-cell bench. For each burst, warm-up or reported, a
//! producer node makes checkpoints of a filled guest and publishes them to the origin; their
//! heads are pushed to a consumer node; then a burst of restores is sent at once, straight to the
//! consumer's `:restore` route, over connections opened before it. A restore's time runs to its
//! answer; its usable time to its guest's first command's answer; then every guest reads its
//! fill back. The report is JSON (to `--output`, else standard output) and text (to standard
//! error).
//!
//! Exit codes: 0 passed; 1 a restore, a guest's first command, a read-back, a probe, a placed
//! create or a verification failed; 2 the flags were refused; 3 the run failed before it had a
//! number.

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
use agentrun_bench::origin::{beside, metrics, placed, restart, sample, warm};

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
    ExitCode::from(if report.failed_any() {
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
    report.notes.push(format!(
        "each burst restores {} checkpoint(s) made for it, which the consumer never held",
        args.checkpoint_count()
    ));
    if args.warm() {
        report.notes.push(format!(
            "each burst takes from warm stock of {} guest(s) the consumer built of its pushed checkpoints before it, each under a key that names its checkpoint{}; a take ends at its answer",
            args.warm_stock_count(),
            if args.warm_outage {
                ", its remote process killed and started again under the stock before the takes"
            } else {
                ""
            }
        ));
    }

    let mut run = Run {
        args: args.clone(),
        producer: producer.clone(),
        consumer: consumer.clone(),
        instance,
        remote_metrics,
        sources,
        pushes: 0,
        held: Vec::new(),
        extra: Vec::new(),
    };
    let outcome = measure(&mut run, &mut report).await;

    // Everything the run made ends, whatever the measurement's outcome: the sources first, then
    // the releases.
    for problem in steps::release(&producer, &run.held).await {
        report.notes.push(problem);
    }
    if !run.extra.is_empty() {
        let (cycled, recaptured): (Vec<_>, Vec<_>) = std::mem::take(&mut run.extra)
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
    report.summarize();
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

/// What a run holds: its nodes, the pushes it made, and the checkpoints still to release.
struct Run {
    args: Arc<OriginArgs>,
    producer: Arc<Endpoint>,
    consumer: Arc<Endpoint>,
    instance: agentrun_identity::Uuid,
    remote_metrics: std::net::SocketAddr,
    sources: sample::Sources,
    /// The pushes made: each a higher revision under the run's fence.
    pushes: u64,
    /// The producer's checkpoints not yet released.
    held: Vec<steps::Checkpoint>,
    /// Checkpoints made on the cycler (`true`) or the consumer (`false`).
    extra: Vec<(bool, steps::Checkpoint)>,
}

impl Run {
    /// The next push's revision.
    fn next_revision(&mut self) -> u64 {
        self.pushes += 1;
        steps::push_revision(self.args.push_fence, self.pushes)
    }

    /// Makes a burst's checkpoints, held until they are released.
    async fn make(&mut self) -> Result<Vec<steps::Checkpoint>> {
        let made = steps::make_checkpoints(self.producer.clone(), self.args.clone()).await?;
        self.held.extend(made.iter().cloned());
        Ok(made)
    }

    /// Pushes `checkpoints` at the bursts' level and answers how long the consumer took to hold
    /// them, where the run pushes, and the templates it pushed them under.
    async fn push(
        &mut self,
        checkpoints: &[steps::Checkpoint],
    ) -> Result<(Option<f64>, Vec<serde_json::Value>)> {
        if self.args.predistribute == "none" {
            return Ok((None, Vec::new()));
        }
        let templates =
            steps::push_templates(&self.args, checkpoints, &steps::Level::burst(&self.args))?;
        let revision = self.next_revision();
        let settled = steps::push(
            &self.consumer,
            &self.args,
            &templates,
            revision,
            checkpoints.len(),
        )
        .await?;
        Ok((Some(settled.as_secs_f64() * 1000.0), templates))
    }

    /// Releases every held checkpoint.
    async fn release_all(&mut self, report: &mut OriginReport) {
        let held = std::mem::take(&mut self.held);
        for problem in steps::release(&self.producer, &held).await {
            report.notes.push(problem);
        }
    }
}

async fn measure(run: &mut Run, report: &mut OriginReport) -> Result<()> {
    let args = run.args.clone();
    let consumer = run.consumer.clone();
    if args.warm_restore {
        let checkpoints = run.make().await?;
        report.push_settle_ms = run.push(&checkpoints).await?.0;
        if args.late_settle_secs > 0 {
            tokio::time::sleep(Duration::from_secs(args.late_settle_secs)).await;
        }
        let planned = steps::plan(&args, &checkpoints, run.instance, 1)?;
        let restores = steps::burst(&consumer, &planned, args.connect_in_burst, false).await?;
        let made = vec![(planned[0].sandbox.clone(), planned[0].tenant.clone())];
        steps::kill_all(&consumer, &made).await;
        if let Some(reason) = restores.iter().find_map(|restore| restore.reason.clone()) {
            return Err(agentrun_bench::origin::error::check(
                "the warm restore",
                reason,
            ));
        }
        report.warm_restore_us = restores
            .first()
            .map(|restore| u64::try_from(restore.span().as_micros()).unwrap_or(u64::MAX));
        return Ok(());
    }
    let rounds = args.warmup + args.samples;
    let mut last_checkpoints = Vec::new();
    for round in 0..rounds {
        let last = round + 1 == rounds;
        let reported = round >= args.warmup;
        // Each burst restores checkpoints made for it: a checkpoint an earlier burst restored is
        // held by the consumer, and its restores would read nothing from the origin.
        let checkpoints = run.make().await?;
        if reported {
            report.checkpoints.extend(
                checkpoints
                    .iter()
                    .map(|checkpoint| checkpoint.report.clone()),
            );
        }
        let (push_settle_ms, templates) = run.push(&checkpoints).await?;
        report.push_settle_ms = push_settle_ms.or(report.push_settle_ms);
        if args.late_settle_secs > 0 {
            tokio::time::sleep(Duration::from_secs(args.late_settle_secs)).await;
        }
        let width = args.concurrency as usize;
        // A warm burst's stock is built (and, with --warm-outage, held across the remote
        // process's outage) before the burst; its takes, like the restores, are built before the
        // clock.
        let mut stock = if args.warm() {
            Some(
                warm::build(
                    &args,
                    &consumer,
                    run.instance,
                    &templates,
                    &checkpoints,
                    run.remote_metrics,
                )
                .await?,
            )
        } else {
            None
        };
        let sends: Vec<steps::Request> = if stock.is_some() {
            warm::takes(&args, run.instance, &checkpoints, width)?
        } else {
            steps::plan(&args, &checkpoints, run.instance, width)?
                .iter()
                .map(steps::Request::restore)
                .collect()
        };
        if let Some(command) = &args.before_burst {
            steps::shell("--before-burst", command).await?;
        }
        let watch = match &args.remote_pid_command {
            Some(command) => {
                let pid = sample::pid_of(command).await.map_err(|reason| {
                    agentrun_bench::origin::error::node("--remote-pid-command", reason)
                })?;
                Some(sample::PeakWatch::start(pid).map_err(|reason| {
                    agentrun_bench::origin::error::node("the remote process's peak", reason)
                })?)
            }
            None => None,
        };
        let before = sample::take(&run.sources).await;
        let beside = (last && args.publish_beside_mib > 0)
            .then(|| tokio::spawn(beside::publish(consumer.clone(), args.clone())));
        let sent = steps::send_all(
            &consumer,
            &sends,
            args.connect_in_burst,
            args.burst_usable(),
        )
        .await?;
        let after = sample::take(&run.sources).await;
        let restores: Vec<_> = sent.iter().map(|one| one.restore.clone()).collect();
        let mut burst = BurstReport::of(&restores);
        burst.push_settle_ms = push_settle_ms;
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
        let restored: Vec<Restored> = sends
            .iter()
            .zip(&sent)
            .filter(|(_, one)| one.restore.ok)
            .filter_map(|(send, one)| {
                Some(Restored {
                    sandbox: one.sandbox.clone()?,
                    tenant: send.tenant.clone(),
                    fill_digest: checkpoints[send.checkpoint].fill_digest.clone(),
                })
            })
            .collect();
        // Every sandbox the burst named or took ends with it.
        let made: Vec<(String, String)> = sends
            .iter()
            .zip(&sent)
            .filter_map(|(send, one)| Some((one.sandbox.clone()?, send.tenant.clone())))
            .collect();
        let rest = after_burst(
            run,
            &checkpoints,
            &restored,
            &after,
            last,
            watch,
            &mut burst,
            report,
        )
        .await;
        if let Some(stock) = &mut stock {
            let taken: Vec<(String, Option<String>)> = restored
                .iter()
                .map(|one| (one.sandbox.clone(), one.fill_digest.clone()))
                .collect();
            let no_warm = sent
                .iter()
                .filter(|one| {
                    one.restore
                        .reason
                        .as_deref()
                        .is_some_and(|reason| reason.starts_with("no_warm"))
                })
                .count();
            // The fills are judged after the read-back, which must find them cold.
            let judge = args.burst_usable() && rest.is_ok();
            if let Err(error) = warm::finish(&consumer, stock, &taken, judge, no_warm).await {
                stock
                    .report
                    .failures
                    .push(format!("after the burst: {error}"));
            }
            burst.warm = Some(stock.report.clone());
        }
        if let Some(beside) = beside {
            match beside.await {
                Ok(Ok(span)) => report.beside_publish_ms = Some(span.as_secs_f64() * 1000.0),
                Ok(Err(error)) => report.notes.push(format!("the beside archive: {error}")),
                Err(error) => report
                    .notes
                    .push(format!("the beside archive's task: {error}")),
            }
        }
        let failed_kills = steps::kill_all(&consumer, &made).await;
        if failed_kills > 0 {
            report
                .notes
                .push(format!("{failed_kills} restored guest(s) were not killed"));
        }
        if last {
            last_checkpoints = checkpoints;
        } else {
            run.release_all(report).await;
        }
        rest?;
        if reported {
            report.bursts.push(burst);
        }
    }
    if args.placed_creates > 0 {
        let target = placed::Target {
            node_id: args.consumer_node_id.clone().unwrap_or_default(),
            instance: run.instance,
            domain: args
                .placement_domain
                .clone()
                .unwrap_or_else(|| "default".to_owned()),
            scheduler: agentrun_identity::SchedulerInstanceId::new_v7().to_string(),
        };
        let revision = run.next_revision();
        let mut made = Vec::new();
        let placed = placed::run(
            &args,
            &run.producer,
            &consumer,
            &target,
            revision,
            &mut made,
        )
        .await;
        run.held.extend(made);
        report.placed = Some(placed?);
    }
    if let Some(cycler) = cycler_endpoint(&args, Duration::from_secs(args.fill_wait_secs.max(60)))?
        && let Some(first) = last_checkpoints.first()
    {
        let (times, made) = beside::cycles(&cycler, &args, first).await?;
        report.cycles = times;
        run.extra
            .extend(made.into_iter().map(|checkpoint| (true, checkpoint)));
    }
    Ok(())
}

/// A guest a burst restored, with the digest its fill must hold.
#[derive(Clone, Debug)]
struct Restored {
    sandbox: String,
    tenant: String,
    fill_digest: Option<String>,
}

/// What follows a burst before its guests end: the read-back (with the remote process's peak
/// read at its end), the tail, and after the last burst the resizes, the recapture, the restarts,
/// the control outage and the outage creates.
#[allow(clippy::too_many_arguments)]
async fn after_burst(
    run: &mut Run,
    checkpoints: &[steps::Checkpoint],
    restored: &[Restored],
    after: &sample::Sample,
    last: bool,
    watch: Option<sample::PeakWatch>,
    burst: &mut BurstReport,
    report: &mut OriginReport,
) -> Result<()> {
    let args = run.args.clone();
    let consumer = run.consumer.clone();
    let pairs: Vec<(String, String)> = restored
        .iter()
        .map(|one| (one.sandbox.clone(), one.tenant.clone()))
        .collect();
    // A restart after the burst probes its guests in the read-back's place; a warm outage's
    // restart came before the burst.
    let restarts_after = args.remote_kill.is_some() && !args.warm_outage;
    if !args.skip_burst_read_back && !restarts_after {
        let ids: Vec<String> = restored.iter().map(|one| one.sandbox.clone()).collect();
        let (spans, failed) = steps::read_back(&consumer, &ids, args.disk_reread).await?;
        burst.read_back = Some(Population::of(&spans));
        burst.read_back_failed = failed;
    }
    if let Some(watch) = watch {
        burst.peak = Some(watch.stop().await);
    }
    if args.probe_tail_secs > 0 {
        tokio::time::sleep(Duration::from_secs(args.probe_tail_secs)).await;
    }
    let tail = sample::take(&run.sources).await;
    burst.tail_counters = metrics::reduce(
        (&after.control, &tail.control),
        (&after.remote, &tail.remote),
    );
    if !last {
        return Ok(());
    }
    if args.resize_after_restore {
        report.resize = Some(resize_all(&args, &consumer, &pairs).await?);
    }
    if args.verify_recapture
        && let Some(first) = restored.first()
    {
        let (recapture, made) = beside::recapture(
            &consumer,
            &args,
            run.instance,
            &(first.sandbox.clone(), first.tenant.clone()),
            first.fill_digest.clone(),
        )
        .await?;
        report.recapture = Some(recapture);
        run.extra.push((false, made));
    }
    if restarts_after {
        for _ in 0..args.restarts.max(1) {
            report.restarts.push(
                restart::remote(&args, &consumer, run.remote_metrics, &pairs, checkpoints).await?,
            );
        }
    }
    if args.verify_control_outage {
        let wanted: Vec<Option<String>> =
            restored.iter().map(|one| one.fill_digest.clone()).collect();
        report.control_outage = Some(
            restart::control_outage(&args, &consumer, run.remote_metrics, &pairs, &wanted).await?,
        );
    } else if args.control_kill.is_some() {
        report
            .restarts
            .push(restart::control(&args, &consumer, &pairs, checkpoints).await?);
    }
    if args.outage_creates > 0 {
        let spans = beside::outage_creates(&consumer, &args).await?;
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
