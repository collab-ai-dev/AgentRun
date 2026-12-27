//! further.15-virtio-fs: a virtio-fs mount, a host directory through the node's exporter or an
//! operator's external vhost-user-fs socket, serves reads and writes both ways, refuses a busy
//! pause, detaches on an idle one and shows the host's changes on resume, ends cleanly on a
//! kill, and a socket absent or unserved is refused.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::ensure;
use crate::further::{boot_on_node, pause, sample_record, sh};
use crate::node::{Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state, until_running};

const GUEST_PATH: &str = "/mnt/shared";
const SETTLE: Duration = Duration::from_secs(60);

fn virtiofsd() -> PathBuf {
    std::env::var_os("AGENTRUN_ACCEPTANCE_VIRTIOFSD")
        .map_or_else(|| PathBuf::from("/usr/libexec/virtiofsd"), PathBuf::from)
}

fn mount(source: Value) -> Value {
    json!({
        "name": "shared",
        "guest_path": GUEST_PATH,
        "source": source,
        "snapshot_policy": "excluded"
    })
}

/// The processes whose command line holds `needle`, a forked child of one left out.
fn daemons_naming(needle: &str) -> Vec<u32> {
    let matching = |pid: u32| {
        std::fs::read(format!("/proc/{pid}/cmdline"))
            .map(|bytes| {
                bytes
                    .split(|&b| b == 0)
                    .any(|arg| String::from_utf8_lossy(arg).contains(needle))
            })
            .unwrap_or(false)
    };
    let parent = |pid: u32| -> Option<u32> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let after = &stat[stat.rfind(')')? + 1..];
        after.split_whitespace().nth(1)?.parse().ok()
    };
    let pids: Vec<u32> = std::fs::read_dir("/proc")
        .map(|dir| {
            dir.flatten()
                .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    pids.into_iter()
        .filter(|&pid| matching(pid) && !parent(pid).is_some_and(matching))
        .collect()
}

/// The exporter sockets of the node's VMM run directories.
fn exporter_sockets(node: &Node) -> Vec<String> {
    let vms = node.configuration.node.run_dir.join("virtiofsd");
    std::fs::read_dir(&vms)
        .map(|dir| {
            dir.flatten()
                .map(|entry| {
                    let path = entry.path().display().to_string();
                    format!(
                        "{path} ({} bytes; a socket path holds at most 107)",
                        path.len()
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A create with `mount`: the public route without a live filesystem, then with one, then the
/// node's own route. A refusal of the public route is a fault, pushed to `refused`.
fn boot_with_mount(
    node: &Node,
    client: &Client,
    record: &Value,
    mount: Value,
    refused: &mut Vec<String>,
) -> Result<SandboxId, String> {
    let mut errors = Vec::new();
    for live in [
        None,
        Some(json!({"delivery": "nfs", "capture": "detach_on_pause"})),
    ] {
        let mut request =
            json!({"source": {"kind": "boot", "template": TEMPLATE}, "mounts": [mount.clone()]});
        if let Some(live) = live {
            request["live_fs"] = live;
        }
        match node.block_on(client.create_sandbox(&model(request)?)) {
            Ok(created) => return id_of(&created),
            Err(error) => errors.push(crate::steps::code_of(&error) + ": " + &error.to_string()),
        }
    }
    refused.push(format!(
        "the public create refused a device mount: {errors:?}"
    ));
    let answer = boot_on_node(node, record, json!([mount]))?;
    ensure!(
        answer.status == 200 && answer.body["outcome"] == json!("ready"),
        "the node's create with the mount answered {} {}",
        answer.status,
        answer.body
    );
    let id = answer.body["sandbox"]["sandbox_id"]
        .as_str()
        .ok_or("the node's create names no sandbox")?;
    let id = SandboxId::parse(id).ctx("the sandbox ID")?;
    node.block_on(until_running(client, &id, SETTLE))?;
    Ok(id)
}

/// A create with `mount` must be refused, starting nothing.
fn refused_mount(
    node: &Node,
    client: &Client,
    record: &Value,
    mount: Value,
    what: &str,
) -> Outcome {
    let before = node.live_vmms();
    let public = node.block_on(client.create_sandbox(&model(json!({
        "source": {"kind": "boot", "template": TEMPLATE},
        "mounts": [mount.clone()]
    }))?));
    match public {
        Ok(created) => {
            let id = id_of(&created)?;
            node.block_on(async {
                let _ = client.delete_sandbox(&id).await;
            });
            return Err(format!("{what}: the create was taken"));
        }
        Err(error) if crate::steps::code_of(&error) == "unsupported_combination" => {
            // The public route refused the device mount itself: the node's own must refuse the
            // socket.
            let answer = boot_on_node(node, record, json!([mount]))?;
            ensure!(
                answer.body["outcome"] != json!("ready"),
                "{what}: the node's create was taken: {}",
                answer.body
            );
            // A body the node's schema refuses proves nothing of the mount.
            ensure!(
                !answer.body["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("breaks the")),
                "{what}: the node refused the create's body, not its mount: {}",
                answer.body
            );
        }
        Err(_) => {}
    }
    crate::node::until(
        &format!("{what}: no VMM stays"),
        Duration::from_secs(15),
        || node.live_vmms() == before,
    )
}

/// The read, write and busy checks over a mount whose host side is `export`.
async fn read_write_busy(client: &Client, id: &SandboxId, export: &Path) -> Outcome {
    let (_, fstype) = sh(
        client,
        id,
        &format!("grep ' {GUEST_PATH} ' /proc/mounts | cut -d' ' -f3"),
    )
    .await?;
    ensure!(
        fstype.trim() == "virtiofs",
        "{GUEST_PATH} is `{}`, not virtiofs",
        fstype.trim()
    );
    let (_, read) = sh(client, id, &format!("cat {GUEST_PATH}/from-host")).await?;
    ensure!(
        read.trim() == "before-pause",
        "the guest reads `{}`",
        read.trim()
    );
    let (code, _) = sh(
        client,
        id,
        &format!("echo from-guest > {GUEST_PATH}/from-guest && sync"),
    )
    .await?;
    ensure!(code == 0, "the guest's write answered {code}");
    let host = std::fs::read_to_string(export.join("from-guest")).unwrap_or_default();
    ensure!(
        host.trim() == "from-guest",
        "the host reads `{}`",
        host.trim()
    );
    // A process holding the mount refuses a pause.
    let (code, _) = sh(
        client,
        id,
        &format!("setsid sh -c 'cd {GUEST_PATH} && exec sleep 300' >/dev/null 2>&1 & sleep 1"),
    )
    .await?;
    ensure!(code == 0, "the holder answered {code}");
    match pause(client, id, json!({})).await {
        Ok(paused) => {
            return Err(format!(
                "a pause while sleep holds the mount answered `{paused}`"
            ));
        }
        Err(error) => ensure!(
            error.contains("busy") || error.contains("sleep"),
            "the busy pause's refusal names neither busy nor the holder: {error}"
        ),
    }
    let read = client.get_sandbox(id).await.ctx("get")?;
    ensure!(
        state(&read) == "running",
        "after a refused pause the sandbox is `{}`",
        state(&read)
    );
    let (_, read) = sh(
        client,
        id,
        &format!("cat {GUEST_PATH}/from-host {GUEST_PATH}/from-guest"),
    )
    .await?;
    ensure!(
        read.split_whitespace().collect::<Vec<_>>() == ["before-pause", "from-guest"],
        "after a refused pause the guest reads {read:?}"
    );
    sh(client, id, "pkill -x sleep; sleep 1").await?;
    Ok(())
}

/// An idle pause; `between` changes the host's side; the resumed guest reads the change and its
/// own write.
async fn idle_pause(
    client: &Client,
    id: &SandboxId,
    export: &Path,
    between: impl FnOnce() -> Outcome,
) -> Outcome {
    let paused = pause(client, id, json!({})).await?;
    ensure!(paused == "paused", "the idle pause answers `{paused}`");
    std::fs::write(export.join("from-host"), "after-pause\n").ctx("the host's change")?;
    between()?;
    let resumed = client
        .resume_sandbox(id, &model(json!({}))?)
        .await
        .ctx("resume")?;
    ensure!(
        state(&resumed) == "running",
        "the resume answers `{}`",
        state(&resumed)
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let (_, read) = sh(
            client,
            id,
            &format!("cat {GUEST_PATH}/from-host {GUEST_PATH}/from-guest 2>&1"),
        )
        .await?;
        if read.split_whitespace().collect::<Vec<_>>() == ["after-pause", "from-guest"] {
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "the resumed guest reads {read:?}"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// A host directory the node's exporter serves.
fn host_directory(
    node: &Node,
    client: &Client,
    record: &Value,
    export: &Path,
    refused: &mut Vec<String>,
) -> Outcome {
    let source = json!({"kind": "host_directory", "path": export.display().to_string(), "access": "shared_write"});
    let id = boot_with_mount(node, client, record, mount(source), refused)?;
    let needle = format!("--shared-dir={}", export.display());
    let daemons = daemons_naming(&needle);
    ensure!(
        daemons.len() == 1,
        "{} exporters serve the directory: {daemons:?}",
        daemons.len()
    );
    node.block_on(async {
        read_write_busy(client, &id, export).await?;
        idle_pause(client, &id, export, || Ok(())).await
    })?;
    node.block_on(async { client.delete_sandbox(&id).await.ctx("the kill") })?;
    crate::node::until("the VMM and the exporter end", SETTLE, || {
        node.live_vmms() == 0 && daemons_naming(&needle).is_empty()
    })?;
    let kept = std::fs::read_to_string(export.join("from-guest")).unwrap_or_default();
    ensure!(
        kept.trim() == "from-guest",
        "after the kill the host reads `{}`",
        kept.trim()
    );
    Ok(())
}

/// An operator's virtiofsd on its own socket.
struct Provider {
    child: Child,
}

impl Provider {
    fn start(socket: &Path, export: &Path) -> Result<Provider, String> {
        let _ = std::fs::remove_file(socket);
        let child = Command::new(virtiofsd())
            .arg(format!("--socket-path={}", socket.display()))
            .arg(format!("--shared-dir={}", export.display()))
            .arg("--cache=never")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("start {}: {e}", virtiofsd().display()))?;
        let provider = Provider { child };
        crate::node::until("the provider's socket", Duration::from_secs(10), || {
            socket.exists()
        })?;
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))
            .ctx("the provider socket's mode")?;
        Ok(provider)
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.kill();
    }
}

fn external_socket(
    node: &Node,
    client: &Client,
    record: &Value,
    dir: &Path,
    refused: &mut Vec<String>,
) -> Outcome {
    let export = dir.join("provided");
    std::fs::create_dir_all(&export).ctx("the provider's directory")?;
    std::fs::write(export.join("from-host"), "before-pause\n").ctx("the provider's file")?;
    let socket = dir.join("provider.sock");
    let mut provider = Provider::start(&socket, &export)?;
    let source = json!({"kind": "external_socket", "socket_path": socket.display().to_string(), "access": "shared_write"});
    let id = boot_with_mount(node, client, record, mount(source), refused)?;
    node.block_on(async {
        read_write_busy(client, &id, &export).await?;
        // A virtiofsd serves one connection: across the pause it is started again.
        idle_pause(client, &id, &export, || {
            provider.kill();
            provider = Provider::start(&socket, &export)?;
            Ok(())
        })
        .await
    })?;
    // The provider dies under the running guest: the guest still answers outside the mount, and
    // a kill ends it at once.
    let vmm = crate::further::vmm_of(node, &id)?;
    let run_dir = node
        .configuration
        .node
        .system_dir
        .join("vms")
        .join(vmm.backend_id.to_string());
    node.block_on(async {
        sh(
            client,
            &id,
            &format!("setsid cat {GUEST_PATH}/from-host >/dev/null 2>&1 &"),
        )
        .await?;
        provider.kill();
        let (code, out) = sh(client, &id, "echo outside").await?;
        ensure!(
            code == 0 && out.trim() == "outside",
            "with the provider gone the guest answers {code} {out:?}"
        );
        let started = Instant::now();
        tokio::time::timeout(Duration::from_secs(15), client.delete_sandbox(&id))
            .await
            .map_err(|_| "the kill outlasted 15 s with the provider gone".to_owned())?
            .ctx("the kill")?;
        eprintln!(
            "the kill with the provider gone took {:?}",
            started.elapsed()
        );
        Ok::<_, String>(())
    })?;
    crate::node::until(
        "the VMM and its run directory go",
        Duration::from_secs(15),
        || node.live_vmms() == 0 && !run_dir.exists(),
    )?;
    ensure!(socket.exists(), "the kill removed the provider's socket");
    let kept = std::fs::read_to_string(export.join("from-guest")).unwrap_or_default();
    ensure!(
        kept.trim() == "from-guest",
        "after the kill the provider's directory reads `{}`",
        kept.trim()
    );
    // An absent socket and one no daemon serves are refused.
    let absent = dir.join("absent.sock");
    refused_mount(
        node,
        client,
        record,
        mount(
            json!({"kind": "external_socket", "socket_path": absent.display().to_string(), "access": "shared_write"}),
        ),
        "an absent socket",
    )?;
    let stale = dir.join("stale.sock");
    drop(std::os::unix::net::UnixListener::bind(&stale).ctx("bind the stale socket")?);
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&stale, std::fs::Permissions::from_mode(0o600))
        .ctx("the stale socket's mode")?;
    refused_mount(
        node,
        client,
        record,
        mount(
            json!({"kind": "external_socket", "socket_path": stale.display().to_string(), "access": "shared_write"}),
        ),
        "a socket no daemon serves",
    )
}

pub fn virtio_fs() -> Outcome {
    crate::real::needs_real("a virtio-fs mount is a real VMM's vhost-user device")?;
    crate::real::refused_on(
        &[crate::real::Backend::Firecracker],
        "Firecracker has no vhost-user-fs device",
    )?;
    ensure!(
        virtiofsd().is_file(),
        "no virtiofsd at {}: set AGENTRUN_ACCEPTANCE_VIRTIOFSD",
        virtiofsd().display()
    );
    let dir = crate::node::short_dir("fs")?;
    let export = dir.path().join("export");
    std::fs::create_dir_all(&export).ctx("the export")?;
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&export, std::fs::Permissions::from_mode(0o777))
        .ctx("the export's mode")?;
    std::fs::write(export.join("from-host"), "before-pause\n").ctx("the host's file")?;
    let mut setup = NodeSetup::standalone("node-a");
    // The operator lists each path: the export, and the sockets of the steps below.
    let mut listed = vec![export.display().to_string()];
    for socket in ["provider.sock", "absent.sock", "stale.sock"] {
        listed.push(dir.path().join(socket).display().to_string());
    }
    setup.extra = format!(
        "\n[vmm]\nvirtiofsd = {:?}\n\n[mounts]\nhost_paths = {listed:?}\n",
        virtiofsd().display().to_string()
    );
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    let record = sample_record(&node, &client)?;
    refused_mount(
        &node,
        &client,
        &record,
        mount(
            json!({"kind": "host_directory", "path": dir.path().display().to_string(), "access": "shared_write"}),
        ),
        "a directory that the operator does not list",
    )?;
    let mut refused = Vec::new();
    let mut faults = Vec::new();
    if let Err(fault) = host_directory(&node, &client, &record, &export, &mut refused) {
        faults.push(format!(
            "the host directory: {fault}; its exporter sockets: {:?}",
            exporter_sockets(&node)
        ));
    }
    if let Err(fault) = external_socket(&node, &client, &record, dir.path(), &mut refused) {
        faults.push(format!("the external socket: {fault}"));
    }
    faults.extend(refused);
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
