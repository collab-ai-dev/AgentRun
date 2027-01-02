//! further.41-primed-template: the commands that a template names for its startup build.
//!
//! The application of the template is ready a while after its start. Its commands run in the build's
//! guest once it is ready, in their order, as the application's user, in its directory and with the
//! sandbox's environment: a sandbox that is restored from the checkpoint has what they left on its
//! disk and in its memory, once, though a build runs them a second time in a guest of its own to
//! learn what they read. A sandbox that boots has none of it. A command that fails, and one that
//! runs past its time, each end their build with their number and what they said, and the template
//! has no checkpoint then.

use agentrun_sdk::models::CreateSandboxRequest;
use agentrun_sdk::{Client, SandboxId, SandboxQuery, TemplateName};
use serde_json::{Value, json};

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::runner::Outcome;
use crate::steps::{Ctx, exec, id_of, model};

/// The application: it is ready one second after its start.
const RUNS: &str = "sleep 1; echo up > /tmp/app-ready; exec sleep 86400";
/// Tells whether the application was ready, and who calls it with which environment and where.
const FIRST: &str = r#"read up < /tmp/app-ready && echo "$up $PRIMED_BY" >> /tmp/primed"#;
const SECOND: &str = "id -un >> /tmp/primed && pwd > /dev/shm/primed-in";
/// What both leave.
const LOOK: &str = "cat /tmp/primed /dev/shm/primed-in 2> /dev/null; true";

fn command(script: &str, timeout_ms: u64) -> Value {
    json!({"argv": ["/bin/sh", "-c", script], "timeout_ms": timeout_ms})
}

/// Registers the template `name`, whose startup build runs `prime`.
fn register(cell: &Cell, name: &str, prime: &[Value]) -> Outcome {
    let start = json!({
        "argv": ["/bin/sh", "-c", RUNS],
        "env": {"PRIMED_BY": "template"},
        "user": "nobody",
        "cwd": "/var/tmp",
        "readiness": {
            "probe": {"kind": "exec", "argv": ["test", "-e", "/tmp/app-ready"]},
            "period_ms": 100, "timeout_secs": 60
        },
        "envd": false,
        "prime": prime
    });
    cell.register_root_template(name, &crate::real::kit()?.root_manifest, Some(start))
}

/// What the commands left in a sandbox that starts from `source` of `template`; the sandbox ends.
async fn left_by(
    client: &Client,
    template: &TemplateName,
    source: Value,
) -> Result<String, String> {
    let mut source = source;
    source["template"] = json!(template.to_string());
    let request: CreateSandboxRequest = model(json!({"source": source}))?;
    let created = (client.create_sandbox(&request).await).ctx("create a sandbox")?;
    let id: SandboxId = id_of(&created)?;
    let (code, left) = exec(client, &id, &["/bin/sh", "-c", LOOK]).await?;
    ensure!(
        code == 0,
        "the look at what is left ended with {code}: {left}"
    );
    (client.delete_sandbox(&id).await).ctx("delete the sandbox")?;
    Ok(left)
}

pub(crate) fn primed_template() -> Outcome {
    crate::real::needs_real("the commands of a startup build run in a real guest")?;
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        node: crate::node::disk_room(),
        ..CellSetup::default()
    })?;
    let startup = || json!({"kind": "restore", "from": {"kind": "startup"}});

    register(
        &cell,
        "primed",
        &[command(FIRST, 10_000), command(SECOND, 10_000)],
    )?;
    let (client, template) = crate::r2::prepare_registered(&cell, "primed")?;
    cell.block_on(async {
        for round in 1..=2 {
            let left = left_by(&client, &template, startup()).await?;
            ensure!(
                left == "up template\nnobody\n/var/tmp\n",
                "restore {round} from the startup checkpoint holds {left:?}"
            );
        }
        let left = left_by(&client, &template, json!({"kind": "boot"})).await?;
        ensure!(left.is_empty(), "a boot of the template holds {left:?}");
        Ok::<_, String>(())
    })?;

    for (name, second, said) in [
        (
            "refused",
            command("echo not today >&2; exit 3", 10_000),
            "exited with 3: not today",
        ),
        ("slow", command("sleep 30", 500), "ran past its 500 ms"),
    ] {
        register(&cell, name, &[command("true", 10_000), second])?;
        let Err(error) = crate::r2::prepare_registered(&cell, name) else {
            return Err(format!("the startup build of {name} succeeded"));
        };
        eprintln!("the build of {name}: {error}");
        ensure!(
            error.contains("command 1 of the template's prime") && error.contains(said),
            "the startup build of {name} does not say what failed: {error}"
        );
        let tenant = cell.tenant.ok_or("the cell names no tenant `acme`")?;
        let template = TemplateName::new(tenant, name).ctx("template name")?;
        let restored = cell.block_on(left_by(&client, &template, startup()));
        ensure!(
            restored.is_err(),
            "{name} has a startup checkpoint after its build failed"
        );
    }
    let listed = cell
        .block_on(client.list_sandboxes(&SandboxQuery::default()))
        .ctx("list the sandboxes")?;
    ensure!(
        listed.sandboxes.is_empty(),
        "the builds left {} sandboxes",
        listed.sandboxes.len()
    );
    Ok(())
}
