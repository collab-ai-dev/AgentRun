//! The pause level: one guest paused with its memory, left alone, resumed and asked at once for a
//! command. A resume that grows with the time paused, or a first command that pays for what the
//! resume left out, shows here; each step has a population of its own, and no sum of them.

use std::time::Duration;

use agentrun_sdk::SandboxId;

use crate::levels::args::LevelArgs;
use crate::levels::error::Result;
use crate::levels::node::Node;
use crate::levels::report::{LevelReport, Population};
use crate::levels::run::one_guest;

/// The steps of one round, each a population of the report.
const STEPS: [&str; 3] = ["pause", "resume", "first-command"];

/// Runs the level in `--sandbox`, else in one guest booted for it.
pub(crate) async fn pause(node: &Node, args: &LevelArgs, report: &mut LevelReport) -> Result<()> {
    let (id, created) = one_guest(node, args).await?;
    let mut spans: [Vec<Duration>; STEPS.len()] = Default::default();
    let outcome = rounds(node, args, &id, &mut spans).await;
    if created {
        node.delete(&id).await?;
    }
    outcome?;
    for (step, spans) in STEPS.into_iter().zip(&spans) {
        (report.populations).insert(step.to_owned(), Population::of(spans));
    }
    Ok(())
}

async fn rounds(
    node: &Node,
    args: &LevelArgs,
    id: &SandboxId,
    spans: &mut [Vec<Duration>; STEPS.len()],
) -> Result<()> {
    // The guest answers a command before it is paused: a first pause of a guest that still
    // starts would time its start.
    let user = args.sandbox_user.as_deref();
    node.exec(id, &args.exec_argv, user).await?;
    for round in 0..args.warmup + args.samples() {
        let paused = node.pause(id).await?;
        tokio::time::sleep(Duration::from_secs(args.paused_secs)).await;
        let resumed = node.resume(id).await?;
        let first = node.exec(id, &args.exec_argv, user).await?;
        if round >= args.warmup {
            for (spans, span) in spans.iter_mut().zip([paused, resumed, first]) {
                spans.push(span);
            }
        }
    }
    Ok(())
}
