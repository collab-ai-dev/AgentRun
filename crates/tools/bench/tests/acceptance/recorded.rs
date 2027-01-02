//! v13.recorder-network: a startup build runs two guests, the one it captures and a recorder that
//! starts from the capture. Their application says something to an address outside and to one of
//! the node's own, over and over, and the template's command for the build says something too.
//!
//! - The recorder's connections go out as the build's do, and neither guest reaches the node.
//! - A control process that is killed while the recorder runs leaves no guest of the build. Its cell
//!   asks for the same build again, which then succeeds.

use std::time::{Duration, Instant};

use agentrun_sdk::models::{OperationState, TemplateStartupRequest};
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::isolation::{HEARD_PORT, NODE_PORT, OwnAddress, WITNESS, heard, own_address, witness};
use crate::node::until;
use crate::runner::Outcome;
use crate::steps::{Ctx, model};

/// How long a build may take until its recorder speaks, and a killed one until its guest is gone.
const BOUND: Duration = Duration::from_secs(120);
/// How long the template's command goes on after it spoke: the kill comes meanwhile.
const HOLDS: u64 = 5;
/// What the template's command says in each guest of a build.
const PRIMED: &str = "primed";
/// What each word of the application begins with.
const SPOKEN: &str = "spoken-";

/// The words heard since the first `from`.
fn since(from: usize) -> Vec<String> {
    heard().split_off(from)
}

/// Where the second guest of a build, its recorder, ran the template's command.
fn recorder_spoke(words: &[String]) -> Option<usize> {
    let mut primed = (words.iter().enumerate()).filter(|(_, word)| *word == PRIMED);
    primed.nth(1).map(|(at, _)| at)
}

pub fn recorder_network() -> Outcome {
    crate::real::needs_real(
        "the recorder is a guest whose connections the egress workers and nf_tables carry",
    )?;
    witness()?;
    let denied = own_address();
    let own = OwnAddress::add(&denied)?;
    let mut cell = Cell::new(&CellSetup::default())?;
    let tenant = cell.tenant.ok_or("the cell names no tenant")?;
    let mut start = crate::cell::plain_start();
    let speaks = format!(
        "n=0; while :; do n=$((n+1)); echo {SPOKEN}$n | nc -w 2 {denied} {NODE_PORT}; \
         echo {SPOKEN}$n | nc -w 2 {WITNESS} {HEARD_PORT}; sleep 0.2; done"
    );
    start["argv"] = json!(["/bin/sh", "-c", speaks]);
    // The first connection of a guest may come before its network carries any.
    let primes = format!(
        "for i in 1 2 3 4 5; do echo {PRIMED} | nc -w 2 {WITNESS} {HEARD_PORT} && break; \
         sleep 1; done; sleep {HOLDS}"
    );
    start["prime"] = json!([{"argv": ["/bin/sh", "-c", primes], "timeout_ms": 60_000}]);
    let root = &crate::real::kit()?.root_manifest;
    cell.register_root_template("speaks", root, Some(start))?;

    let before = heard().len();
    let (client, template) = crate::r2::prepare_registered(&cell, "speaks")?;
    let words = since(before);
    let recorder = recorder_spoke(&words)
        .ok_or_else(|| format!("no second guest of the build was heard: {words:?}"))?;
    ensure!(
        words.iter().filter(|word| *word == PRIMED).count() == 2,
        "the template's command ran in other than two guests: {words:?}"
    );
    let went_on = words[recorder..]
        .iter()
        .filter(|word| word.starts_with(SPOKEN));
    let went_on = went_on.count();
    ensure!(
        went_on > 1,
        "the recorder's application was heard {went_on} times: {words:?}"
    );
    ensure!(
        own.accepted() == 0,
        "the node's own address took {} connections of the build's guests",
        own.accepted()
    );
    println!(
        "  a build's guests were heard {} times, {went_on} of them its recorder's application",
        words.len()
    );

    // Another size is another build.
    let before = heard().len();
    let request: TemplateStartupRequest = model(json!({"vcpus": 1, "mem_mib": 640}))?;
    let build = cell
        .block_on(client.prepare_template_startup(&template, &request))
        .ctx("ask for another startup checkpoint")?;
    until("the next build's recorder runs", BOUND, || {
        recorder_spoke(&since(before)).is_some()
    })
    .map_err(|why| format!("{why}: {:?}", since(before)))?;
    ensure!(
        cell.nodes[0].live_vmms() == 1,
        "{} VMMs run while the recorder does",
        cell.nodes[0].live_vmms()
    );
    let killed = Instant::now();
    cell.nodes[0].restart()?;
    until("the recorder's VMM is gone", BOUND, || {
        cell.nodes[0].live_vmms() == 0
    })?;
    println!(
        "  the recorder is gone {:.1} s after the control process was killed",
        killed.elapsed().as_secs_f64()
    );
    let query = json!({"tenant_id": tenant.as_str(), "cursor": null, "limit": 100,
        "states": ["terminal_local"]});
    let left = cell.nodes[0].internal("POST", "/internal/v1/sandboxes/query", Some(&query))?;
    ensure!(
        left.status == 200 && left.body["sandboxes"].as_array().is_some_and(Vec::is_empty),
        "the node still knows of a guest of the build: {} {}",
        left.status,
        left.body
    );
    // The node forgot the build, and its cell asks it for the same one again.
    let ended = cell
        .block_on(client.wait_operation(&build.operation_id, Duration::from_secs(1), BOUND))
        .ctx("the build whose node was killed")?;
    ensure!(
        ended.state == OperationState::Succeeded,
        "the build whose node was killed ended {:?}: {:?}",
        ended.state,
        ended.error
    );
    let words = since(before);
    let primed = words.iter().filter(|word| *word == PRIMED).count();
    ensure!(
        primed == 4,
        "the template's command ran in {primed} guests, not in two of each build: {words:?}"
    );
    ensure!(
        own.accepted() == 0,
        "the node's own address took {} connections of the builds' guests",
        own.accepted()
    );
    Ok(())
}
