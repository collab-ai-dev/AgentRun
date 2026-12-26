//! The churn level: `--population` slots that each create a guest, run one command in it, keep it
//! for a while, end it and start again. It says what the turnover of a held population costs, and
//! what the node keeps of each guest that ended: every gauge of the node that counts something is
//! sampled, and none may grow.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_sdk::models::CreateSandboxRequest;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::levels::args::LevelArgs;
use crate::levels::error::{LevelsError, NodeSnafu, Result};
use crate::levels::node::Node;
use crate::levels::report::{LevelReport, Population};
use crate::soak::{Rule, Sizes, Slope, counts_of, growing, rule_of};

/// Between two samples of the sizes.
const SAMPLE_EVERY: Duration = Duration::from_secs(10);
/// How long the node may take to give back what the load held.
const DRAIN: Duration = Duration::from_secs(120);

/// The churn level's figures.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChurnFigures {
    /// Guests at once.
    pub population: u32,
    /// Guests that lived and ended, those of the warm-up left out.
    pub lives: u64,
    /// The steps that failed, by step; each slot went on.
    pub failures: BTreeMap<String, u64>,
    /// Why the first of each of them failed.
    pub first_failures: BTreeMap<String, String>,
    /// The line through each size after the warm-up.
    pub slopes: BTreeMap<String, Slope>,
    /// The sizes that stayed above what they were before the load.
    pub left: Vec<String>,
}

#[derive(Debug, Default)]
struct Tally {
    is_over: AtomicBool,
    /// When a life ended, and the spans of its create, its command and its end.
    lives: Mutex<Vec<(Instant, [Duration; 3])>>,
    /// How often each step failed, and why it did first.
    failures: Mutex<BTreeMap<String, (u64, String)>>,
}

impl Tally {
    fn failed(&self, step: &str, why: &LevelsError) {
        let mut failures = self.failures.lock();
        let (count, _) = (failures.entry(step.to_owned())).or_insert_with(|| (0, why.to_string()));
        *count += 1;
    }
}

/// How long the guest of `turn` is kept: spread evenly, and the same in every run.
fn dwell(args: &LevelArgs, turn: u64) -> Duration {
    let spread = args.dwell_spread_ms * (turn * 7_919 % 1_000) / 1_000;
    Duration::from_millis(args.dwell_ms + spread)
}

/// Runs the level; a size that grows, or that the end leaves behind, fails it.
pub(crate) async fn churn(
    node: &Node,
    args: &LevelArgs,
    request: CreateSandboxRequest,
    report: &mut LevelReport,
) -> Result<()> {
    let before: BTreeMap<String, f64> = counts_of(&node.metrics().await?).collect();
    let tally = Arc::new(Tally::default());
    let began = Instant::now();
    let mut slots = tokio::task::JoinSet::new();
    for slot in 0..u64::from(args.population) {
        let (node, args, request) = (node.clone(), args.clone(), request.clone());
        let tally = Arc::clone(&tally);
        slots.spawn(async move {
            let ramp = Duration::from_secs(args.ramp_secs);
            tokio::time::sleep(ramp.mul_f64(slot as f64 / f64::from(args.population))).await;
            let mut turn = slot;
            while !tally.is_over.load(Ordering::Relaxed) {
                live_once(&node, &args, &request, turn, &tally).await;
                turn += u64::from(args.population);
            }
        });
    }

    let mut sizes = Sizes::default();
    let lasts = Duration::from_secs(args.duration_secs);
    let mut scrape_failed = None;
    while began.elapsed() < lasts && scrape_failed.is_none() {
        tokio::time::sleep(SAMPLE_EVERY.min(lasts.saturating_sub(began.elapsed()))).await;
        match node.metrics().await {
            Ok(scrape) => {
                for (name, value) in counts_of(&scrape) {
                    sizes.sample(began.elapsed().as_secs_f64(), &name, rule_of(&name), value);
                }
            }
            Err(error) => scrape_failed = Some(error),
        }
    }
    tally.is_over.store(true, Ordering::Relaxed);
    while slots.join_next().await.is_some() {}
    if let Some(error) = scrape_failed {
        return Err(error);
    }

    let left = drained(node, &before, args).await?;
    let warm = began + Duration::from_secs(args.warmup_secs);
    let judged: Vec<[Duration; 3]> = (tally.lives.lock().iter())
        .filter_map(|(ended, spans)| (*ended >= warm).then_some(*spans))
        .collect();
    let lives = judged.len() as u64;
    let secs = args.duration_secs.saturating_sub(args.warmup_secs);
    report.rate_per_sec = (secs > 0).then(|| lives as f64 / secs as f64);
    for (at, name) in ["create", "exec", "delete"].into_iter().enumerate() {
        let spans: Vec<Duration> = judged.iter().map(|spans| spans[at]).collect();
        (report.populations).insert(name.to_owned(), Population::of(&spans));
    }
    let slopes = sizes.judge(args.warmup_secs as f64);
    let mut wrong = growing(&slopes);
    wrong.extend(left.iter().cloned());
    let (mut failures, mut first_failures) = (BTreeMap::new(), BTreeMap::new());
    for (step, (count, why)) in std::mem::take(&mut *tally.failures.lock()) {
        failures.insert(step.clone(), count);
        first_failures.insert(step, why);
    }
    let failed: u64 = failures.values().sum();
    if failed * 20 > lives {
        wrong.push(format!(
            "{failed} steps failed in {lives} lives: {failures:?}, first for {first_failures:?}"
        ));
    }
    report.churn = Some(ChurnFigures {
        population: args.population,
        lives,
        failures,
        first_failures,
        slopes,
        left,
    });
    if wrong.is_empty() {
        return Ok(());
    }
    Err(ended_wrong(wrong.join("; ")))
}

fn ended_wrong(reason: String) -> LevelsError {
    NodeSnafu {
        what: "the churn",
        reason,
    }
    .build()
}

/// One guest's life. A step that fails is counted, and the slot goes on.
async fn live_once(
    node: &Node,
    args: &LevelArgs,
    request: &CreateSandboxRequest,
    turn: u64,
    tally: &Tally,
) {
    let created = match node.create(request).await {
        Ok(created) => created,
        Err(why) => {
            tally.failed("create", &why);
            // A node that refuses refuses at once: the slot does not spin.
            tokio::time::sleep(Duration::from_millis(100)).await;
            return;
        }
    };
    let ran = node
        .exec(&created.id, &args.exec_argv, args.sandbox_user.as_deref())
        .await;
    tokio::time::sleep(dwell(args, turn)).await;
    let ending = Instant::now();
    let deleted = node.delete(&created.id).await;
    let delete = ending.elapsed();
    if let Err(why) = deleted {
        tally.failed("delete", &why);
    }
    match ran {
        Ok(exec) => (tally.lives.lock()).push((Instant::now(), [created.span, exec, delete])),
        Err(why) => tally.failed("exec", &why),
    }
}

/// The counts that are still above what they were once the node had the time to give back.
async fn drained(
    node: &Node,
    before: &BTreeMap<String, f64>,
    args: &LevelArgs,
) -> Result<Vec<String>> {
    let until = Instant::now() + DRAIN;
    loop {
        let now = node.metrics().await?;
        let left = above(before, counts_of(&now), args.population);
        if left.is_empty() || Instant::now() > until {
            return Ok(left);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// The counts of `now` above those of `before`. A stock may have been filled meanwhile and a
/// cache may keep what it holds, each bounded; a population explains no more than twice itself.
fn above(
    before: &BTreeMap<String, f64>,
    now: impl Iterator<Item = (String, f64)>,
    population: u32,
) -> Vec<String> {
    let allowed = f64::from(population) * 2.0;
    let is_count = |(name, _): &(String, f64)| matches!(rule_of(name), Rule::Count(_));
    now.filter(is_count)
        .filter_map(|(name, value)| {
            let was = before.get(&name).copied().unwrap_or(0.0);
            let is_of_the_living = name.starts_with("agentrun_sandboxes");
            let most = was + if is_of_the_living { 0.0 } else { allowed };
            (value > most).then(|| format!("{name} is {value:.0}, and was {was:.0}"))
        })
        .collect()
}

#[cfg(test)]
#[path = "churn.test.rs"]
mod tests;
