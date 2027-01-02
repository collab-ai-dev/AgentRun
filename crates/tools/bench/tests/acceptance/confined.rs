//! further.39-confined-commands: what a command may do in a real guest at each confinement, and what
//! becomes of a directory that sandboxed commands write into.
//!
//! A hardened command has no capability, gains none and meets the filter. A sandboxed one runs as
//! its user in namespaces of its own: it sees no other process, writes nothing of the guest, has the
//! network it asked for and ends at its deadline. What it writes into a workspace is read as a layer
//! and reaches the directory with a commit alone, also after a pause and a resume.

use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::{
    Confinement, ExecRequest, RunAs, SandboxNetwork, SandboxOptions, SessionEvent, SessionRequest,
};
use agentrun_sdk::{Client, SandboxId};
use serde_json::json;

use crate::ensure;
use crate::further::{pause_resume, sh};
use crate::node::{Node, NodeSetup};
use crate::runner::Outcome;
use crate::steps::{Ctx, create_running, id_of};

/// The user of the confined commands.
const USER: &str = "nobody";
/// The longest that a sandboxed command of the scenario runs.
const BOUND: Duration = Duration::from_secs(60);
/// The directory that the workspaces are made over.
const WORK: &str = "/srv/work";
/// What a process's status says of its capabilities and of its filter.
const HELD: &str = "echo $(awk '/^(CapInh|CapPrm|CapEff|CapAmb|NoNewPrivs|Seccomp):/ {print $2}' /proc/self/status)";
/// No capability in any set, no new privileges, a filter.
const NOTHING_HELD: &str =
    "0000000000000000 0000000000000000 0000000000000000 0000000000000000 1 2";

fn sandbox() -> SandboxOptions {
    SandboxOptions::new(BOUND)
}

fn over(workspace: &str) -> SandboxOptions {
    SandboxOptions {
        workspace: Some(workspace.to_owned()),
        ..sandbox()
    }
}

/// Runs `script` as `user` at `confinement`: its exit code and its standard output.
async fn confined(
    client: &Client,
    id: &SandboxId,
    user: Option<&str>,
    confinement: Confinement,
    script: &str,
) -> Result<(i64, String), String> {
    let mut request = ExecRequest::new(["/bin/sh", "-c", script]);
    request.run_as = user.map(|name| RunAs::User {
        name: name.to_owned(),
    });
    request.confinement = Some(confinement);
    request.env = [("GREETING".to_owned(), "from the caller".to_owned())].into();
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let output = agent.run(&request).await.ctx("a confined command")?;
    if let Some(error) = output.setup_error {
        return Err(format!("the command was not set up: {error}"));
    }
    let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok((output.exit_code, said))
}

/// What `script` says at `confinement`, which has to end well.
async fn says(
    client: &Client,
    id: &SandboxId,
    confinement: Confinement,
    script: &str,
) -> Result<String, String> {
    let (code, said) = confined(client, id, Some(USER), confinement, script).await?;
    ensure!(code == 0, "`{script}` ended with {code}: {said}");
    Ok(said)
}

/// What the guest's root says to `script`.
async fn root_says(client: &Client, id: &SandboxId, script: &str) -> Result<String, String> {
    let (code, said) = sh(client, id, script).await?;
    ensure!(
        code == 0,
        "the guest's `{script}` ended with {code}: {said}"
    );
    Ok(said.trim().to_owned())
}

fn expect(what: &str, said: &str, wanted: &str) -> Outcome {
    ensure!(said == wanted, "{what}: {said:?} and not {wanted:?}");
    Ok(())
}

pub fn confined_commands() -> Outcome {
    crate::real::needs_real("a guest's kernel confines its commands")?;
    let mut node = Node::new(NodeSetup::standalone("node-a"))?;
    node.start()?;
    let client = node.client()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        hardened(&client, &id).await?;
        sandboxed(&client, &id).await?;
        in_a_terminal(&client, &id).await?;
        workspaces(&client, &id).await?;
        client.delete_sandbox(&id).await.ctx("delete").map(|_| ())
    })
}

async fn hardened(client: &Client, id: &SandboxId) -> Outcome {
    for user in [None, Some(USER)] {
        let run =
            async |script: &str| confined(client, id, user, Confinement::Hardened, script).await;
        let who = user.unwrap_or("root");
        let (_, held) = run(HELD).await?;
        expect(&format!("hardened as {who}"), &held, NOTHING_HELD)?;
        // None that a program of another mode could take up.
        let (_, bounds) = run("awk '/^CapBnd:/ {print $2}' /proc/self/status").await?;
        expect("what it may gain", &bounds, "0000000000000000")?;
        let (code, said) = run("mount -t tmpfs none /mnt 2>&1").await?;
        ensure!(code != 0, "a hardened command of {who} mounted: {said}");
        let (_, said) = run("echo $GREETING").await?;
        expect("its environment", &said, "from the caller")?;
    }
    Ok(())
}

async fn sandboxed(client: &Client, id: &SandboxId) -> Outcome {
    let inside = || Confinement::Sandbox(sandbox());
    let guest = root_says(client, id, &format!("id -u {USER}")).await?;
    expect(
        "the sandbox's user",
        &says(client, id, inside(), "id -u").await?,
        &guest,
    )?;
    expect(
        "sandboxed",
        &says(client, id, inside(), HELD).await?,
        NOTHING_HELD,
    )?;
    expect(
        "its environment",
        &says(client, id, inside(), "echo $GREETING").await?,
        "from the caller",
    )?;
    // bubblewrap's own, the shell and what the shell starts.
    let seen = says(client, id, inside(), "ls /proc | grep -c '^[0-9]'").await?;
    let seen: u32 = seen.parse().ctx("the processes that it sees")?;
    ensure!(seen <= 5, "a sandboxed command sees {seen} processes");

    for place in ["/etc", "/usr", "/var/tmp", "/"] {
        let script = format!("touch {place}/confined 2>/dev/null && echo written || echo refused");
        let said = says(client, id, inside(), &script).await?;
        expect(&format!("a write to {place}"), &said, "refused")?;
    }
    says(client, id, inside(), "echo its own > /tmp/confined").await?;
    let guest = root_says(client, id, "ls /tmp | grep -c confined || true").await?;
    expect("what the guest sees of its /tmp", &guest, "0")?;

    let interfaces = "ls /sys/class/net 2>/dev/null; awk 'NR > 2 {print $1}' /proc/net/dev";
    let alone = says(client, id, inside(), interfaces).await?;
    let counted = "awk 'NR > 2' /proc/net/dev | wc -l";
    expect(
        "the interfaces of a network of its own",
        &says(client, id, inside(), counted).await?,
        "1",
    )?;
    let shared = Confinement::Sandbox(SandboxOptions {
        network: SandboxNetwork::Shared,
        ..sandbox()
    });
    let guest = root_says(client, id, counted).await?;
    let said = says(client, id, shared, counted).await?;
    expect("the interfaces of the guest's network", &said, &guest)?;
    println!("  a sandboxed command sees {seen} processes and the interfaces {alone:?}");

    let bound = Duration::from_millis(700);
    let asked = Instant::now();
    let short = Confinement::Sandbox(SandboxOptions::new(bound));
    let (code, _) = confined(client, id, Some(USER), short, "sleep 30").await?;
    let took = asked.elapsed();
    ensure!(
        code == 137 && took >= bound && took < Duration::from_secs(10),
        "a command past its deadline ended with {code} after {took:?}"
    );
    let left = root_says(client, id, "ps | grep -c '[s]leep 30' || true").await?;
    expect("what it leaves", &left, "0")
}

/// A terminal of a sandboxed shell: it is one, and it ends as its shell does.
async fn in_a_terminal(client: &Client, id: &SandboxId) -> Outcome {
    let mut request = SessionRequest::pty(["/bin/sh", "-c", "test -t 0 && id -u; exit 7"], 24, 80);
    request.run_as = Some(RunAs::User {
        name: USER.to_owned(),
    });
    request.confinement = Some(Confinement::Sandbox(sandbox()));
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let mut session = agent.open_session(&request).await.ctx("a terminal")?;
    let mut said = Vec::new();
    while let Some(event) = session.next().await.ctx("a terminal's stream")? {
        match event {
            SessionEvent::Output { data, .. } => said.extend_from_slice(&data),
            SessionEvent::Exit(exit) => {
                let said = String::from_utf8_lossy(&said);
                ensure!(
                    exit.exit_code == 7 && !said.trim().is_empty(),
                    "a sandboxed terminal ended with {}: {said:?}",
                    exit.exit_code
                );
                return Ok(());
            }
            _ => {}
        }
    }
    Err("the terminal's stream ended before its shell".to_owned())
}

async fn workspaces(client: &Client, id: &SandboxId) -> Outcome {
    root_says(
        client,
        id,
        &format!(
            "mkdir -p {WORK}/kept {WORK}/gone && echo old > {WORK}/kept/file && echo old > {WORK}/gone/file \
             && chown -R {USER} {WORK}"
        ),
    )
    .await?;
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let of_base = format!(
        "cat {WORK}/kept/file; ls {WORK}; cat {WORK}/made 2>/dev/null; stat -c %U {WORK}/made 2>/dev/null; true"
    );
    let as_it_was = root_says(client, id, &of_base).await?;

    let first = agent
        .create_workspace(WORK, Some("first"))
        .await
        .ctx("create a workspace")?;
    let change = "pwd && echo new > kept/file && echo made > made && rm -r gone";
    let said = says(client, id, Confinement::Sandbox(over(&first)), change).await?;
    expect("the directory it works in", &said, "/workspace")?;
    // Another command finds what the one before left, and the directory is as it was.
    let again = says(
        client,
        id,
        Confinement::Sandbox(over(&first)),
        "cat kept/file made; ls",
    )
    .await?;
    expect(
        "what the next command finds",
        &again,
        "new\nmade\nkept\nmade",
    )?;
    let base = root_says(client, id, &of_base).await?;
    expect("the directory before a commit", &base, &as_it_was)?;

    let layer = agent
        .diff_workspace(&first)
        .await
        .ctx("the workspace's layer")?;
    let mut names = Vec::new();
    for entry in tar::Archive::new(&layer[..])
        .entries()
        .ctx("the layer's entries")?
    {
        let entry = entry.ctx("an entry of the layer")?;
        names.push(entry.path().ctx("its path")?.display().to_string());
    }
    for wanted in [".wh.gone", "kept/file", "made"] {
        ensure!(
            (names.iter()).any(|name| name.trim_start_matches("./") == wanted),
            "the layer has no {wanted}: {names:?}"
        );
    }

    // A command holds the workspace: nobody else has it meanwhile.
    let mut request = ExecRequest::new(["/bin/sleep", "30"]);
    request.run_as = Some(RunAs::User {
        name: USER.to_owned(),
    });
    request.confinement = Some(Confinement::Sandbox(over(&first)));
    let held = agent.exec(&request).await.ctx("a command that holds it")?;
    let refused = agent.commit_workspace(&first).await;
    ensure!(
        refused.is_err(),
        "a workspace was committed under its command"
    );
    held.kill(None);
    held.wait().await.ctx("the end of its command")?;

    // The overlay is the guest's own: a pause and a resume keep it with what was written.
    pause_resume(client, id, json!({})).await?;
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let after = says(
        client,
        id,
        Confinement::Sandbox(over(&first)),
        "cat kept/file made",
    )
    .await?;
    expect("the workspace after a resume", &after, "new\nmade")?;
    let done = agent.commit_workspace(&first).await.ctx("the commit")?;
    ensure!(
        done.files_changed == 3,
        "the commit changed {} files",
        done.files_changed
    );
    let base = root_says(client, id, &of_base).await?;
    expect(
        "the directory after the commit",
        &base,
        &format!("new\nkept\nmade\nmade\n{USER}"),
    )?;
    let gone = agent.delete_workspace(&first).await.ctx("a second end")?;
    ensure!(!gone, "a committed workspace was still there");

    // One that is dropped leaves the directory alone.
    let second = agent
        .create_workspace(WORK, None)
        .await
        .ctx("another workspace")?;
    let inside = Confinement::Sandbox(over(&second));
    says(client, id, inside, "rm -r kept made").await?;
    ensure!(
        agent
            .delete_workspace(&second)
            .await
            .ctx("drop a workspace")?,
        "the dropped workspace was not there"
    );
    let left = root_says(client, id, &of_base).await?;
    expect("the directory after a drop", &left, &base)?;
    let views = root_says(
        client,
        id,
        "grep -c agentrun-workspaces /proc/mounts || true",
    )
    .await?;
    expect("the overlays left mounted", &views, "0")
}
