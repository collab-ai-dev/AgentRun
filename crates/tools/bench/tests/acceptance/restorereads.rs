//! further.40-what-a-restore-asks: what a restore asks the object store for, by how much of the
//! template its node was given ahead.
//!
//! Two nodes, and a store that tells which bytes of which object it sent. One node builds the
//! template's startup checkpoint and then takes no sandbox. The other is given the template at
//! `head`, at `hot` and at `full`, one after the other, and each time a sandbox starts there from the
//! checkpoint once the node has what the level names. The documents, the bitmaps and the indexes are
//! at hand from `head` on: a restore asks for the checkpoint's root once at most, and for nothing
//! that the store sent before. At `full` it asks for nothing at all.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use agentrun_mount_server::fake_s3::{FakeS3, Sent};
use agentrun_sdk::models::{CreateSandboxRequest, TemplateDistributionRequest};
use agentrun_sdk::{Client, TemplateName};
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::node::{Node, until};
use crate::runner::Outcome;
use crate::steps::{Ctx, exec, id_of, model};

/// How long a node may take to have what a level names.
const GIVEN: Duration = Duration::from_secs(180);
/// A store that is asked for nothing for so long is asked for nothing more.
const STILL: Duration = Duration::from_secs(3);

/// What the node that builds nothing says once it has what a level names: each line, and a part of it.
type Said = &'static [(&'static str, &'static str)];

const LEVELS: [(&str, Said); 3] = [
    ("head", &[("a pushed startup checkpoint is ready", "")]),
    ("hot", &[("a hot fill ended", "key=\"hot-memory-")]),
    (
        "full",
        &[
            ("a hydration fill ended", "key=memory-sha256:"),
            ("a hydration fill ended", "key=rootfs-sha256:"),
            ("a pushed template's pull ended", "level=Full"),
        ],
    ),
];

/// What the store sent for one restore.
#[derive(Debug, Default)]
struct Asked {
    /// The roots of checkpoints.
    roots: usize,
    /// The template's own objects, which a pull of it may fetch behind the restore.
    of_the_template: usize,
    /// The other objects, and the bytes of both.
    others: usize,
    bytes: u64,
    /// What of the others it had sent before.
    again: Vec<String>,
}

fn asked(before: &[Sent], now: &[Sent], template: &BTreeSet<String>) -> Asked {
    let mut asked = Asked::default();
    for (at, sent) in now.iter().enumerate() {
        asked.bytes += sent.bytes.end - sent.bytes.start;
        if sent.key.starts_with("roots/") {
            asked.roots += 1;
            continue;
        }
        if template.contains(&sent.key) {
            asked.of_the_template += 1;
            continue;
        }
        asked.others += 1;
        let meets = |had: &&Sent| {
            had.key == sent.key
                && had.bytes.start < sent.bytes.end
                && sent.bytes.start < had.bytes.end
        };
        if let Some(had) = before.iter().chain(&now[..at]).find(meets) {
            let (key, bytes) = (&sent.key, &sent.bytes);
            asked
                .again
                .push(format!("{key} {bytes:?} after {:?}", had.bytes));
        }
    }
    asked
}

/// Waits until the store is asked for nothing any more.
fn still(store: &FakeS3, sent: &mut Vec<Sent>) -> Outcome {
    let mut last = Instant::now();
    until("the store is asked for nothing any more", GIVEN, || {
        let more = store.take_answers();
        if !more.is_empty() {
            last = Instant::now();
            sent.extend(more);
        }
        last.elapsed() >= STILL
    })
}

fn give(cell: &Cell, client: &Client, template: &TemplateName, level: &str) -> Outcome {
    cell.block_on(async {
        let request: TemplateDistributionRequest = model(json!({"level": level}))?;
        let given = client.set_template_distribution(template, &request).await;
        given.map(drop).ctx("distribute the template")
    })
}

fn is_given(node: &Node, level: &str, said: Said) -> Outcome {
    let says = |(line, part): &(&str, &str)| {
        let lines = node.log_lines("control", line);
        lines.iter().any(|line| line.contains(part))
    };
    let all = format!("the node that built nothing has the template at `{level}`");
    until(&all, GIVEN, || said.iter().all(says)).map_err(|error| {
        let told: Vec<String> = ["a pushed", "a hot fill", "a hydration fill"]
            .into_iter()
            .flat_map(|line| node.log_lines("control", line))
            .collect();
        format!("{error}; it told {told:?}")
    })
}

pub fn what_a_restore_asks() -> Outcome {
    crate::real::needs_real("a guest's memory and disk are read as it starts")?;
    let store = FakeS3::start("restore-reads", "restorereadsaccess");
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        node: format!(
            "{}\n[hydration]\nautomatic = false\n[remote_block.range_provider]\nenabled = false\n",
            crate::forkpeer::origin_lines(&store)
        ),
        ..CellSetup::default()
    })?;
    let runs = "touch /started; exec sleep 86400";
    cell.register_running_template("base", runs, "test -e /started")?;
    let of_the_template = crate::origintrouble::fill(&cell, &store)?;
    // A name is given `hot` as it is registered. Its checkpoint is not there yet.
    let tenant = cell.tenant.ok_or("the cell names no tenant `acme`")?;
    let template = TemplateName::new(tenant, "base").ctx("template name")?;
    give(&cell, &cell.client(0)?, &template, LEVELS[0].0)?;
    let (client, template) = crate::r2::prepare_registered(&cell, "base")?;
    let built = cell
        .nodes
        .iter()
        .position(|node| node.control_log_holds("a startup checkpoint's first reads are recorded"));
    let built = built.ok_or("no node built the checkpoint")?;
    let node = &cell.nodes[1 - built];

    let mut sent = Vec::new();
    let mut wrong = Vec::new();
    for (at, (level, said)) in LEVELS.into_iter().enumerate() {
        if at > 0 {
            give(&cell, &client, &template, level)?;
        }
        is_given(node, level, said)?;
        if at == 0 {
            let name = &cell.nodes[built].setup.name;
            let answer = crate::rest::evacuate(&cell, name, 30)?;
            let (status, body) = (answer.status, answer.body);
            ensure!(status < 300, "{name} is not evacuated: {status} {body}");
        }
        still(&store, &mut sent)?;
        let now = cell.block_on(async {
            let request: CreateSandboxRequest = model(json!({"source": {
                "kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()
            }}))?;
            let created = client.create_sandbox(&request).await;
            let id = id_of(&created.ctx("a restore of the startup checkpoint")?)?;
            let (code, out) = exec(&client, &id, &["/bin/echo", level]).await?;
            let said = format!("{level}\n");
            ensure!(code == 0 && out == said, "echo answered {code} {out:?}");
            let now = store.take_answers();
            client.delete_sandbox(&id).await.ctx("end the sandbox")?;
            Ok::<_, String>(now)
        })?;
        let cost = asked(&sent, &now, &of_the_template);
        println!(
            "  {level}: the store sent {} roots, {} pieces of the checkpoint's objects and {} of the \
             template's, {} bytes in all; {} pieces a second time",
            cost.roots,
            cost.others,
            cost.of_the_template,
            cost.bytes,
            cost.again.len()
        );
        if cost.roots > 1 {
            wrong.push(format!("at `{level}` it asked for {} roots", cost.roots));
        }
        if !cost.again.is_empty() {
            let again = cost.again.join(", ");
            wrong.push(format!("at `{level}` it asked again for {again}"));
        }
        if level == "full" && !now.is_empty() {
            wrong.push(format!("at `{level}` it asked for {now:?}"));
        }
        sent.extend(now);
    }
    ensure!(wrong.is_empty(), "{}", wrong.join("; "));
    Ok(())
}
