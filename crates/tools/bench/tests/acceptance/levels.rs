//! `r1.measure.levels`: the node's latency levels as populations, every sample kept, on one
//! standalone node. A span starts just before its request is sent and ends once its answer is
//! decoded; deletes, stock builds and waits fall outside it.
//!
//! The levels, in run order: `template` (a boot that takes no stock), `snapshot` (a restore of
//! the startup checkpoint, built first), `exec` (one exec per round on one agent stream), `warm`
//! (takes of the stock the run builds), `burst` (startup restores in a closed loop at a
//! concurrency) and `density` (the host's available memory one idle booted sandbox takes).
//!
//! Environment, defaults in brackets:
//!
//! - `AGENTRUN_ACCEPTANCE_LEVELS`: the levels to run, comma-separated [all six];
//! - `…_LEVELS_SAMPLES` [30], `…_LEVELS_WARMUP` [3], `…_LEVELS_EXEC_SAMPLES` [1000];
//! - `…_LEVELS_VCPUS` [2], `…_LEVELS_MEM_MIB` [2048], `…_LEVELS_STOCK` [4];
//! - `…_LEVELS_BURST_CONCURRENCY` [32], `…_LEVELS_BURST_SAMPLES` [256];
//! - `…_LEVELS_DENSITY_BATCH` [16], `…_LEVELS_DENSITY_RUNS` [3],
//!   `…_LEVELS_DENSITY_SETTLE_SECS` [20];
//! - `…_LEVELS_NETWORK`: `native` names a network on every create and on the warm profile;
//! - `…_LEVELS_REPORT`: where the report goes [`levels-<backend>.json` in the logs directory, on a
//!   real backend];
//! - `AGENTRUN_ACCEPTANCE_COMMIT`: the commit the report names.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use agentrun_sdk::Client;
use agentrun_sdk::data_plane::ExecRequest;
use agentrun_sdk::models::{CreateSandboxRequest, WarmProfileRequest};
use clap::Parser as _;
use serde_json::{Value, json};

use crate::ensure;
use crate::node::{Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{Ctx, code_of, id_of, model};

/// Every level, in run order.
const ALL: [&str; 6] = ["template", "snapshot", "exec", "warm", "burst", "density"];

/// The warm profile the warm level stocks.
const PROFILE: &str = "levels";

/// The series a level's node breakdown keeps.
const KEPT: &[&str] = &[
    "agentrun_phase_duration_seconds_sum",
    "agentrun_phase_duration_seconds_count",
    "agentrun_operation_duration_seconds_sum",
    "agentrun_operation_duration_seconds_count",
    "agentrun_operation_unattributed_seconds_sum",
    "agentrun_operation_unattributed_seconds_count",
    "agentrun_lane_wait_seconds_sum",
    "agentrun_lane_wait_seconds_count",
    "agentrun_store_writer_wait_seconds_sum",
    "agentrun_store_writer_wait_seconds_count",
    "agentrun_store_writer_hold_seconds_sum",
    "agentrun_store_writer_hold_seconds_count",
    "agentrun_process_pool_claims_total",
    "agentrun_vmm_restore_reads_total",
    "agentrun_restores_refused_total",
    "agentrun_restores_held_peak",
    "agentrun_vmm_deaths_total",
    // The remote process's: its ublk reads and its stock of unstarted devices.
    "agentrun_remote_ublk_reads_total",
    "agentrun_remote_ublk_read_steps_total",
    "agentrun_remote_ublk_read_pool_wait_seconds_sum",
    "agentrun_remote_ublk_read_pool_wait_seconds_count",
    "agentrun_remote_fetched_bytes_total",
    "agentrun_remote_device_stock_available",
    "agentrun_remote_device_stock_target",
    "agentrun_remote_device_stock_hits_total",
];

/// The process posture the exec level reads once, outside its spans.
const POSTURE: &str = "id; grep -E '^(Cap(Inh|Prm|Eff|Bnd|Amb)|NoNewPrivs|Seccomp):' /proc/self/status; \
     echo cgroup=$(cat /proc/self/cgroup); echo oom=$(cat /proc/self/oom_score_adj); \
     echo fds=$(ls /proc/self/fd | wc -l); echo cmdline=$(cat /proc/cmdline); \
     echo netns=$(readlink /proc/self/ns/net); echo pid1_netns=$(readlink /proc/1/ns/net 2>/dev/null); \
     echo pid1_links=$(ls /sys/class/net | tr '\\n' ' '); ip -o addr 2>/dev/null || cat /proc/net/if_inet6";

/// The run's settings, from the environment.
#[derive(Clone, Debug)]
struct Settings {
    levels: Vec<String>,
    samples: usize,
    warmup: usize,
    exec_samples: usize,
    vcpus: u32,
    mem_mib: u64,
    stock: u32,
    burst_concurrency: usize,
    burst_samples: usize,
    density_batch: usize,
    density_runs: usize,
    density_settle: Duration,
    network: bool,
}

fn env_number<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(format!("AGENTRUN_ACCEPTANCE_LEVELS_{name}"))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(default)
}

impl Settings {
    fn from_env() -> Result<Settings, String> {
        let levels = match std::env::var("AGENTRUN_ACCEPTANCE_LEVELS") {
            Ok(text) if !text.trim().is_empty() => {
                let named: Vec<String> = text
                    .split(',')
                    .map(|level| level.trim().to_owned())
                    .filter(|level| !level.is_empty())
                    .collect();
                if let Some(unknown) = named.iter().find(|level| !ALL.contains(&level.as_str())) {
                    return Err(format!(
                        "AGENTRUN_ACCEPTANCE_LEVELS names `{unknown}`, not one of {ALL:?}"
                    ));
                }
                // Run order is the levels' own, whatever the variable's.
                ALL.iter()
                    .filter(|level| named.iter().any(|n| n == *level))
                    .map(|level| (*level).to_owned())
                    .collect()
            }
            _ => ALL.iter().map(|level| (*level).to_owned()).collect(),
        };
        let network = match std::env::var("AGENTRUN_ACCEPTANCE_LEVELS_NETWORK") {
            Ok(text) if text == "native" => true,
            Ok(text) if text.is_empty() || text == "none" => false,
            Ok(text) => {
                return Err(format!(
                    "AGENTRUN_ACCEPTANCE_LEVELS_NETWORK is `{text}`: only `native` or none"
                ));
            }
            Err(_) => false,
        };
        Ok(Settings {
            levels,
            samples: env_number("SAMPLES", 30usize).max(1),
            warmup: env_number("WARMUP", 3usize),
            exec_samples: env_number("EXEC_SAMPLES", 1000usize).max(1),
            vcpus: env_number("VCPUS", 2u32).max(1),
            mem_mib: env_number("MEM_MIB", 2048u64).max(128),
            stock: env_number("STOCK", 4u32).max(1),
            burst_concurrency: env_number("BURST_CONCURRENCY", 32usize).max(1),
            burst_samples: env_number("BURST_SAMPLES", 256usize).max(1),
            density_batch: env_number("DENSITY_BATCH", 16usize).max(1),
            density_runs: env_number("DENSITY_RUNS", 3usize).max(1),
            density_settle: Duration::from_secs(env_number("DENSITY_SETTLE_SECS", 20u64)),
            network,
        })
    }

    /// The network every create and the warm profile name, where the run names one.
    fn network(&self) -> Option<Value> {
        self.network.then(|| {
            json!({
                "egress_mode": "native",
                "adapter_profile_version": 1,
                "inspection": "http_tls_sni",
                "policy": {"restrictions": []}
            })
        })
    }

    fn boot_source(&self) -> Value {
        json!({
            "kind": "boot",
            "template": TEMPLATE,
            "vcpus": self.vcpus,
            "mem_mib": self.mem_mib
        })
    }

    fn create(&self, source: Value, warm: &str) -> Result<CreateSandboxRequest, String> {
        let mut request = json!({"source": source, "delivery": {"warm": warm}});
        if let Some(network) = self.network() {
            request["network"] = network;
        }
        model(request)
    }

    fn boot(&self) -> Result<CreateSandboxRequest, String> {
        self.create(self.boot_source(), "never")
    }

    fn startup(&self) -> Result<CreateSandboxRequest, String> {
        self.create(
            json!({"kind": "restore", "from": {"kind": "startup"}, "template": TEMPLATE}),
            "never",
        )
    }
}

/// A population's statistics, nearest rank, in microseconds, with every sample.
pub fn population(samples: &[Duration]) -> Value {
    let mut us: Vec<u64> = samples
        .iter()
        .map(|sample| u64::try_from(sample.as_micros()).unwrap_or(u64::MAX))
        .collect();
    us.sort_unstable();
    let rank = |p: f64| -> u64 {
        if us.is_empty() {
            return 0;
        }
        // Nearest rank: the smallest sample at or above `p` of the population.
        let at = ((p * us.len() as f64).ceil() as usize).clamp(1, us.len());
        us[at - 1]
    };
    let mean = if us.is_empty() {
        0
    } else {
        us.iter().sum::<u64>() / us.len() as u64
    };
    json!({
        "count": us.len(),
        "min_us": us.first().copied().unwrap_or(0),
        "p50_us": rank(0.50),
        "p90_us": rank(0.90),
        "p99_us": rank(0.99),
        "max_us": us.last().copied().unwrap_or(0),
        "mean_us": mean,
        "samples_us": us,
    })
}

fn ms(stats: &Value, key: &str) -> f64 {
    stats[key].as_u64().unwrap_or(0) as f64 / 1000.0
}

fn print_level(name: &str, stats: &Value) {
    eprintln!(
        "{name}: p50 {:.2} ms, p90 {:.2} ms, p99 {:.2} ms [{:.2}-{:.2}] n={}",
        ms(stats, "p50_us"),
        ms(stats, "p90_us"),
        ms(stats, "p99_us"),
        ms(stats, "min_us"),
        ms(stats, "max_us"),
        stats["count"].as_u64().unwrap_or(0)
    );
}

/// `MemAvailable` of the host, in KiB.
fn mem_available_kib() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|kib| kib.parse().ok())
}

/// The host's load as the report records it at a level's start and end.
fn host_state() -> Value {
    let read = |path: &str| {
        std::fs::read_to_string(path)
            .ok()
            .map(|t| t.trim().to_owned())
    };
    let mut vmms = 0usize;
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            if let Ok(comm) = std::fs::read_to_string(entry.path().join("comm"))
                && (comm.starts_with("firecracker") || comm.starts_with("cloud-hyperviso"))
            {
                vmms += 1;
            }
        }
    }
    json!({
        "loadavg": read("/proc/loadavg"),
        "pressure_cpu": read("/proc/pressure/cpu"),
        "pressure_io": read("/proc/pressure/io"),
        "mem_available_kib": mem_available_kib(),
        "vmm_processes": vmms,
    })
}

/// `MemAvailable` once it holds still: two reads 2 s apart within 32 MiB, at most 60 s.
fn settled_available() -> Option<u64> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut last = mem_available_kib()?;
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let now = mem_available_kib()?;
        if now.abs_diff(last) <= 32 * 1024 || Instant::now() > deadline {
            return Some(now);
        }
        last = now;
    }
}

/// The kept series of the node's metrics, the control process's and the remote process's, each
/// summed over its labels.
fn counters(node: &Node) -> BTreeMap<String, f64> {
    let Ok(metrics) = node.merged_metrics() else {
        return BTreeMap::new();
    };
    let mut kept = BTreeMap::new();
    for line in metrics.0.lines() {
        if line.starts_with('#') {
            continue;
        }
        let Some((series, value)) = line.rsplit_once(' ') else {
            continue;
        };
        let name = series.split('{').next().unwrap_or(series);
        if !KEPT.contains(&name) {
            continue;
        }
        let Ok(value) = value.parse::<f64>() else {
            continue;
        };
        *kept.entry(series.to_owned()).or_insert(0.0) += value;
    }
    kept
}

/// What moved on the node between two readings: each phase, operation or wait that ran, its
/// count and mean, the counters that moved, and the restores' peak.
fn breakdown(before: &BTreeMap<String, f64>, after: &BTreeMap<String, f64>) -> Value {
    let delta = |series: &str| {
        after.get(series).copied().unwrap_or(0.0) - before.get(series).copied().unwrap_or(0.0)
    };
    let mut timed = serde_json::Map::new();
    let mut moved = serde_json::Map::new();
    for series in after.keys() {
        if let Some(head) = series.split('{').next()
            && let Some(stem) = head.strip_suffix("_sum")
        {
            let labels = &series[head.len()..];
            let count = delta(&format!("{stem}_count{labels}"));
            if count > 0.0 {
                timed.insert(
                    format!("{stem}{labels}"),
                    json!({
                        "count": count,
                        "mean_ms": delta(series) / count * 1000.0,
                    }),
                );
            }
        } else if series.contains("_total") {
            let moved_by = delta(series);
            if moved_by != 0.0 {
                moved.insert(series.clone(), json!(moved_by));
            }
        }
    }
    let peak = after
        .iter()
        .filter(|(series, _)| series.starts_with("agentrun_restores_held_peak"))
        .map(|(_, value)| *value)
        .fold(0.0, f64::max);
    json!({"timed": timed, "moved": moved, "restores_held_peak": peak})
}

/// The VMMs of the node that host a VM: the live count leaves the stock's out.
fn hosting_vmms(node: &Node) -> usize {
    node.host.live().len()
}

/// Waits for every VMM that hosts a VM to end.
fn until_no_vmm(node: &Node) -> Outcome {
    crate::node::until(
        "every VMM that hosts a VM ends",
        Duration::from_secs(120),
        || hosting_vmms(node) == 0,
    )
}

async fn delete_quietly(client: &Client, id: &agentrun_sdk::SandboxId) {
    let _ = client.delete_sandbox(id).await;
}

/// Creates by `request`, `warmup` unmeasured then `samples` measured, each deleted after its
/// span; each must be served from `served`.
async fn creates(
    client: &Client,
    request: &CreateSandboxRequest,
    served: &str,
    warmup: usize,
    samples: usize,
) -> Result<Vec<Duration>, String> {
    let mut spans = Vec::with_capacity(samples);
    for round in 0..warmup + samples {
        let start = Instant::now();
        let created = client.create_sandbox(request).await;
        let span = start.elapsed();
        let created = created.ctx("a create")?;
        let from = serde_json::to_value(created.served_from).ctx("served_from")?;
        let id = id_of(&created)?;
        delete_quietly(client, &id).await;
        ensure!(
            from == json!(served),
            "a create of the level was served from {from}, not {served}"
        );
        if round >= warmup {
            spans.push(span);
        }
    }
    Ok(spans)
}

fn level_template(node: &Node, settings: &Settings, report: &mut Value) -> Outcome {
    let client = node.client()?;
    let request = settings.boot()?;
    let spans = node.block_on(creates(
        &client,
        &request,
        "template",
        settings.warmup,
        settings.samples,
    ))?;
    report["stats"] = population(&spans);
    Ok(())
}

fn level_snapshot(node: &Node, settings: &Settings, report: &mut Value) -> Outcome {
    let start = Instant::now();
    let built = crate::raw::call_within(
        node.api,
        "POST",
        &format!("/v1/templates/{TEMPLATE}/startup"),
        crate::node::ADMIN_TOKEN,
        &[],
        Some(&json!({"vcpus": settings.vcpus, "mem_mib": settings.mem_mib})),
        Duration::from_secs(600),
    )?;
    ensure!(
        built.status == 200,
        "the startup build answered {} {}",
        built.status,
        built.body
    );
    report["build_ms"] = json!(start.elapsed().as_millis());
    let client = node.client()?;
    let request = settings.startup()?;
    let spans = node.block_on(creates(
        &client,
        &request,
        "snapshot",
        settings.warmup,
        settings.samples,
    ))?;
    report["stats"] = population(&spans);
    Ok(())
}

fn level_exec(node: &Node, settings: &Settings, report: &mut Value) -> Outcome {
    let client = node.client()?;
    let request = settings.boot()?;
    let (spans, posture) = node.block_on(async {
        let id = id_of(&client.create_sandbox(&request).await.ctx("create")?)?;
        let result = async {
            let agent = client.agent(&id).await.ctx("connect to the guest agent")?;
            let posture = agent
                .run(&ExecRequest::new(["/bin/sh", "-c", POSTURE]))
                .await
                .ctx("the posture probe")?;
            let posture = String::from_utf8_lossy(&posture.stdout).into_owned();
            // The simulated backend's guest is the host, whose `true` may live only in /usr/bin.
            let truth = if crate::real::is_real() {
                "/bin/true"
            } else {
                "/usr/bin/true"
            };
            let mut spans = Vec::with_capacity(settings.exec_samples);
            for round in 0..settings.warmup + settings.exec_samples {
                let start = Instant::now();
                let output = agent.run(&ExecRequest::new([truth])).await;
                let span = start.elapsed();
                let output = output.ctx("an exec")?;
                ensure!(
                    output.exit_code == 0,
                    "an exec answered {}",
                    output.exit_code
                );
                if round >= settings.warmup {
                    spans.push(span);
                }
            }
            Ok::<_, String>((spans, posture))
        }
        .await;
        delete_quietly(&client, &id).await;
        result
    })?;
    eprintln!("the guest process's posture:\n{posture}");
    report["posture"] = json!(posture);
    report["stats"] = population(&spans);
    Ok(())
}

/// The guest's boot and machine IDs.
async fn identity(
    client: &Client,
    id: &agentrun_sdk::SandboxId,
) -> Result<(String, String), String> {
    let (code, out) = crate::steps::exec(
        client,
        id,
        &[
            "/bin/sh",
            "-c",
            "cat /proc/sys/kernel/random/boot_id; cat /etc/machine-id 2>/dev/null || echo none",
        ],
    )
    .await?;
    ensure!(code == 0, "reading the guest's boot ID answered {code}");
    let mut lines = out.lines().map(|line| line.trim().to_owned());
    Ok((
        lines.next().unwrap_or_default(),
        lines.next().unwrap_or_default(),
    ))
}

async fn ready_stock(client: &Client) -> u64 {
    match client.get_warm_profile(PROFILE).await {
        Ok(profile) => serde_json::to_value(&profile)
            .ok()
            .and_then(|profile| profile["ready"].as_u64())
            .unwrap_or(0),
        Err(_) => 0,
    }
}

fn level_warm(node: &Node, settings: &Settings, report: &mut Value) -> Outcome {
    let client = node.client()?;
    let mut profile = json!({"source": settings.boot_source(), "count": settings.stock});
    if let Some(network) = settings.network() {
        profile["network"] = network;
    }
    let profile: WarmProfileRequest = model(profile)?;
    let request = settings.create(settings.boot_source(), "prefer")?;
    let result = node.block_on(async {
        client
            .set_warm_profile(PROFILE, &profile)
            .await
            .ctx("set the warm profile")?;
        let mut spans = Vec::with_capacity(settings.samples);
        let mut missed = 0usize;
        let mut identities: Vec<(String, String)> = Vec::new();
        for round in 0..settings.warmup + settings.samples {
            // The stock is built outside the spans.
            let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
            while ready_stock(&client).await < 1 {
                if tokio::time::Instant::now() > deadline {
                    return Err("the warm profile holds no ready stock after 120 s".to_owned());
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let start = Instant::now();
            let taken = client.create_sandbox(&request).await;
            let span = start.elapsed();
            let taken = taken.ctx("a take")?;
            let from = serde_json::to_value(taken.served_from).ctx("served_from")?;
            let id = id_of(&taken)?;
            // A simulated guest has no kernel of its own, so no boot ID tells two takes apart.
            if from == json!("warm") && crate::real::is_real() && identities.len() < 2 {
                identities.push(identity(&client, &id).await?);
            }
            delete_quietly(&client, &id).await;
            if round < settings.warmup {
                continue;
            }
            if from == json!("warm") {
                spans.push(span);
            } else {
                missed += 1;
            }
        }
        if let [a, b] = identities.as_slice() {
            ensure!(
                a.0 != b.0,
                "two takes share the boot {}: stock is one guest served twice",
                a.0
            );
        }
        Ok::<_, String>((spans, missed, identities))
    });
    node.block_on(async {
        let _ = client.delete_warm_profile(PROFILE).await;
    });
    let (spans, missed, identities) = result?;
    report["missed_takes"] = json!(missed);
    report["identities"] = json!(identities);
    report["stats"] = population(&spans);
    ensure!(
        !spans.is_empty(),
        "no take was served from stock ({missed} missed)"
    );
    Ok(())
}

/// The refusals a burst retries, by code.
const RETRYABLE: [&str; 5] = [
    "capacity_unavailable",
    "network_unavailable",
    "resource_exhausted",
    "unavailable",
    "too_many_requests",
];

fn level_burst(node: &Node, settings: &Settings, report: &mut Value) -> Outcome {
    let client = node.client()?;
    let request = settings.startup()?;
    // The level needs the startup checkpoint; the snapshot level builds it, and so does this
    // one where it runs alone.
    if !settings.levels.iter().any(|level| level == "snapshot") {
        let built = crate::raw::call_within(
            node.api,
            "POST",
            &format!("/v1/templates/{TEMPLATE}/startup"),
            crate::node::ADMIN_TOKEN,
            &[],
            Some(&json!({"vcpus": settings.vcpus, "mem_mib": settings.mem_mib})),
            Duration::from_secs(600),
        )?;
        ensure!(
            built.status == 200,
            "the startup build answered {} {}",
            built.status,
            built.body
        );
    }
    let total = settings.burst_samples;
    let (spans, refused, window) = node.block_on(async {
        let left = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(total));
        let mut workers = tokio::task::JoinSet::new();
        let start = Instant::now();
        for _ in 0..settings.burst_concurrency {
            let client = client.clone();
            let request = request.clone();
            let left = std::sync::Arc::clone(&left);
            workers.spawn(async move {
                let mut spans = Vec::new();
                let mut refused: BTreeMap<String, usize> = BTreeMap::new();
                let mut failures = 0usize;
                loop {
                    let taken = left.fetch_update(
                        std::sync::atomic::Ordering::AcqRel,
                        std::sync::atomic::Ordering::Acquire,
                        |n| n.checked_sub(1),
                    );
                    if taken.is_err() {
                        break;
                    }
                    let begun = Instant::now();
                    match client.create_sandbox(&request).await {
                        Ok(created) => {
                            spans.push(begun.elapsed());
                            if let Ok(id) = id_of(&created) {
                                delete_quietly(&client, &id).await;
                            }
                        }
                        Err(error) => {
                            let code = code_of(&error);
                            if RETRYABLE.contains(&code.as_str()) {
                                *refused.entry(code).or_insert(0) += 1;
                                // The sample is retried.
                                left.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                                tokio::time::sleep(Duration::from_millis(5)).await;
                            } else {
                                failures += 1;
                                if failures > 3 {
                                    return Err(format!("a burst create failed: {error}"));
                                }
                            }
                        }
                    }
                }
                Ok::<_, String>((spans, refused))
            });
        }
        let mut spans = Vec::with_capacity(total);
        let mut refused: BTreeMap<String, usize> = BTreeMap::new();
        while let Some(joined) = workers.join_next().await {
            let (worker_spans, worker_refused) = joined.ctx("a burst worker")??;
            spans.extend(worker_spans);
            for (code, n) in worker_refused {
                *refused.entry(code).or_insert(0) += n;
            }
        }
        Ok::<_, String>((spans, refused, start.elapsed()))
    })?;
    let per_sec = spans.len() as f64 / window.as_secs_f64().max(1e-6);
    eprintln!(
        "burst: {} creates at concurrency {} in {:.2} s: {per_sec:.1} creates/s; refused {refused:?}",
        spans.len(),
        settings.burst_concurrency,
        window.as_secs_f64()
    );
    report["concurrency"] = json!(settings.burst_concurrency);
    report["creates_per_sec"] = json!(per_sec);
    report["refused"] = json!(refused);
    report["stats"] = population(&spans);
    Ok(())
}

fn level_density(node: &Node, settings: &Settings, report: &mut Value) -> Outcome {
    if mem_available_kib().is_none() {
        report["skipped"] = json!("the host has no /proc/meminfo");
        return Ok(());
    }
    let client = node.client()?;
    let request = settings.boot()?;
    let mut per_sandbox = Vec::with_capacity(settings.density_runs);
    for _ in 0..settings.density_runs {
        let before = settled_available().ok_or("MemAvailable unreadable")?;
        let ids = node.block_on(async {
            let mut creates = tokio::task::JoinSet::new();
            for _ in 0..settings.density_batch {
                let client = client.clone();
                let request = request.clone();
                creates.spawn(async move { client.create_sandbox(&request).await });
            }
            let mut ids = Vec::new();
            let mut failed = None;
            while let Some(joined) = creates.join_next().await {
                match joined.ctx("a density create")? {
                    Ok(created) => ids.push(id_of(&created)?),
                    Err(error) => failed = Some(error.to_string()),
                }
            }
            Ok::<_, String>((ids, failed))
        });
        let (ids, failed) = ids?;
        std::thread::sleep(settings.density_settle);
        let after = settled_available().ok_or("MemAvailable unreadable")?;
        node.block_on(async {
            for id in &ids {
                delete_quietly(&client, id).await;
            }
        });
        until_no_vmm(node)?;
        if let Some(error) = failed {
            return Err(format!("a density create failed: {error}"));
        }
        let held = before.saturating_sub(after) / ids.len().max(1) as u64;
        per_sandbox.push(held);
    }
    eprintln!("density: KiB of MemAvailable per idle sandbox, per batch: {per_sandbox:?}");
    report["batch"] = json!(settings.density_batch);
    report["kib_per_sandbox"] = json!(per_sandbox);
    Ok(())
}

/// The levels bench's own pause level against one node, for as long as a test may take.
pub fn measure_pause() -> Outcome {
    let mut node = Node::new(NodeSetup::standalone("node-a"))?;
    node.start()?;
    let endpoint = format!("http://{}", node.api);
    let args = agentrun_bench::levels::args::LevelArgs::parse_from([
        "agentrun-bench",
        "--level=pause",
        "--warmup=1",
        "--samples=3",
        "--paused-secs=1",
        "--paired-network=false",
        "--vcpus=1",
        "--mem-mib=512",
        "--template",
        TEMPLATE,
        "--endpoint",
        &endpoint,
        "--token",
        crate::node::TENANT_TOKEN,
    ]);
    let report = agentrun_bench::levels::run::run(&args, None).ctx("the pause level")?;
    ensure!(report.failure.is_none(), "{:?}", report.failure);
    for step in ["pause", "resume", "first-command"] {
        let count = report.populations.get(step).map(|spans| spans.count);
        ensure!(count == Some(3), "{step}: {:?}", report.populations);
    }
    // The wait between the two is no part of either.
    let resumed = report.wall().map(|spans| spans.p50_us);
    let own = report.populations.get("resume").map(|spans| spans.p50_us);
    ensure!(resumed == own, "the level's own figure is {resumed:?}");
    Ok(())
}

/// The scenario: every chosen level on one standalone node, the report written where the run
/// keeps it.
pub fn measure_levels() -> Outcome {
    let settings = Settings::from_env()?;
    // The density level holds a batch of idle sandboxes at once and the warm level its stock:
    // the node admits them whatever the host's CPUs and `/tmp`.
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = crate::node::sim_room();
    let mut node = Node::new(setup)?;
    node.start()?;
    let mut levels = serde_json::Map::new();
    let started = host_state();
    let mut failures = Vec::new();
    for level in &settings.levels {
        let mut report = json!({});
        report["host_before"] = host_state();
        let before = counters(&node);
        let result = match level.as_str() {
            "template" => level_template(&node, &settings, &mut report),
            "snapshot" => level_snapshot(&node, &settings, &mut report),
            "exec" => level_exec(&node, &settings, &mut report),
            "warm" => level_warm(&node, &settings, &mut report),
            "burst" => level_burst(&node, &settings, &mut report),
            "density" => level_density(&node, &settings, &mut report),
            other => Err(format!("no level {other}")),
        };
        report["node"] = breakdown(&before, &counters(&node));
        report["host_after"] = host_state();
        if let Err(error) = &result {
            report["error"] = json!(error);
            failures.push(format!("{level}: {error}"));
        } else if report["stats"].is_object() {
            print_level(level, &report["stats"]);
        }
        let ended = until_no_vmm(&node);
        if let Err(error) = ended {
            failures.push(format!("after {level}: {error}"));
        }
        levels.insert(level.clone(), report);
    }
    let backend = format!("{:?}", crate::real::backend()).to_lowercase();
    let document = json!({
        "backend": backend,
        "commit": std::env::var("AGENTRUN_ACCEPTANCE_COMMIT").ok(),
        "settings": {
            "samples": settings.samples,
            "warmup": settings.warmup,
            "exec_samples": settings.exec_samples,
            "vcpus": settings.vcpus,
            "mem_mib": settings.mem_mib,
            "stock": settings.stock,
            "burst_concurrency": settings.burst_concurrency,
            "burst_samples": settings.burst_samples,
            "density_batch": settings.density_batch,
            "density_runs": settings.density_runs,
            "network": settings.network,
        },
        "host_start": started,
        "host_end": host_state(),
        "levels": levels,
    });
    let path = std::env::var_os("AGENTRUN_ACCEPTANCE_LEVELS_REPORT")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            crate::real::is_real()
                .then(|| crate::real::kit().ok())
                .flatten()
                .map(|kit| kit.logs.join(format!("levels-{backend}.json")))
        });
    if let Some(path) = path {
        let text = serde_json::to_string_pretty(&document).ctx("the report")?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("the levels report: {}", path.display());
    }
    ensure!(failures.is_empty(), "{}", failures.join("; "));
    Ok(())
}
