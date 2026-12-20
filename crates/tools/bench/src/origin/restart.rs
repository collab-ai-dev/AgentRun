//! Restarts of the consumer's processes after a burst, each followed by probes: every guest the
//! burst restored reads its fill again, and (with `--restart-fresh`) fresh guests are restored
//! across the restart and probed too. The control outage holds its process down a while and
//! checks what must live on without it: the guests' VMMs and the remote process's service; once
//! it is back, every guest's fill must hold its checkpoint's digest.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::levels::report::Population;

use crate::origin::args::OriginArgs;
use crate::origin::error::Result;
use crate::origin::http;
use crate::origin::report::{ControlOutageReport, RestartReport};
use crate::origin::sample;
use crate::origin::steps::{self, Checkpoint, Endpoint};

/// How long a restarted process may take to answer again.
const BACK_WITHIN: Duration = Duration::from_secs(300);
/// The fresh guests restored across a restart.
const FRESH: usize = 8;
/// How long the control outage holds its process down before it is started again.
const HELD_DOWN: Duration = Duration::from_secs(5);

/// Waits until `path` at `address` answers 200 without a bearer.
async fn answers(address: SocketAddr, path: &str, what: &str) -> Result<()> {
    steps::until(what, BACK_WITHIN, || async {
        Ok(
            http::once(address, "GET", path, None, None, Duration::from_secs(5))
                .await
                .is_ok_and(|answer| answer.ok())
                .then_some(()),
        )
    })
    .await
}

/// The probes after a restart: every restored guest reads its fill again, and fresh guests are
/// restored and read where asked.
async fn probe(
    args: &OriginArgs,
    consumer: &Arc<Endpoint>,
    restored: &[(String, String)],
    checkpoints: &[Checkpoint],
    report: &mut RestartReport,
) -> Result<()> {
    let ids: Vec<String> = restored
        .iter()
        .map(|(sandbox, _)| sandbox.clone())
        .collect();
    let (spans, failed) = steps::read_back(consumer, &ids, args.disk_reread).await?;
    report.probes_ok = spans.len();
    report.probes_failed = failed;
    report.probe = Some(Population::of(&spans));
    if args.restart_fresh {
        let instance = consumer.instance.ok_or_else(|| {
            crate::origin::error::node("a fresh probe", "the consumer names no incarnation")
        })?;
        let planned = steps::plan(
            args,
            checkpoints,
            instance,
            FRESH.min(args.concurrency as usize),
        )?;
        let restores = steps::burst(consumer, &planned, false, false).await?;
        let fresh: Vec<Duration> = restores
            .iter()
            .filter(|restore| restore.ok)
            .map(|restore| restore.span())
            .collect();
        report.probes_failed += restores.len() - fresh.len();
        report.fresh = Some(Population::of(&fresh));
        let made: Vec<(String, String)> = planned
            .iter()
            .map(|one| (one.sandbox.clone(), one.tenant.clone()))
            .collect();
        steps::kill_all(consumer, &made).await;
    }
    Ok(())
}

/// Kills and starts the consumer's remote process, waits until it serves its metrics again,
/// then probes.
pub async fn remote(
    args: &OriginArgs,
    consumer: &Arc<Endpoint>,
    remote_metrics: SocketAddr,
    restored: &[(String, String)],
    checkpoints: &[Checkpoint],
) -> Result<RestartReport> {
    let mut report = RestartReport {
        process: "remote".to_owned(),
        ..RestartReport::default()
    };
    report.down_ms = remote_outage(args, remote_metrics).await?;
    probe(args, consumer, restored, checkpoints, &mut report).await?;
    Ok(report)
}

/// Kills and starts the consumer's remote process and waits until it serves its metrics again;
/// answers how long it was out, in milliseconds.
pub async fn remote_outage(args: &OriginArgs, remote_metrics: SocketAddr) -> Result<f64> {
    let (Some(kill), Some(start)) = (&args.remote_kill, &args.remote_start) else {
        return Err(crate::origin::error::node("a restart", "no --remote-kill"));
    };
    let down = Instant::now();
    steps::shell("the remote process's kill", kill).await?;
    steps::shell("the remote process's start", start).await?;
    answers(
        remote_metrics,
        "/metrics",
        "the remote process to serve again",
    )
    .await?;
    Ok(down.elapsed().as_secs_f64() * 1000.0)
}

/// Kills and starts the consumer's control process, waits until it is ready again, then
/// probes.
pub async fn control(
    args: &OriginArgs,
    consumer: &Arc<Endpoint>,
    restored: &[(String, String)],
    checkpoints: &[Checkpoint],
) -> Result<RestartReport> {
    let (Some(kill), Some(start)) = (&args.control_kill, &args.control_start) else {
        return Err(crate::origin::error::node("a restart", "no --control-kill"));
    };
    let mut report = RestartReport {
        process: "control".to_owned(),
        ..RestartReport::default()
    };
    let down = Instant::now();
    steps::shell("the control process's kill", kill).await?;
    steps::shell("the control process's start", start).await?;
    answers(
        consumer.address,
        "/readyz",
        "the control process to be ready again",
    )
    .await?;
    report.down_ms = down.elapsed().as_secs_f64() * 1000.0;
    probe(args, consumer, restored, checkpoints, &mut report).await?;
    Ok(report)
}

/// Kills the consumer's control process with every restored guest running and holds it down:
/// meanwhile the VMMs on the host must not drop and the remote process must serve its metrics.
/// Then it starts it, waits until it is ready, and every guest reads its fill back (timed) and
/// prints its digest, which must be its checkpoint's (`restored[i]` against `wanted[i]`).
pub async fn control_outage(
    args: &OriginArgs,
    consumer: &Arc<Endpoint>,
    remote_metrics: SocketAddr,
    restored: &[(String, String)],
    wanted: &[Option<String>],
) -> Result<ControlOutageReport> {
    let (Some(kill), Some(start)) = (&args.control_kill, &args.control_start) else {
        return Err(crate::origin::error::node(
            "the control outage",
            "no --control-kill",
        ));
    };
    let mut report = ControlOutageReport {
        vmms_before: sample::vmm_processes().len(),
        ..ControlOutageReport::default()
    };
    let down = Instant::now();
    steps::shell("the control process's kill", kill).await?;
    tokio::time::sleep(HELD_DOWN).await;
    report.vmms_down = sample::vmm_processes().len();
    report.remote_served = http::once(
        remote_metrics,
        "GET",
        "/metrics",
        None,
        None,
        Duration::from_secs(5),
    )
    .await
    .is_ok_and(|answer| answer.ok());
    if report.vmms_down < report.vmms_before {
        report.failures.push(format!(
            "{} of {} VMMs ended while the control process was down",
            report.vmms_before - report.vmms_down,
            report.vmms_before
        ));
    }
    if !report.remote_served {
        report
            .failures
            .push("the remote process did not serve while the control process was down".to_owned());
    }
    steps::shell("the control process's start", start).await?;
    answers(
        consumer.address,
        "/readyz",
        "the control process to be ready again",
    )
    .await?;
    report.down_ms = down.elapsed().as_secs_f64() * 1000.0;
    report.vmms_after = sample::vmm_processes().len();
    let ids: Vec<String> = restored
        .iter()
        .map(|(sandbox, _)| sandbox.clone())
        .collect();
    let (spans, failed) = steps::read_back(consumer, &ids, args.disk_reread).await?;
    report.probe = Some(Population::of(&spans));
    if failed > 0 {
        report.failures.push(format!(
            "{failed} of {} guests did not read their fill back after the outage",
            ids.len()
        ));
    }
    let answers = steps::fill_digests(consumer, &ids).await?;
    let judged: Vec<(String, Option<String>)> =
        ids.iter().cloned().zip(wanted.iter().cloned()).collect();
    let mismatches = steps::digest_mismatches(&judged, &answers);
    report.probes_ok = ids.len().saturating_sub(mismatches.len());
    report.failures.extend(mismatches.into_iter().take(10));
    Ok(report)
}
