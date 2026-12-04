//! The CLI as a client: the `agentrun` binary of this workspace, built into the same target
//! directory where it is not there yet, run as a child process against a node or a cell.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use serde_json::Value;

use crate::ensure;
use crate::runner::{Outcome, Scenario};
use crate::steps::Ctx;

/// The CLI scenarios.
pub fn catalog() -> Vec<Scenario> {
    vec![
        Scenario::run(
            "r1.cli.lifecycle",
            "R1",
            "The CLI creates, lists, execs and deletes on a standalone node",
            r1_cli,
        ),
        Scenario::run(
            "r1.cli.pause-resume",
            "R1",
            "The CLI pauses and resumes a sandbox of a standalone node",
            r1_cli_pause,
        ),
        Scenario::run(
            "r2.cli.lifecycle",
            "R2",
            "The CLI creates, execs and deletes through a cell",
            r2_cli,
        ),
    ]
}

/// The `agentrun` binary: `AGENTRUN_CLI`, else the one beside this test's profile directory,
/// built there first where it is missing.
fn binary() -> Result<PathBuf, String> {
    static BUILT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            if let Some(path) = std::env::var_os("AGENTRUN_CLI") {
                return Ok(PathBuf::from(path));
            }
            let exe = std::env::current_exe().ctx("this test's path")?;
            // <target>/<profile>/deps/<test>
            let profile = exe
                .parent()
                .and_then(|deps| deps.parent())
                .ok_or("no profile directory above this test")?;
            let candidate = profile.join("agentrun");
            if candidate.exists() {
                return Ok(candidate);
            }
            let target = profile
                .parent()
                .ok_or("no target directory above the profile")?;
            let cargo = option_env!("CARGO").unwrap_or("cargo");
            let status = Command::new(cargo)
                .args([
                    "build",
                    "-q",
                    "-p",
                    "agentrun-cli",
                    "--bin",
                    "agentrun",
                    "--target-dir",
                ])
                .arg(target)
                .current_dir(env!("CARGO_MANIFEST_DIR"))
                .status()
                .ctx("build the CLI")?;
            ensure!(status.success(), "the CLI's build failed: {status}");
            ensure!(
                candidate.exists(),
                "the CLI's build left no {}",
                candidate.display()
            );
            Ok(candidate)
        })
        .clone()
}

/// Runs the CLI with `arguments` against `endpoint`: its standard output, or its failure.
fn run(endpoint: &str, token: &str, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new(binary()?)
        .args(["--endpoint", endpoint, "--output", "json"])
        .args(arguments)
        .env("AGENTRUN_TOKEN", token)
        .output()
        .ctx("run the CLI")?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    ensure!(
        output.status.success(),
        "`agentrun {}` failed ({}): {}{}",
        arguments.join(" "),
        output.status,
        stdout,
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(stdout)
}

fn json(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| format!("the CLI's JSON {text:?}: {e}"))
}

fn pause_resume(endpoint: &str, token: &str) -> Outcome {
    let created = json(&run(
        endpoint,
        token,
        &["sandbox", "create", "--template", crate::node::TEMPLATE],
    )?)?;
    let id = created["sandbox_id"]
        .as_str()
        .ok_or_else(|| format!("the create names no sandbox: {created}"))?
        .to_owned();
    run(endpoint, token, &["sandbox", "pause", &id])?;
    run(endpoint, token, &["sandbox", "resume", &id])?;
    let read = json(&run(endpoint, token, &["sandbox", "get", &id])?)?;
    ensure!(
        read["state"] == "running",
        "after the resume the sandbox is {}",
        read["state"]
    );
    Ok(())
}

fn r1_cli_pause() -> Outcome {
    let node = crate::node::Node::standalone("node-a")?;
    pause_resume(&format!("http://{}", node.api), crate::node::TENANT_TOKEN)
}

fn lifecycle(endpoint: &str, token: &str, pause: bool) -> Outcome {
    let created = json(&run(
        endpoint,
        token,
        &["sandbox", "create", "--template", crate::node::TEMPLATE],
    )?)?;
    let id = created["sandbox_id"]
        .as_str()
        .ok_or_else(|| format!("the create names no sandbox: {created}"))?
        .to_owned();
    ensure!(
        created["state"] == "running",
        "the create answers {}",
        created["state"]
    );
    let listed = run(endpoint, token, &["sandbox", "list"])?;
    ensure!(listed.contains(&id), "the list does not name {id}");
    let echoed = run(
        endpoint,
        token,
        &["sandbox", "exec", &id, "--", "/bin/echo", "from-cli"],
    )?;
    ensure!(echoed.contains("from-cli"), "the exec printed {echoed:?}");
    if pause {
        run(endpoint, token, &["sandbox", "pause", &id])?;
        run(endpoint, token, &["sandbox", "resume", &id])?;
        let read = json(&run(endpoint, token, &["sandbox", "get", &id])?)?;
        ensure!(
            read["state"] == "running",
            "after the resume the sandbox is {}",
            read["state"]
        );
    }
    run(endpoint, token, &["sandbox", "delete", &id])?;
    Ok(())
}

fn r1_cli() -> Outcome {
    let node = crate::node::Node::standalone("node-a")?;
    lifecycle(
        &format!("http://{}", node.api),
        crate::node::TENANT_TOKEN,
        false,
    )
}

fn r2_cli() -> Outcome {
    let cell = crate::cell::Cell::new(&crate::cell::CellSetup {
        nodes: 2,
        replicas: 1,
        ..crate::cell::CellSetup::default()
    })?;
    lifecycle(
        &format!("http://{}", cell.replicas[0].address),
        crate::cell::ACME_TOKEN,
        false,
    )
}
