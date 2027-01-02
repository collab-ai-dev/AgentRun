//! A changed sandbox published as its template's next version, four times over: what the sandbox's
//! kernel shows of its tree is what a boot of the version shows, path by path. The fourth version
//! has as many layers as a root may, so the last change is folded into one.
//!
//! The guest's overlay is the judge. A program in the guest makes the changes that a tenant can
//! make and that an encoder can get wrong: ACLs, capabilities, names of one file, moved, replaced and
//! removed directories, changes under one that moved, holes, scattered blocks, the older block map, names of any bytes, a tree
//! 1,500 levels deep. It then lists every path with its mode, owner, attributes, times, names and
//! data, before the publication and in a sandbox of the version.

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_sdk::data_plane::ExecRequest;
use agentrun_sdk::{Client, SandboxId};
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::sh;
use crate::overlays::{boot, publish_version, publish_version_with, publishes};
use crate::runner::Outcome;
use crate::steps::{Ctx, exec, id_of, model};

const PROGRAM: &str = include_str!("published/tree.py");
/// How many differing paths a failure names.
const NAMED: usize = 12;

async fn guest(client: &Client, id: &SandboxId, verb: &str) -> Outcome {
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let request = ExecRequest::new(["/usr/bin/python3", "-c", PROGRAM, verb]);
    let output = tokio::time::timeout(Duration::from_secs(300), agent.run(&request))
        .await
        .ctx("the guest's program")?
        .ctx("exec")?;
    ensure!(
        output.exit_code == 0,
        "the guest's program ends {} at `{verb}`: {}",
        output.exit_code,
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

/// What the guest shows of its root, by path.
async fn listing(client: &Client, id: &SandboxId) -> Result<BTreeMap<String, String>, String> {
    guest(client, id, "list").await?;
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let lines = agent
        .download_bytes("/tmp/listing")
        .await
        .ctx("read the listing")?;
    let lines = String::from_utf8(lines).ctx("the listing")?;
    let split = lines.lines().filter_map(|line| line.split_once(' '));
    Ok(split
        .map(|(path, seen)| (path.to_owned(), seen.to_owned()))
        .collect())
}

fn name(path: &str) -> String {
    let bytes = hex::decode(path).unwrap_or_default();
    let name = String::from_utf8_lossy(&bytes).into_owned();
    match name.char_indices().nth(80) {
        Some((at, _)) => format!("{}… ({} bytes)", &name[..at], bytes.len()),
        None => name,
    }
}

/// The paths that the two listings show otherwise.
fn differences(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) -> Vec<String> {
    let gone = (before.iter()).filter_map(|(path, seen)| match after.get(path) {
        None => Some(format!("{}: gone, was {seen}", name(path))),
        Some(now) if now != seen => Some(format!("{}: {now}, was {seen}", name(path))),
        Some(_) => None,
    });
    let new = (after.iter())
        .filter(|(path, _)| !before.contains_key(*path))
        .map(|(path, seen)| format!("{}: new, {seen}", name(path)));
    gone.chain(new).collect()
}

pub fn published_trees() -> Outcome {
    crate::real::needs_real("the changes are read back through a guest's overlay")?;
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        ..CellSetup::default()
    })?;
    let tenant = cell.tenant.ok_or("no tenant")?;
    let root = &crate::real::kit()?.sdk_root_manifest;
    cell.register_root_template("tree", root, None)?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let mut sandbox = boot(&client, &format!("{tenant}/tree")).await?;
        if !publishes(&client, &sandbox, "tree").await? {
            return Ok(());
        }
        let changes = ["first", "second", "third", "fourth"];
        for (version, change) in (2..).zip(changes) {
            guest(&client, &sandbox, change).await?;
            let before = listing(&client, &sandbox).await?;
            ensure!(
                before.len() > 1_000,
                "the guest lists {} paths",
                before.len()
            );
            let done = publish_version(&client, &sandbox, "tree").await?;
            ensure!(done["version"] == json!(version), "it registered {done}");
            let next = boot(&client, &format!("{tenant}/tree@{version}")).await?;
            let after = listing(&client, &next).await?;
            let wrong = differences(&before, &after);
            ensure!(
                wrong.is_empty(),
                "version {version} shows {} of {} paths otherwise:\n{}",
                wrong.len(),
                before.len(),
                wrong[..wrong.len().min(NAMED)].join("\n")
            );
            println!("version {version}: {} paths as published", before.len());
            let _ = client.delete_sandbox(&sandbox).await;
            sandbox = next;
        }
        let (code, _) = exec(&client, &sandbox, &["/bin/true"]).await?;
        ensure!(code == 0, "a command in the last version ends {code}");
        Ok(())
    })
}

/// Counts in memory and on the disk, and tells where the two differ.
const COUNTER: &str = include_str!("published/counter.py");

/// What the counter of `id` says of itself: its count, the looks that differed with the first of
/// them, and the longest time between two looks.
async fn counted(client: &Client, id: &SandboxId) -> Result<(u64, String, f64), String> {
    let (code, said) = sh(client, id, "cat /run/counter").await?;
    let words: Vec<&str> = said.split_whitespace().collect();
    let [count, wrong, first, longest] = words[..] else {
        return Err(format!("the counter's status reads {code} `{said}`"));
    };
    let differs = match wrong {
        "0" => String::new(),
        wrong => format!("{wrong} looks differ, the first {first}"),
    };
    let number = |what: &str, text: &str| format!("the counter's {what} reads `{text}`");
    Ok((
        count.parse().map_err(|_| number("count", count))?,
        differs,
        longest
            .parse()
            .map_err(|_| number("longest pause", longest))?,
    ))
}

/// A process counts in memory and on the disk while its sandbox is published with its memory as the
/// next version. In the source, and in a guest started from the version, the process goes on and
/// finds on the disk what it remembers.
pub fn published_with_memory() -> Outcome {
    crate::real::needs_real("a guest's own process compares its memory with its disk")?;
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        ..CellSetup::default()
    })?;
    let tenant = cell.tenant.ok_or("no tenant")?;
    let root = &crate::real::kit()?.sdk_root_manifest;
    cell.register_root_template("counted", root, None)?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let source = boot(&client, &format!("{tenant}/counted")).await?;
        let start = format!(
            "cat > /root/counter.py <<'END'\n{COUNTER}\nEND\n\
             (setsid python3 /root/counter.py > /run/counter.log 2>&1 &) ; \
             for i in $(seq 100); do [ -s /run/counter ] && exit 0; sleep 0.1; done; \
             cat /run/counter.log; exit 1"
        );
        let (code, said) = sh(&client, &source, &start).await?;
        ensure!(code == 0, "the counter did not start: {said}");
        if !publishes(&client, &source, "counted").await? {
            return Ok(());
        }
        let (before, ..) = counted(&client, &source).await?;
        let done = publish_version_with(&client, &source, "counted", "source").await?;
        ensure!(done["version"] == json!(2), "it registered {done}");
        let (after, differs, longest) = counted(&client, &source).await?;
        ensure!(after > before, "the source's counter stands at {after}");
        ensure!(differs.is_empty(), "in the source {differs}");
        println!(
            "  the source counted from {before} to {after}, at most {longest} ms between two looks"
        );

        let started = client
            .create_sandbox(&model(json!({
                "source": {
                    "kind": "restore",
                    "from": {"kind": "startup"},
                    "template": format!("{tenant}/counted@2"),
                },
            }))?)
            .await
            .ctx("a start from the version")?;
        let started = id_of(&started)?;
        let (first, differs, _) = counted(&client, &started).await?;
        ensure!(differs.is_empty(), "in the version {differs}");
        ensure!(
            first > before,
            "the version's counter reads {first}, and its source had counted to {before} before"
        );
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let (last, differs, _) = counted(&client, &started).await?;
        ensure!(last > first, "the version's counter stands at {last}");
        ensure!(differs.is_empty(), "in the version, later, {differs}");
        println!("  the version went on from {first} to {last}");
        for id in [&source, &started] {
            client.delete_sandbox(id).await.ctx("the delete")?;
        }
        Ok(())
    })
}
