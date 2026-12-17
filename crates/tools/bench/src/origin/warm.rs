//! The warm burst: before each burst the consumer builds warm stock of the burst's pushed
//! checkpoints, each stocked guest a create of its checkpoint as a placed create names it, under
//! a key that names the checkpoint. With `--warm-outage` the consumer's remote process is then
//! killed and started again under the stock. Then the burst takes from it: every take sent at
//! once over connections opened before it, take i of checkpoint i mod N as restore i of a cold
//! burst restores it. A take's time runs to its answer; its guest is followed and read back as a
//! restored guest is, and its fill must hold its checkpoint's digest. Stock no take took is
//! killed.

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::Uuid;
use agentrun_internal_api::models as internal;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::levels::report::Population;
use crate::origin::args::OriginArgs;
use crate::origin::error::{self, Result};
use crate::origin::placed;
use crate::origin::report::WarmReport;
use crate::origin::restart;
use crate::origin::steps::{self, Checkpoint, Endpoint, Request, STARTUPS_PER_TARGET};

/// The stocked guests built at once.
const BUILD_WAVE: usize = 64;
/// How long the built stock may take to be listed whole.
const LISTED_WITHIN: Duration = Duration::from_secs(120);
/// The consumer's take route.
pub const TAKE: &str = "/internal/v1/warm:take";
/// The most failures the report keeps.
const FAILURES_KEPT: usize = 10;

/// The key a checkpoint's stock is built and taken under: it names the checkpoint.
pub fn key_of(checkpoint: &Checkpoint) -> String {
    format!("restore:{}", checkpoint.sealed.artifact_id)
}

/// The checkpoint the `n`th stocked guest or take is of: checkpoint n mod N, as restore n of a
/// cold burst.
pub const fn index_of(n: usize, checkpoints: usize) -> usize {
    n % checkpoints
}

/// The consumer's incarnation as a create or a take names it.
fn expected(node_id: &str, instance: Uuid) -> Value {
    json!({"node_id": node_id, "instance_uid": instance})
}

/// The resources a stocked guest holds and its take asks: the burst's guest on its checkpoint's
/// disk.
fn resources(args: &OriginArgs, checkpoint: &Checkpoint) -> Result<Value> {
    let startup = checkpoint.startup()?;
    Ok(json!({
        "vcpus": args.vcpus,
        "mem_mib": args.mem_mib,
        "disk_mib": startup.disk_mib.max(1),
    }))
}

/// The create of one stocked guest of `checkpoint`, held on the consumer as `template`.
pub fn build_body(
    args: &OriginArgs,
    node_id: &str,
    instance: Uuid,
    template: &Value,
    checkpoint: &Checkpoint,
) -> Result<Value> {
    let mut workload = placed::workload_value(args, template, checkpoint)?;
    workload["start"]["warm"] = json!({"key": key_of(checkpoint)});
    let body = json!({
        "request_id": Uuid::now_v7(),
        "expected_instance": expected(node_id, instance),
        "resources": resources(args, checkpoint)?,
        "workload": workload,
    });
    serde_json::from_value::<internal::NodeCreateRequest>(body.clone())
        .map_err(|error| error::node("a stocked guest's create", error))?;
    Ok(body)
}

/// The take of one guest of `checkpoint`'s stock.
pub fn take_body(
    args: &OriginArgs,
    node_id: &str,
    instance: Uuid,
    checkpoint: &Checkpoint,
) -> Result<Vec<u8>> {
    let body = json!({
        "request_id": Uuid::now_v7(),
        "expected_instance": expected(node_id, instance),
        "operation_id": Uuid::now_v7(),
        "tenant_id": checkpoint.tenant,
        "key": key_of(checkpoint),
        "resources": resources(args, checkpoint)?,
        "effective_lifecycle": placed::lifecycle(),
        "network": placed::network(),
        "labels": {},
        "budget_ms": placed::budget_ms(args),
    });
    serde_json::from_value::<internal::NodeTakeRequest>(body.clone())
        .map_err(|error| error::node("a take's shape", error))?;
    serde_json::to_vec(&body).map_err(|error| error::node("a take's body", error))
}

/// The stocked guests each key was built, by key and tenant.
pub fn built_by_key(built: &[Stocked]) -> BTreeMap<(String, String), usize> {
    built.iter().fold(BTreeMap::new(), |mut counts, one| {
        *counts
            .entry((one.tenant.clone(), one.key.clone()))
            .or_insert(0) += 1;
        counts
    })
}

/// The stocked guests a listing of the consumer's stock names: those no offer holds.
pub fn listed_ready(listing: &Value) -> usize {
    listing["sandboxes"].as_array().map_or(0, |sandboxes| {
        sandboxes
            .iter()
            .filter(|one| !one["held_for_offer"].as_bool().unwrap_or(false))
            .count()
    })
}

/// One stocked guest the consumer built.
#[derive(Clone, Debug)]
pub struct Stocked {
    pub sandbox: String,
    pub tenant: String,
    pub key: String,
}

/// The stock built before a burst: its guests, and what the report says of it so far.
#[derive(Debug)]
pub struct Stock {
    pub built: Vec<Stocked>,
    pub report: WarmReport,
}

/// The consumer's stocked guests of each key built, listed; answers how many it lists in all.
async fn listed(consumer: &Endpoint, built: &[Stocked]) -> Result<usize> {
    let mut total = 0;
    for (tenant, key) in built_by_key(built).into_keys() {
        let listing = consumer
            .control_ok(
                "POST",
                "/internal/v1/warm:list",
                Some(&json!({"tenant_id": tenant, "key": key})),
            )
            .await?;
        total += listed_ready(&listing);
    }
    Ok(total)
}

/// Waits until the consumer lists every stocked guest built, for at most [`LISTED_WITHIN`];
/// answers how many it lists at the end.
async fn listed_whole(consumer: &Endpoint, built: &[Stocked]) -> Result<usize> {
    let start = Instant::now();
    loop {
        let count = listed(consumer, built).await?;
        if count >= built.len() || start.elapsed() > LISTED_WITHIN {
            return Ok(count);
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// Builds the burst's stock on the consumer, `BUILD_WAVE` creates at once, of the checkpoints
/// in turn, each held as the pushed template that names it; waits until the consumer lists it
/// whole; then, with `--warm-outage`, kills and starts the remote process under it and lists it
/// again.
pub async fn build(
    args: &Arc<OriginArgs>,
    consumer: &Arc<Endpoint>,
    instance: Uuid,
    templates: &[Value],
    checkpoints: &[Checkpoint],
    remote_metrics: SocketAddr,
) -> Result<Stock> {
    if checkpoints.is_empty() {
        return Err(error::node("the warm stock", "no checkpoint to stock"));
    }
    let node_id = args
        .consumer_node_id
        .clone()
        .ok_or_else(|| error::node("the warm stock", "no --consumer-node-id"))?;
    let count = args.warm_stock_count() as usize;
    let mut bodies = Vec::with_capacity(count);
    for n in 0..count {
        let index = index_of(n, checkpoints.len());
        let template = templates.get(index / STARTUPS_PER_TARGET).ok_or_else(|| {
            error::node("the warm stock", "no pushed template names a checkpoint")
        })?;
        let checkpoint = &checkpoints[index];
        bodies.push((
            build_body(args, &node_id, instance, template, checkpoint)?,
            checkpoint.tenant.clone(),
            key_of(checkpoint),
        ));
    }
    let mut report = WarmReport {
        stock: count,
        ..WarmReport::default()
    };
    let mut built = Vec::with_capacity(count);
    let mut spans = Vec::with_capacity(count);
    let started = Instant::now();
    for wave in bodies.chunks(BUILD_WAVE) {
        let mut creates = JoinSet::new();
        for (body, tenant, key) in wave.iter().cloned() {
            let consumer = consumer.clone();
            creates.spawn(async move {
                let start = Instant::now();
                let answered = consumer
                    .control("POST", "/internal/v1/sandboxes", Some(&body))
                    .await;
                let span = start.elapsed();
                let outcome = match answered {
                    Ok(answer) if answer.ok() => answer.json()["sandbox"]["sandbox_id"]
                        .as_str()
                        .map(|sandbox| Stocked {
                            sandbox: sandbox.to_owned(),
                            tenant,
                            key,
                        })
                        .ok_or_else(|| "its answer names no sandbox".to_owned()),
                    Ok(answer) => Err(format!("{}: {}", answer.status, answer.text())),
                    Err(error) => Err(error.to_string()),
                };
                (span, outcome)
            });
        }
        while let Some(joined) = creates.join_next().await {
            let (span, outcome) =
                joined.map_err(|error| error::node("a stocked guest's task", error))?;
            match outcome {
                Ok(stocked) => {
                    spans.push(span);
                    built.push(stocked);
                }
                Err(reason) => {
                    report.build_failed += 1;
                    if report.failures.len() < FAILURES_KEPT {
                        report
                            .failures
                            .push(format!("a stocked guest's create: {reason}"));
                    }
                }
            }
        }
    }
    report.build_wall_ms = started.elapsed().as_secs_f64() * 1000.0;
    report.built = built.len();
    report.build = Some(Population::of(&spans));
    report.listed = listed_whole(consumer, &built).await?;
    if args.warm_outage {
        report.outage_ms = Some(restart::remote_outage(args, remote_metrics).await?);
        report.listed_after_outage = Some(listed(consumer, &built).await?);
    }
    Ok(Stock { built, report })
}

/// The takes of a burst of `width`, built before its clock: take n of checkpoint n mod N.
pub fn takes(
    args: &OriginArgs,
    instance: Uuid,
    checkpoints: &[Checkpoint],
    width: usize,
) -> Result<Vec<Request>> {
    if checkpoints.is_empty() {
        return Err(error::node("a warm burst's takes", "no checkpoint to take"));
    }
    let node_id = args
        .consumer_node_id
        .clone()
        .ok_or_else(|| error::node("a warm burst's takes", "no --consumer-node-id"))?;
    (0..width)
        .map(|n| {
            let index = index_of(n, checkpoints.len());
            let checkpoint = &checkpoints[index];
            Ok(Request {
                path: TAKE.to_owned(),
                body: take_body(args, &node_id, instance, checkpoint)?,
                sandbox: None,
                tenant: checkpoint.tenant.clone(),
                checkpoint: index,
            })
        })
        .collect()
}

/// After the burst: each taken guest's fill judged against its checkpoint's digest (where it
/// was asked and the guest wrote one), and the stock no take took killed. A take may answer its
/// guest under an id of its own, so every stocked guest not answered as taken is asked to end:
/// one a take took answers so, and is not counted as left.
pub async fn finish(
    consumer: &Arc<Endpoint>,
    stock: &mut Stock,
    taken: &[(String, Option<String>)],
    judge: bool,
    no_warm: usize,
) -> Result<()> {
    stock.report.taken = taken.len();
    stock.report.no_warm = no_warm;
    if judge {
        let judged: Vec<(String, Option<String>)> = taken
            .iter()
            .filter(|(_, wanted)| wanted.is_some())
            .cloned()
            .collect();
        let sandboxes: Vec<String> = judged.iter().map(|(sandbox, _)| sandbox.clone()).collect();
        let answers = steps::fill_digests(consumer, &sandboxes).await?;
        stock.report.digests_checked = judged.len();
        stock.report.digest_mismatches = steps::digest_mismatches(&judged, &answers);
    }
    let taken: BTreeSet<&str> = taken.iter().map(|(sandbox, _)| sandbox.as_str()).collect();
    let left: Vec<&Stocked> = stock
        .built
        .iter()
        .filter(|one| !taken.contains(one.sandbox.as_str()))
        .collect();
    let (mut killed, mut unkilled) = (0, 0);
    for chunk in left.chunks(BUILD_WAVE) {
        let mut kills = JoinSet::new();
        for one in chunk {
            let consumer = consumer.clone();
            let body = json!({"tenant_id": one.tenant, "sandbox_id": one.sandbox});
            kills.spawn(async move {
                consumer
                    .control_ok("POST", "/internal/v1/warm:kill", Some(&body))
                    .await
                    .unwrap_or(Value::Null)
            });
        }
        while let Some(joined) = kills.join_next().await {
            let answer = joined.unwrap_or(Value::Null);
            if answer["outcome"].as_str() == Some("killed") {
                killed += 1;
            }
            if !stock_ended(&answer) {
                unkilled += 1;
            }
        }
    }
    stock.report.left = killed + unkilled;
    stock.report.left_unkilled = unkilled;
    Ok(())
}

/// Whether a kill of a stocked guest left none behind: it was killed, a take took it (its guest
/// ends with the burst's), or it was gone. One an offer holds or a step of the node is busy with
/// lives on.
pub fn stock_ended(answer: &Value) -> bool {
    matches!(
        answer["outcome"].as_str(),
        Some("killed" | "taken" | "not_found")
    )
}

#[cfg(test)]
#[path = "warm.test.rs"]
mod tests;
