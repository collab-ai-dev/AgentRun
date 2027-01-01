//! r1.density.smoke: ten restored sandboxes of one application template at work, and what they still
//! hold once they rest. A change that has guests keep what they no longer need shows here first: the
//! density of a host is measured by hand, and seldom.
//!
//! - The density bench runs the load: a rest of 60 s, 300 s in which each sandbox runs a fixed list
//!   of commands with 5 s after each, a rest of 180 s. Sandbox `i` starts the list `i` times 3 s
//!   later than the first, so that ten builds do not begin together.
//! - What fails it: a command that fails, a sandbox that holds too much at rest, free lists of the
//!   guest's CPUs that are not emptied, names that the guest's kernel keeps though its caller asked
//!   for them back, a VMM that maps a file which no other maps, and a VMM that is left.
//! - The figure of ten guests is this scenario's own. Ten share less than a full host's do.

use std::path::Path;
use std::time::Duration;

use agentrun_bench::density::args::{Command, DensityArgs, RunArgs};
use agentrun_bench::density::guest::Kit;
use agentrun_bench::density::mix::Kind;
use agentrun_bench::density::replay::{Recording, Step};
use clap::Parser as _;
use serde_json::{Value, json};

use crate::ensure;
use crate::node::{Host, Node, NodeSetup};
use crate::runner::{Outcome, Scenario};
use crate::steps::Ctx;

const SANDBOXES: u32 = 10;
/// The pause after each command, and how much later each sandbox starts than the one before.
const PAUSE_MS: u64 = 5_000;
const APART_MS: u64 = 3_000;
/// The commands of a sandbox: the list ends after the window does.
const COMMANDS: usize = 60;
/// What a sandbox may hold of its VMM's leaf at rest. Guests that give nothing back hold 430 MiB and
/// more after this work.
const RESTED_MIB: f64 = 250.0;
/// What the free lists of a guest's CPUs may hold at rest.
const FREE_LISTS_KIB: u64 = 4 << 10;

/// Every kind once, the dear ones among them, then the light ones in turn.
const FIRST: [Kind; 8] = [
    Kind::Look,
    Kind::Search,
    Kind::Python,
    Kind::Write,
    Kind::Walk,
    Kind::Build,
    Kind::Install,
    Kind::Data,
];

pub fn catalog() -> Vec<Scenario> {
    vec![
        Scenario::run(
            "r1.density.smoke",
            "R1",
            "Ten restored application sandboxes at work, and what each still holds once it rests",
            smoke,
        )
        // Nine minutes of load, the startup build before it and the deletes after it.
        .within(Duration::from_secs(1_800)),
    ]
}

/// The list of the sandbox that starts as number `at`.
fn list(at: u32) -> Recording {
    let then = FIRST[..4].iter().cycle();
    let kinds = FIRST.iter().chain(then).take(COMMANDS);
    let steps = kinds
        .enumerate()
        .map(|(number, kind)| Step {
            gap_ms: if number == 0 {
                APART_MS * u64::from(at)
            } else {
                PAUSE_MS
            },
            recorded_ms: 0,
            kind: kind.as_str().to_owned(),
            command: format!("drawn={number}; {}", kind.body()),
        })
        .collect();
    Recording {
        name: format!("list-{at}"),
        steps,
    }
}

fn smoke() -> Outcome {
    crate::real::needs_real("the simulated backend's guests hold no memory of their own")?;
    let Some(kit) = crate::burst::app::kit_from_env()? else {
        return Err(format!(
            "{}it needs a kit of application templates ({})",
            crate::real::NEEDS_HOST,
            crate::burst::app::APP_TEMPLATES
        ));
    };
    crate::real::needs_cpus(SANDBOXES as usize)?;
    let template = kit
        .templates
        .first()
        .ok_or("the kit holds no template")?
        .clone();
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra.push_str(&crate::burst::app::node_lines(
        &kit,
        crate::real::backend(),
    )?);
    let mut node = Node::new(setup)?;
    node.start()?;
    let answer = crate::raw::call_within(
        node.api,
        "POST",
        &format!("/v1/templates/{}/startup", template.name),
        crate::node::ADMIN_TOKEN,
        &[],
        Some(&json!({"vcpus": 2, "mem_mib": 4096})),
        Duration::from_secs(600),
    )?;
    ensure!(
        answer.status == 200,
        "the startup build answered {} {}",
        answer.status,
        answer.body
    );
    let dir = tempfile::tempdir().ctx("a directory for the load")?;
    let lists: Vec<Recording> = (0..SANDBOXES).map(list).collect();
    let text = serde_json::to_string(&lists).ctx("the lists")?;
    std::fs::write(dir.path().join(format!("{}.json", template.id)), text).ctx("the lists")?;
    let args = arguments(
        &node,
        &kit,
        &format!("{}={}", template.name, template.id),
        dir.path(),
    )?;
    let outcome = node
        .block_on(agentrun_bench::density::run::run(&args))
        .map_err(|error| format!("the load: {error}"))?;
    eprintln!("{}", agentrun_bench::density::run::summary(&outcome.report));
    println!("{}", outcome.report);
    ensure!(outcome.faults.is_empty(), "{}", outcome.faults.join("; "));
    let played = std::fs::read_to_string(dir.path().join("played")).ctx("the played table")?;
    judged(&outcome.report, &played)
}

fn arguments(node: &Node, kit: &Kit, template: &str, dir: &Path) -> Result<RunArgs, String> {
    let Host::Real(host) = &node.host else {
        return Err("the node runs over no real backend".to_owned());
    };
    let path = |path: &Path| path.display().to_string();
    let replayed = dir.join("played");
    let argv = [
        "agentrun-bench-density".to_owned(),
        "run".to_owned(),
        format!("--endpoint=http://{}", node.api),
        format!("--token-file={}", path(&node.root.join("tenant.token"))),
        format!("--template={template}"),
        format!("--gateway-port={}", kit.gateway_port),
        format!("--business-port={}", kit.business_port),
        format!("--creates={SANDBOXES}"),
        "--idle-secs=60".to_owned(),
        format!("--replay={}", path(dir)),
        "--replay-windows=1".to_owned(),
        "--window-secs=300".to_owned(),
        "--quiet-secs=180".to_owned(),
        // Its names go once the guest rested for a minute.
        "--idle-reclaim-secs=60".to_owned(),
        format!("--guest-sample={SANDBOXES}"),
        format!("--system-dir={}", path(&node.configuration.node.system_dir)),
        format!("--cgroup={}", path(&host.cgroup)),
        format!("--node-config={}", node.node_file()),
        format!(
            "--node-log={}",
            path(&crate::node::log_path(&node.root, "control"))
        ),
        format!("--played={}", path(&replayed)),
    ];
    match DensityArgs::try_parse_from(argv)
        .map_err(|error| error.to_string())?
        .command
    {
        Command::Run(args) => Ok(*args),
        _ => Err("the bench's flags name no run".to_owned()),
    }
}

/// What the sandboxes still hold, against the limits.
fn judged(report: &Value, played: &str) -> Outcome {
    let window = |kind: &str| {
        (report["windows"].as_array().into_iter().flatten())
            .find(|window| window["kind"] == kind)
            .ok_or_else(|| format!("the load has no window of the kind {kind}"))
    };
    let (worked, rested) = (window("replay")?, window("quiet")?);
    // A list's commands end well, or the guests did other work than this scenario's.
    let failed: Vec<&str> = played
        .lines()
        .skip(2)
        .filter(|line| line.split('\t').nth(9) != Some("0"))
        .collect();
    let mut faults = Vec::new();
    if !failed.is_empty() {
        faults.push(format!(
            "{} commands failed, the first: {:?}",
            failed.len(),
            failed[0]
        ));
    }
    let leaf = rested["cost"]["leaf_mib"].as_f64().unwrap_or(f64::MAX);
    if leaf > RESTED_MIB {
        faults.push(format!(
            "a sandbox at rest holds {leaf} MiB of its VMM's leaf, more than {RESTED_MIB}"
        ));
    }
    // Restored guests of one template that never paused map its memory and its images, and nothing
    // of their own.
    let sharing = &rested["cost"]["sharing"];
    let files = (sharing["files"].as_u64(), sharing["files_alone"].as_u64());
    if files.0.is_none_or(|files| files == 0) || files.1 != Some(0) {
        faults.push(format!(
            "the sandboxes of one template do not map one memory image: {sharing}"
        ));
    }
    let kept = |window: &Value, what: &str| {
        window["guests"][what]["p50"]
            .as_u64()
            .ok_or_else(|| format!("no guest told its {what}: {}", window["guests"]))
    };
    let lists = kept(rested, "free_lists_kib")?;
    if lists > FREE_LISTS_KIB {
        faults.push(format!(
            "the free lists of a guest's CPUs hold {lists} KiB at rest, more than {FREE_LISTS_KIB}"
        ));
    }
    let (before, after) = (kept(worked, "names_kib")?, kept(rested, "names_kib")?);
    if after * 2 > before {
        faults.push(format!(
            "a guest that asked for its caches to go still remembers {after} KiB of names at rest, \
             of {before} at the end of its work"
        ));
    }
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
