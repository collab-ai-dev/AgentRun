//! further.10-live-mounts, r2.warm-stock.live-mounts and r2.archive.disks-live-mounts: an S3
//! prefix a provider serves over NFSv3 from the node's own mount server. The provider's mount
//! limit holds, the mount's options are right, the credential never reaches the guest, pause and
//! resume detach and remount it, a kill cleans it up, running warm stock serves a take with one
//! through a cell, and a guest booted over archived disks has it before its application starts.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_mount_server::fake_s3::FakeS3;
use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::{pause, sh};
use crate::node::{Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state};

pub(crate) const BUCKET: &str = "livemount";
pub(crate) const PROVIDER: &str = "s3";
const SECRET_REF: &str = "acme-s3";
pub(crate) const ACCESS_KEY: &str = "livemountaccess";
const MAX_MOUNTS: u32 = 2;
/// How soon a write reaches the store.
pub(crate) const UPLOAD_BOUND: Duration = Duration::from_secs(30);

fn secret() -> String {
    format!("fake-secret-{ACCESS_KEY}")
}

/// Writes the provider's credential for `tenant` under `dir`.
pub(crate) fn credentials(dir: &Path, tenant: &str, store: &FakeS3) -> Outcome {
    use std::os::unix::fs::PermissionsExt as _;
    let at = dir.join(tenant);
    std::fs::create_dir_all(&at).ctx("the credentials directory")?;
    for path in [dir, at.as_path()] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .ctx("the credentials directory's mode")?;
    }
    crate::node::secret(&at.join(SECRET_REF), &store.credential())
}

pub(crate) fn mount_lines(dir: &Path, store: &FakeS3) -> Result<String, String> {
    Ok(format!(
        "\n[mounts]\ncredentials_dir = {:?}\nallow_shared_mount_server = true\n[mounts.providers.{PROVIDER}]\nkind = \"s3\"\nmax_mounts = {MAX_MOUNTS}\nserver = {:?}\nendpoint = {:?}\ncache_max_bytes = 268435456\n",
        dir.display().to_string(),
        crate::real::kit()?.agentrund.display().to_string(),
        store.endpoint()
    ))
}

pub(crate) fn provider_mount(
    name: &str,
    guest_path: &str,
    access: &str,
    cache: Option<bool>,
) -> Value {
    let mut mount = json!({
        "name": name,
        "guest_path": guest_path,
        "source": {
            "kind": "provider",
            "provider": PROVIDER,
            "volume": BUCKET,
            "subpath": format!("runs/{name}"),
            "access": access,
            "secret_ref": SECRET_REF
        },
        "snapshot_policy": "excluded"
    });
    if let Some(cache) = cache {
        mount["cache"] = json!(cache);
    }
    mount
}

pub(crate) fn create_request(mounts: Vec<Value>, capture: &str) -> Value {
    json!({
        "source": {"kind": "boot", "template": TEMPLATE},
        "mounts": mounts,
        "network": {
            "egress_mode": "native",
            "adapter_profile_version": 1,
            "inspection": "http_tls_sni",
            "policy": crate::isolation::unrestricted()
        },
        "live_fs": {"delivery": "nfs", "capture": capture}
    })
}

/// The node's mount server, as its directory shows it.
pub(crate) struct MountServer {
    dir: PathBuf,
}

impl MountServer {
    pub(crate) fn of(node: &Node) -> MountServer {
        MountServer {
            dir: node.configuration.node.system_dir.join("mount-server"),
        }
    }

    fn count(&self, sub: &str, suffix: &str) -> usize {
        std::fs::read_dir(self.dir.join(sub))
            .map(|dir| {
                dir.flatten()
                    .filter(|entry| entry.file_name().to_string_lossy().ends_with(suffix))
                    .count()
            })
            .unwrap_or(0)
    }

    pub(crate) fn sessions(&self) -> usize {
        self.count("sessions", ".json")
    }

    pub(crate) fn caches(&self) -> usize {
        self.count("cache", "")
    }

    pub(crate) fn daemons(&self) -> Vec<u32> {
        let dir = self.dir.display().to_string();
        std::fs::read_dir("/proc")
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
                    .filter(|pid| {
                        let line =
                            std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
                        let args: Vec<String> = line
                            .split(|&b| b == 0)
                            .map(|arg| String::from_utf8_lossy(arg).into_owned())
                            .collect();
                        args.iter().any(|arg| arg == "mount-server")
                            && args.iter().any(|arg| arg.contains(&dir))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn until_sessions(&self, wanted: usize, bound: Duration) -> Outcome {
        crate::node::until(&format!("{wanted} mount sessions"), bound, || {
            self.sessions() == wanted
        })
        .map_err(|e| format!("{e}: {} sessions", self.sessions()))
    }
}

impl Drop for MountServer {
    fn drop(&mut self) {
        for pid in self.daemons() {
            if let Some(pid) = rustix::process::Pid::from_raw(pid as i32) {
                let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
            }
        }
    }
}

/// The mount at `path`: its type, the type of what lies under it, and its options.
async fn mount_at(
    client: &Client,
    id: &SandboxId,
    path: &str,
) -> Result<(String, Vec<String>, String), String> {
    let (_, out) = sh(client, id, &format!("grep ' {path} ' /proc/mounts")).await?;
    let lines: Vec<Vec<String>> = out
        .lines()
        .map(|line| line.split_whitespace().map(str::to_owned).collect())
        .filter(|fields: &Vec<String>| fields.len() >= 4)
        .collect();
    let top = lines
        .last()
        .ok_or_else(|| format!("nothing is mounted at {path}"))?;
    let under = if lines.len() >= 2 {
        lines[lines.len() - 2].clone()
    } else {
        Vec::new()
    };
    Ok((
        top[2].clone(),
        top[3].split(',').map(str::to_owned).collect(),
        under.join(" "),
    ))
}

pub(crate) async fn until_nfs(
    client: &Client,
    id: &SandboxId,
    path: &str,
) -> Result<Vec<String>, String> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok((kind, options, _)) = mount_at(client, id, path).await
            && kind == "nfs"
        {
            return Ok(options);
        }
        ensure!(
            Instant::now() < deadline,
            "{path} is no NFS mount within 20 s"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

fn option<'a>(options: &'a [String], name: &str) -> Option<&'a str> {
    options
        .iter()
        .find_map(|option| option.strip_prefix(&format!("{name}=")))
}

/// The bytes an NFSv3 NULL call to `port` of the mount's server answers.
async fn nfs_null(
    client: &Client,
    id: &SandboxId,
    gateway: &str,
    port: u16,
) -> Result<usize, String> {
    // A last fragment of 40 bytes: xid 1, a call, RPC 2, program 100003, version 3, procedure 0,
    // no credential and no verifier.
    let call = "\\200\\000\\000\\050\\000\\000\\000\\001\\000\\000\\000\\000\\000\\000\\000\\002\
\\000\\001\\206\\243\\000\\000\\000\\003\\000\\000\\000\\000\
\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000\\000";
    let (_, out) = sh(
        client,
        id,
        &format!("printf '{call}' | nc -w 3 {gateway} {port} | wc -c"),
    )
    .await?;
    Ok(out.trim().parse().unwrap_or(0))
}

/// The guest's own files and environments that hold `text`.
async fn holding(client: &Client, id: &SandboxId, text: &str) -> Result<String, String> {
    // Not the image's disks, which the agent keeps mounted under /run: BusyBox's grep would take
    // minutes for them.
    let (_, found) = sh(
        client,
        id,
        &format!(
            "find /proc/[0-9]*/environ /etc /root /run -xdev -type f -exec grep -lsF {text} {{}} + 2>/dev/null; true"
        ),
    )
    .await?;
    Ok(found.trim().to_owned())
}

async fn no_secret(client: &Client, id: &SandboxId) -> Outcome {
    let found = holding(client, id, "root:").await?;
    ensure!(
        found.contains("/etc/passwd"),
        "the search finds only {found:?}"
    );
    let found = holding(client, id, &secret()).await?;
    ensure!(found.is_empty(), "the guest holds the credential: {found}");
    Ok(())
}

pub(crate) fn until_stored(store: &FakeS3, key: &str, wanted: &str, bound: Duration) -> Outcome {
    crate::node::until(&format!("the store holds {key}"), bound, || {
        store
            .get(key)
            .is_some_and(|bytes| String::from_utf8_lossy(&bytes).trim() == wanted)
    })
    .map_err(|e| format!("{e}; its keys: {:?}", store.keys()))
}

pub(crate) async fn create(client: &Client, body: Value) -> Result<SandboxId, String> {
    id_of(
        &client
            .create_sandbox(&model(body)?)
            .await
            .ctx("a create with live mounts")?,
    )
}

/// The mount's options of `detach_on_pause` on an exclusive mount.
fn exclusive_options(options: &[String]) -> Outcome {
    for wanted in ["sync", "noac", "lookupcache=none", "nosharecache"] {
        ensure!(
            options.iter().any(|o| o == wanted),
            "the mount lacks {wanted}: {options:?}"
        );
    }
    ensure!(
        !options.iter().any(|o| o == "nocto"),
        "the mount holds nocto: {options:?}"
    );
    Ok(())
}

pub fn live_mounts() -> Outcome {
    crate::real::needs_real(
        "a live mount is an NFS mount a real guest makes from the node's mount server",
    )?;
    crate::real::refused_on(
        &[crate::real::Backend::CloudHypervisor],
        "the live mount's guest transport is Firecracker's",
    )?;
    let store = FakeS3::start(BUCKET, ACCESS_KEY);
    let dir = crate::node::short_dir("lm")?;
    let creds = dir.path().join("credentials");
    credentials(&creds, crate::node::TENANT, &store)?;
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = mount_lines(&creds, &store)?;
    let mut node = Node::new(setup)?;
    node.start()?;
    let server = MountServer::of(&node);
    let client = node.client()?;
    node.block_on(async {
        // Three mounts exceed the provider's limit.
        let three = (0..3)
            .map(|i| provider_mount(&format!("m{i}"), &format!("/mnt/m{i}"), "exclusive", None))
            .collect();
        match client.create_sandbox(&model(create_request(three, "detach_on_pause"))?).await {
            Ok(created) => {
                let _ = client.delete_sandbox(&id_of(&created)?).await;
                return Err("three mounts over a limit of two were taken".to_owned());
            }
            Err(error) => {
                let text = format!("{} {error}", crate::steps::code_of(&error));
                ensure!(
                    text.contains("provider s3") || text.contains("mount_provider s3"),
                    "the refusal over the limit names no provider: {text}"
                );
            }
        }
        ensure!(server.sessions() == 0, "a refused create left {} sessions", server.sessions());

        // One exclusive mount under detach_on_pause.
        let id = create(
            &client,
            create_request(vec![provider_mount("work", "/mnt/work", "exclusive", None)], "detach_on_pause"),
        )
        .await?;
        let options = until_nfs(&client, &id, "/mnt/work").await?;
        let (_, _, under) = mount_at(&client, &id, "/mnt/work").await?;
        let under: Vec<&str> = under.split_whitespace().collect();
        ensure!(
            under.get(2) == Some(&"tmpfs") && under.get(3).is_some_and(|o| o.starts_with("ro")),
            "the mount's placeholder is {under:?}, not a read-only tmpfs"
        );
        exclusive_options(&options)?;
        ensure!(server.sessions() == 1, "one mount holds {} sessions", server.sessions());
        let (code, _) = sh(&client, &id, "echo hello > /mnt/work/hello.txt && sync").await?;
        ensure!(code == 0, "the write answered {code}");
        until_stored(&store, "runs/work/hello.txt", "hello", UPLOAD_BOUND)?;
        no_secret(&client, &id).await?;
        let gateway = option(&options, "addr").ok_or("the mount names no server address")?.to_owned();
        let port: u16 = option(&options, "port").and_then(|p| p.parse().ok()).unwrap_or(2049);
        ensure!(nfs_null(&client, &id, &gateway, port).await? == 28, "the server's port answers no NULL call");
        ensure!(nfs_null(&client, &id, &gateway, port + 1).await? == 0, "the next port answers a NULL call");

        // A second sandbox, up to the limit: its own session, one server.
        let second = create(
            &client,
            create_request(vec![provider_mount("other", "/mnt/other", "exclusive", None)], "detach_on_pause"),
        )
        .await?;
        let other = until_nfs(&client, &second, "/mnt/other").await?;
        let other_gateway = option(&other, "addr").ok_or("the second mount names no address")?.to_owned();
        let other_port: u16 = option(&other, "port").and_then(|p| p.parse().ok()).unwrap_or(2049);
        ensure!(
            nfs_null(&client, &second, &other_gateway, other_port).await? == 28,
            "the second sandbox's port answers no NULL call"
        );
        ensure!(server.sessions() == 2, "two mounts hold {} sessions", server.sessions());
        ensure!(server.daemons().len() == 1, "{} mount servers run", server.daemons().len());
        client.delete_sandbox(&second).await.ctx("end the second")?;
        server.until_sessions(1, Duration::from_secs(15))?;

        // A holder refuses the pause.
        sh(&client, &id, "setsid sh -c 'cd /mnt/work && exec sleep 600' >/dev/null 2>&1 & sleep 1").await?;
        match pause(&client, &id, json!({})).await {
            Ok(paused) => return Err(format!("a pause while sleep holds the mount answered `{paused}`")),
            Err(error) => ensure!(
                error.contains("live_fs_busy") && error.contains("sleep"),
                "the busy pause's refusal is {error}"
            ),
        }
        sh(&client, &id, "pkill -x sleep; sleep 1; echo paused > /mnt/work/paused.txt && sync").await?;
        let paused = pause(&client, &id, json!({})).await?;
        ensure!(paused == "paused", "the pause answers `{paused}`");
        server.until_sessions(0, Duration::from_secs(15))?;
        until_stored(&store, "runs/work/paused.txt", "paused", Duration::from_secs(5))?;
        store.put("runs/work/while-paused.txt", b"while-paused\n");
        let resumed = client.resume_sandbox(&id, &model(json!({}))?).await.ctx("resume")?;
        ensure!(state(&resumed) == "running", "the resume answers `{}`", state(&resumed));
        until_nfs(&client, &id, "/mnt/work").await?;
        ensure!(server.sessions() == 1, "the resumed mount holds {} sessions", server.sessions());
        let (_, read) = sh(&client, &id, "cat /mnt/work/hello.txt /mnt/work/while-paused.txt").await?;
        ensure!(
            read.split_whitespace().collect::<Vec<_>>() == ["hello", "while-paused"],
            "the resumed guest reads {read:?}"
        );
        sh(&client, &id, "echo resumed > /mnt/work/resumed.txt && sync").await?;
        until_stored(&store, "runs/work/resumed.txt", "resumed", UPLOAD_BOUND)?;

        // The kill.
        sh(&client, &id, "echo last > /mnt/work/last.txt && sync").await?;
        client.delete_sandbox(&id).await.ctx("the kill")?;
        server.until_sessions(0, Duration::from_secs(15))?;
        until_stored(&store, "runs/work/last.txt", "last", Duration::from_secs(5))?;
        crate::node::until("the mount's cache is removed", Duration::from_secs(15), || {
            server.caches() == 0
        })?;

        // remount_on_resume with a cache.
        store.put("runs/cached/held.txt", b"before-the-pause\n");
        let id = create(
            &client,
            create_request(vec![provider_mount("cached", "/mnt/cached", "exclusive", Some(true))], "remount_on_resume"),
        )
        .await?;
        let options = until_nfs(&client, &id, "/mnt/cached").await?;
        for wanted in ["sync", "nocto", "nosharecache"] {
            ensure!(options.iter().any(|o| o == wanted), "the cached mount lacks {wanted}: {options:?}");
        }
        for unwanted in ["noac", "lookupcache=none"] {
            ensure!(!options.iter().any(|o| o == unwanted), "the cached mount holds {unwanted}: {options:?}");
        }
        sh(
            &client,
            &id,
            "setsid sh -c 'exec 3</mnt/cached/held.txt; while [ ! -e /tmp/read-now ]; do sleep 0.2; done; \
             dd if=/proc/self/fd/3 iflag=direct bs=4096 count=1 >/tmp/held.out 2>/dev/null && echo read >/tmp/held.status || echo failed >/tmp/held.status' \
             >/dev/null 2>&1 & sleep 1",
        )
        .await?;
        let (_, device) = sh(&client, &id, "stat -c %d /mnt/cached").await?;
        let paused = pause(&client, &id, json!({})).await?;
        ensure!(paused == "paused", "the pause answers `{paused}`");
        server.until_sessions(0, Duration::from_secs(15))?;
        store.put("runs/cached/grows.txt", b"grown-while-paused\n");
        let resumed = client.resume_sandbox(&id, &model(json!({}))?).await.ctx("resume")?;
        ensure!(state(&resumed) == "running", "the resume answers `{}`", state(&resumed));
        until_nfs(&client, &id, "/mnt/cached").await?;
        let (_, again) = sh(&client, &id, "stat -c %d /mnt/cached").await?;
        ensure!(again.trim() != device.trim(), "the remount kept device {}", device.trim());
        let (_, grown) = sh(&client, &id, "cat /mnt/cached/grows.txt").await?;
        ensure!(grown.trim() == "grown-while-paused", "the remount reads `{}`", grown.trim());
        sh(&client, &id, "touch /tmp/read-now; sleep 2").await?;
        let (_, held) = sh(&client, &id, "cat /tmp/held.status").await?;
        ensure!(held.trim() == "failed", "the descriptor held across the remount reads: `{}`", held.trim());
        let (_, fresh) = sh(&client, &id, "cat /mnt/cached/held.txt").await?;
        ensure!(fresh.trim() == "before-the-pause", "a new open reads `{}`", fresh.trim());
        client.delete_sandbox(&id).await.ctx("end the cached sandbox")?;
        server.until_sessions(0, Duration::from_secs(15))
    })
}

/// r2.warm-stock.live-mounts: running warm stock serves a take that asks a live mount.
pub fn warm_take() -> Outcome {
    crate::real::needs_real(
        "a live mount is an NFS mount a real guest makes from the node's mount server",
    )?;
    crate::real::refused_on(
        &[crate::real::Backend::CloudHypervisor],
        "the live mount's guest transport is Firecracker's",
    )?;
    let store = FakeS3::start(BUCKET, ACCESS_KEY);
    let dir = crate::node::short_dir("lm")?;
    let creds = dir.path().join("credentials");
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        admin_flags: [
            "--warm-interval-secs",
            "2",
            "--warm-resolve-spread-secs",
            "1",
        ]
        .map(str::to_owned)
        .to_vec(),
        node: mount_lines(&creds, &store)?,
        ..CellSetup::default()
    })?;
    let tenant = cell.tenant.ok_or("no tenant")?;
    credentials(&creds, tenant.as_str(), &store)?;
    let server = MountServer::of(&cell.nodes[0]);
    let client = cell.client(0)?;
    // Warm stock is of a registered template.
    let base = cell.registered_base()?;
    cell.block_on(async {
        let profile = model(json!({"source": {"kind": "boot", "template": base}, "count": 1}))?;
        client
            .set_warm_profile("mounts-pool", &profile)
            .await
            .ctx("set a warm profile")?;
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            let read = serde_json::to_value(
                client
                    .get_warm_profile("mounts-pool")
                    .await
                    .ctx("the profile")?,
            )
            .ctx("profile")?;
            if read["ready"].as_u64().unwrap_or(0) >= 1 {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "the profile holds no ready stock: {read}"
            );
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        ensure!(
            server.sessions() == 0,
            "the stock holds {} sessions",
            server.sessions()
        );
        let mut take = create_request(
            vec![provider_mount("warm", "/mnt/warm", "exclusive", None)],
            "detach_on_pause",
        );
        take["source"]["template"] = json!(base);
        take["delivery"] = json!({"warm": "prefer"});
        if let Some(body) = take.as_object_mut() {
            body.remove("network");
        }
        let before = cell.nodes[0].metrics()?;
        let taken = client
            .create_sandbox(&model(take)?)
            .await
            .ctx("a take with a live mount")?;
        println!(
            "a take, in ms: {}",
            cell.nodes[0].metrics()?.phases_since(&before)
        );
        let served = serde_json::to_value(taken.served_from).ctx("served_from")?;
        ensure!(served == json!("warm"), "the take was served from {served}");
        let id = id_of(&taken)?;
        let options = until_nfs(&client, &id, "/mnt/warm").await?;
        exclusive_options(&options)?;
        ensure!(
            server.sessions() == 1,
            "the take's mount holds {} sessions",
            server.sessions()
        );
        sh(&client, &id, "echo warm > /mnt/warm/warm.txt && sync").await?;
        until_stored(&store, "runs/warm/warm.txt", "warm", UPLOAD_BOUND)?;
        no_secret(&client, &id).await?;
        client.delete_sandbox(&id).await.ctx("end the take")?;
        server.until_sessions(0, Duration::from_secs(15))
    })
}

/// A template whose application writes, each time it starts, whether its live mount is there.
const WITNESSING: &str = "witnessing";
/// Where that application writes, a line for each start.
const STARTS: &str = "/var/lib/starts";

/// r2.archive.disks-live-mounts: a sandbox archived by its disks alone is booted at its resume,
/// and its application starts once its live mount is there.
pub fn archived_disks() -> Outcome {
    crate::real::needs_real(
        "a live mount is an NFS mount a real guest makes from the node's mount server",
    )?;
    crate::real::refused_on(
        &[crate::real::Backend::CloudHypervisor],
        "the live mount's guest transport is Firecracker's",
    )?;
    let store = FakeS3::start(BUCKET, ACCESS_KEY);
    let dir = crate::node::short_dir("lm")?;
    let creds = dir.path().join("credentials");
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        node: mount_lines(&creds, &store)?,
        ..CellSetup::default()
    })?;
    let tenant = cell.tenant.ok_or("no tenant")?;
    credentials(&creds, tenant.as_str(), &store)?;
    let server = MountServer::of(&cell.nodes[0]);
    let start = json!({
        "argv": ["/bin/sh", "-c", format!(
            "if grep -q ' /mnt/work nfs' /proc/mounts; then echo mounted; else echo bare; fi \
             >> {STARTS}; exec sleep 2147483647"
        )],
        "env": {},
        "readiness": {
            "probe": {"kind": "exec", "argv": ["test", "-s", STARTS]},
            "period_ms": 100, "timeout_secs": 30
        },
        "envd": false
    });
    cell.register_root_template(WITNESSING, &crate::real::kit()?.root_manifest, Some(start))?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let mut request = create_request(
            vec![provider_mount("work", "/mnt/work", "exclusive", None)],
            "detach_on_pause",
        );
        request["source"]["template"] = json!(format!("{}/{WITNESSING}", tenant.as_str()));
        let id = create(&client, request).await?;
        let (_, first) = sh(&client, &id, &format!("cat {STARTS}")).await?;
        ensure!(
            first == "mounted\n",
            "the boot's application found {first:?}"
        );
        sh(&client, &id, "echo kept > /mnt/work/kept.txt && sync").await?;

        let request = json!({"kind": "filesystem_only", "retention": "archived"});
        client
            .pause_sandbox(&id, &model(request)?)
            .await
            .ctx("an archived pause of the disks")?;
        crate::steps::until_archived(&client, &id, Duration::from_secs(120)).await?;
        server.until_sessions(0, Duration::from_secs(15))?;

        let resumed = client
            .resume_sandbox(&id, &model(json!({}))?)
            .await
            .ctx("the archived resume")?;
        ensure!(
            state(&resumed) == "running",
            "the archived resume answers `{}`",
            state(&resumed)
        );
        let (_, starts) = sh(&client, &id, &format!("cat {STARTS}")).await?;
        ensure!(
            starts == "mounted\nmounted\n",
            "the applications of the boot and of the resume found {starts:?}"
        );
        let (_, kept) = sh(&client, &id, "cat /mnt/work/kept.txt").await?;
        ensure!(kept == "kept\n", "the resumed guest reads {kept:?}");
        client.delete_sandbox(&id).await.ctx("the kill")?;
        server.until_sessions(0, Duration::from_secs(15))
    })
}
