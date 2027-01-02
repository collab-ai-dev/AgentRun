//! One short command, by the connection that carries it and by what it asks for.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_bench::levels::error::{NodeSnafu, Result};
use agentrun_bench::stats::Summary;
use agentrun_sdk::data_plane::{
    AgentConnection, Confinement, ExecRequest, RunAs, SandboxOptions, SessionEvent, SessionRequest,
};
use agentrun_sdk::{Error as SdkError, SandboxId};
use serde::Serialize;

use crate::Refused;
use crate::node::{Guests, failed, usage};

/// The command's measured samples and what it runs.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    /// The measured rounds; each runs every kind once.
    #[arg(long, default_value_t = 30)]
    samples: u32,
    /// The rounds before them that are not measured.
    #[arg(long, default_value_t = 3)]
    warmup: u32,
    /// The command, which has to end with 0.
    #[arg(long, num_args = 1.., default_values_t = ["/bin/true".to_owned()])]
    argv: Vec<String>,
    /// The guest's user that one kind runs the command as; without it the kind is left out.
    #[arg(long)]
    user: Option<String>,
    /// Runs the command as that user hardened and in a sandbox of its own too.
    #[arg(long, requires = "user")]
    confined: bool,
}

/// How long a sandboxed command may run.
const SANDBOXED_BOUND: Duration = Duration::from_secs(60);

impl Args {
    pub(crate) fn check(&self) -> Result<()> {
        if self.samples == 0 {
            return Err(usage("--samples is at least 1".to_owned()));
        }
        Ok(())
    }
}

/// The kinds of a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Over the connection that the run keeps.
    Kept,
    /// As another user.
    User,
    /// As that user without a capability and behind the agent's filter.
    Hardened,
    /// As that user in a sandbox of its own.
    Sandbox,
    /// In a terminal.
    Terminal,
    /// Held with all that it starts.
    WholeTree,
    /// Over a connection of its own.
    New,
}

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Kind::Kept => "kept",
            Kind::User => "user",
            Kind::Hardened => "hardened",
            Kind::Sandbox => "sandbox",
            Kind::Terminal => "terminal",
            Kind::WholeTree => "whole_tree",
            Kind::New => "new",
        }
    }
}

/// The times of a run, by kind: a new connection's parts stand beside it.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Report {
    argv: Vec<String>,
    /// Milliseconds, a sample each.
    samples_ms: BTreeMap<String, Vec<f64>>,
    summaries: BTreeMap<String, Summary>,
    pub(crate) refused: Vec<Refused>,
}

impl Report {
    pub(crate) fn text(&self) -> String {
        let mut text = format!(
            "{:<16} {:>9} {:>9} {:>9} {:>9}",
            "ms", "p50", "p90", "p99", "max"
        );
        for (name, all) in &self.summaries {
            text.push_str(&format!(
                "\n{name:<16} {:>9.3} {:>9.3} {:>9.3} {:>9.3}",
                all.p50, all.p90, all.p99, all.max
            ));
        }
        text
    }
}

impl Figures for &Report {
    fn figures(&self, metrics: &mut Metrics) {
        for (name, all) in &self.summaries {
            metrics.lower(format!("{name}/p50"), Some(all.p50), "ms");
            metrics.lower(format!("{name}/p90"), Some(all.p90), "ms");
        }
    }
}

fn ended_with(code: i64) -> Result<(), String> {
    match code {
        0 => Ok(()),
        code => Err(format!("the command ended with {code}")),
    }
}

fn said(error: SdkError) -> String {
    error.to_string()
}

async fn command(agent: &AgentConnection, request: &ExecRequest) -> Result<(), String> {
    ended_with(agent.run(request).await.map_err(said)?.exit_code)
}

async fn terminal(agent: &AgentConnection, argv: &[String]) -> Result<(), String> {
    let request = SessionRequest::pty(argv.iter().cloned(), 24, 80);
    let mut session = agent.open_session(&request).await.map_err(said)?;
    while let Some(event) = session.next().await.map_err(said)? {
        if let SessionEvent::Exit(exit) = event {
            return ended_with(exit.exit_code);
        }
    }
    Err("the terminal's stream ended before its command".to_owned())
}

/// The times of one sample, or why there is none: the kind's own, and a new connection's parts.
async fn sample(
    guests: &Guests,
    id: &SandboxId,
    kept: &AgentConnection,
    kind: Kind,
    args: &Args,
) -> Result<Vec<(&'static str, Duration)>, String> {
    let mut request = ExecRequest::new(args.argv.iter().cloned());
    let start = Instant::now();
    match kind {
        Kind::Kept => command(kept, &request).await?,
        Kind::User | Kind::Hardened | Kind::Sandbox => {
            let name = args.user.clone().unwrap_or_default();
            request.run_as = Some(RunAs::User { name });
            request.confinement = match kind {
                Kind::Hardened => Some(Confinement::Hardened),
                Kind::Sandbox => Some(Confinement::Sandbox(SandboxOptions::new(SANDBOXED_BOUND))),
                _ => None,
            };
            command(kept, &request).await?;
        }
        Kind::WholeTree => {
            request.whole_tree = true;
            command(kept, &request).await?;
        }
        Kind::Terminal => terminal(kept, &args.argv).await?,
        Kind::New => {
            let client = guests.client();
            let mut target = client.data_plane(id).await.map_err(said)?;
            let ticketed = Instant::now();
            let agent = client.connect_agent(&mut target).await.map_err(said)?;
            let connected = Instant::now();
            command(&agent, &request).await?;
            return Ok(vec![
                ("new", start.elapsed()),
                ("new/ticket", ticketed - start),
                ("new/connect", connected - ticketed),
                ("new/command", connected.elapsed()),
            ]);
        }
    }
    Ok(vec![(kind.name(), start.elapsed())])
}

/// Measures every kind in `id`.
pub(crate) async fn run(guests: &Guests, id: &SandboxId, args: &Args) -> Result<Report> {
    let mut kinds = vec![Kind::Kept, Kind::New, Kind::Terminal, Kind::WholeTree];
    if args.user.is_some() {
        kinds.push(Kind::User);
    }
    if args.confined {
        kinds.extend([Kind::Hardened, Kind::Sandbox]);
    }
    let kept = (guests.client().agent(id).await)
        .map_err(|error| failed("the connection to the guest's agent", &error))?;
    let mut samples_ms: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut refused: Vec<Refused> = Vec::new();
    for round in 0..args.warmup + args.samples {
        for kind in &kinds {
            if refused.iter().any(|refused| refused.kind == kind.name()) {
                continue;
            }
            let spans = match sample(guests, id, &kept, *kind, args).await {
                Ok(spans) => spans,
                // Without a command over the kept connection there is nothing to compare with.
                Err(reason) if *kind == Kind::Kept => {
                    return NodeSnafu {
                        what: "a command",
                        reason,
                    }
                    .fail();
                }
                Err(reason) => {
                    let kind = kind.name();
                    refused.push(Refused { kind, reason });
                    continue;
                }
            };
            if round >= args.warmup {
                for (name, took) in spans {
                    let samples = samples_ms.entry(name.to_owned()).or_default();
                    samples.push(took.as_secs_f64() * 1e3);
                }
            }
        }
    }
    Ok(report(args, samples_ms, refused))
}

fn report(args: &Args, samples_ms: BTreeMap<String, Vec<f64>>, refused: Vec<Refused>) -> Report {
    let summaries = samples_ms
        .iter()
        .filter_map(|(name, samples)| Some((name.clone(), Summary::of(samples)?)))
        .collect();
    Report {
        argv: args.argv.clone(),
        samples_ms,
        summaries,
        refused,
    }
}

#[cfg(test)]
#[path = "commands.test.rs"]
mod tests;
