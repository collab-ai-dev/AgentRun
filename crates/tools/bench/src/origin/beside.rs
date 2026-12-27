//! What runs beside the burst on the consumer: an archive published while the restores run,
//! local guests created while the remote process is down, the cycler's restore-checkpoint-publish
//! cycles, and the recapture of a guest the burst restored, with a restore of the recapture that
//! must hold the producer's fill.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::levels::node::create_request;
use agentrun_identity::Uuid;
use serde_json::json;

use crate::origin::args::OriginArgs;
use crate::origin::error::{self, Result};
use crate::origin::report::RecaptureReport;
use crate::origin::steps::{self, Checkpoint, Endpoint};

/// The local source a consumer guest boots.
fn local_source(args: &OriginArgs) -> Result<serde_json::Value> {
    let template = args
        .local_template
        .as_ref()
        .ok_or_else(|| error::node("a local guest", "no --local-template"))?;
    Ok(json!({"kind": "boot", "template": template, "vcpus": args.vcpus, "mem_mib": args.mem_mib}))
}

/// Pauses `sandbox` on `node`, waits for its seal and publishes it; answers the checkpoint.
pub async fn checkpoint_of(
    node: &Endpoint,
    sandbox: &str,
    tenant: &str,
    fence: u64,
    bound: Duration,
) -> Result<Checkpoint> {
    let body = steps::mutation(tenant);
    let operation = body["operation_id"].as_str().unwrap_or_default().to_owned();
    node.verb(
        sandbox,
        "pause",
        &json!({"mutation": body, "kind": "memory", "retention": "node_local", "reuse": "many"}),
    )
    .await?;
    let sealed: agentrun_internal_api::models::SealedArtifactDescriptor =
        steps::until("a pause's seal", bound, || async {
            let disposition = node
                .control_ok(
                    "GET",
                    &format!("/internal/v1/operations/{operation}/disposition"),
                    None,
                )
                .await?;
            let artifact = &disposition["pause_sealed"]["artifact"];
            if artifact.is_null() {
                return Ok(None);
            }
            serde_json::from_value(artifact.clone())
                .map(Some)
                .map_err(|error| error::node("a sealed artifact", error))
        })
        .await?;
    let published = steps::publish(node, &sealed.artifact_id, fence, bound).await?;
    Ok(Checkpoint {
        source: sandbox.to_owned(),
        tenant: tenant.to_owned(),
        sealed,
        published,
        report: crate::origin::report::CheckpointReport::default(),
        fill_digest: None,
    })
}

/// An archive of `--publish-beside-mib` made on the consumer while the burst runs: a local guest
/// created, filled, paused and published. Answers how long the pause and publication took.
pub async fn publish(consumer: Arc<Endpoint>, args: Arc<OriginArgs>) -> Result<Duration> {
    let public = consumer.public()?;
    let request = create_request(local_source(&args)?, "never", false, Default::default())
        .map_err(|source| error::node("a local create", source))?;
    let created = public
        .create(&request)
        .await
        .map_err(|source| error::node("a local create", source))?;
    let id = created.id.to_string();
    let tenant = steps::tenant_of(&id)?.to_string();
    for command in steps::fill_commands(args.publish_beside_mib, 0) {
        public
            .exec(&created.id, &command, None)
            .await
            .map_err(|source| error::node("the beside archive's fill", source))?;
    }
    let start = Instant::now();
    let made = checkpoint_of(
        &consumer,
        &id,
        &tenant,
        args.push_fence,
        Duration::from_secs(args.fill_wait_secs),
    )
    .await?;
    let span = start.elapsed();
    let problems = steps::release(&consumer, std::slice::from_ref(&made)).await;
    if let Some(problem) = problems.first() {
        return Err(error::node("the beside archive's release", problem));
    }
    Ok(span)
}

/// Local guests created while the consumer's remote process is down: it is killed, the
/// creates run (each deleted), and it is started again.
pub async fn outage_creates(consumer: &Endpoint, args: &OriginArgs) -> Result<Vec<Duration>> {
    let (Some(kill), Some(start)) = (&args.remote_kill, &args.remote_start) else {
        return Err(error::node("the outage creates", "no --remote-kill"));
    };
    let public = consumer.public()?;
    let request = create_request(local_source(args)?, "never", false, Default::default())
        .map_err(|source| error::node("a local create", source))?;
    steps::shell("the remote process's kill", kill).await?;
    let mut spans = Vec::new();
    let mut failure = None;
    for _ in 0..args.outage_creates {
        match public.create(&request).await {
            Ok(created) => {
                spans.push(created.span);
                let _ = public.delete(&created.id).await;
            }
            Err(error) => {
                failure = Some(error.to_string());
                break;
            }
        }
    }
    steps::shell("the remote process's start", start).await?;
    match failure {
        Some(reason) => Err(error::check(
            "a create while the remote process was down",
            reason,
        )),
        None => Ok(spans),
    }
}

/// The cycler's cycles: each restores the last checkpoint on the cycler, writes memory where
/// asked, checkpoints it and publishes it; the next cycle restores that one. Answers each
/// cycle's time and the checkpoints made, for their release.
pub async fn cycles(
    cycler: &Arc<Endpoint>,
    args: &OriginArgs,
    first: &Checkpoint,
) -> Result<(Vec<f64>, Vec<Checkpoint>)> {
    let instance = cycler
        .instance
        .ok_or_else(|| error::node("the cycler", "names no incarnation"))?;
    let bound = Duration::from_secs(args.fill_wait_secs);
    let mut current = first.clone();
    let mut times = Vec::new();
    let mut made = Vec::new();
    for _ in 0..args.cycles {
        let start = Instant::now();
        let planned = steps::plan(args, std::slice::from_ref(&current), instance, 1)?;
        let restores = steps::burst(cycler, &planned, false, false).await?;
        if let Some(reason) = restores.iter().find_map(|restore| restore.reason.clone()) {
            return Err(error::check("a cycler restore", reason));
        }
        let sandbox = planned[0].sandbox.clone();
        if args.cycler_memory {
            let public = cycler.public()?;
            let id = agentrun_sdk::SandboxId::parse(&sandbox)
                .map_err(|error| error::node("a cycled guest", error))?;
            for command in steps::fill_commands(args.memory_fill_mib(), 0) {
                public
                    .exec(&id, &command, None)
                    .await
                    .map_err(|source| error::node("a cycle's fill", source))?;
            }
        }
        let next = checkpoint_of(cycler, &sandbox, &current.tenant, args.push_fence, bound).await?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        made.push(next.clone());
        current = next;
    }
    Ok((times, made))
}

/// After a flat burst, one restored guest is checkpointed and published again; then a guest is
/// restored from that checkpoint, and its fill must hold `wanted`, the digest of the producer's.
/// Answers the report and the checkpoint, for its release.
pub async fn recapture(
    consumer: &Arc<Endpoint>,
    args: &OriginArgs,
    instance: Uuid,
    restored: &(String, String),
    wanted: Option<String>,
) -> Result<(RecaptureReport, Checkpoint)> {
    let start = Instant::now();
    let mut made = checkpoint_of(
        consumer,
        &restored.0,
        &restored.1,
        args.push_fence,
        Duration::from_secs(args.fill_wait_secs),
    )
    .await?;
    made.fill_digest = wanted.clone();
    let mut report = RecaptureReport {
        recapture_ms: start.elapsed().as_secs_f64() * 1000.0,
        wanted: wanted.clone(),
        ..RecaptureReport::default()
    };
    let planned = steps::plan(args, std::slice::from_ref(&made), instance, 1)?;
    let restores = steps::burst(consumer, &planned, false, false).await?;
    let sandbox = planned[0].sandbox.clone();
    match restores.first() {
        Some(restore) if restore.ok => {
            report.restore_us = u64::try_from(restore.span().as_micros()).unwrap_or(u64::MAX);
            let answers = steps::fill_digests(consumer, std::slice::from_ref(&sandbox)).await?;
            report.held = answers.first().and_then(|answer| answer.clone().ok());
            report.mismatch = steps::digest_mismatches(&[(sandbox.clone(), wanted)], &answers)
                .into_iter()
                .next();
        }
        Some(restore) => {
            report.mismatch = Some(format!(
                "the recapture's restore failed: {}",
                restore.reason.clone().unwrap_or_default()
            ));
        }
        None => report.mismatch = Some("the recapture's restore answered nothing".to_owned()),
    }
    steps::kill_all(consumer, &[(sandbox, planned[0].tenant.clone())]).await;
    Ok((report, made))
}
