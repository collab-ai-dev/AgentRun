//! The node that the bench measures and what every sample does with it: a sandbox of its own, the
//! guest's program in it, and the calls of its disk versions.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_bench::levels::error::{LevelsError, NodeSnafu, ReadFileSnafu, Result, UsageSnafu};
use agentrun_bench::levels::node::{Created, Node};
use agentrun_sdk::data_plane::{ExecRequest, UploadOptions};
use agentrun_sdk::models::{DiskVersion, DiskVersionPage, TakeDiskVersionRequest};
use agentrun_sdk::{Error as SdkError, IdempotencyKey, PageQuery, SandboxId, Uuid};
use serde_json::{Value, json};
use snafu::ResultExt;

/// Where the guest's program goes.
const PROGRAM: &str = "/var/tmp/agentrun-bench-guest";
/// The directory of the data disk.
pub(crate) const DATA: &str = "/work";
/// The largest page of a list of versions.
const PAGE: u32 = 100;

/// Which node is measured, and the guests on it.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct NodeArgs {
    /// The node's public API, `http://HOST:PORT`.
    #[arg(long, global = true, default_value = "http://127.0.0.1:2790")]
    endpoint: String,
    /// The tenant's bearer.
    #[arg(long, global = true, value_name = "FILE")]
    token_file: Option<PathBuf>,
    /// The control bearer: with it the bench counts the imports of the node.
    #[arg(long, global = true, value_name = "FILE")]
    control_token_file: Option<PathBuf>,
    /// The template that every sandbox boots.
    #[arg(long, global = true, default_value = "default")]
    template: String,
    #[arg(long, global = true, default_value_t = 2)]
    vcpus: u32,
    #[arg(long, global = true, default_value_t = 1_024)]
    mem_mib: u64,
    /// The size of each data disk.
    #[arg(long, global = true, default_value_t = 4)]
    data_disk_gib: u64,
    /// `agentrun-bench-guest`, built for the guest.
    #[arg(long, global = true, value_name = "FILE")]
    guest_program: Option<PathBuf>,
    /// The bound of one create.
    #[arg(long, global = true, default_value_t = 120)]
    create_timeout_secs: u64,
}

/// Which disks of a sandbox keep versions, and what they begin as.
#[derive(Clone, Debug, Default)]
pub(crate) struct Disks {
    /// A data disk.
    pub(crate) data: bool,
    /// The root keeps versions.
    pub(crate) root: bool,
    /// The version that every disk of the sandbox begins as.
    pub(crate) from: Option<String>,
    /// The newest versions that are kept.
    pub(crate) keep_last: u32,
}

/// The bench's hold of the node.
#[derive(Debug)]
pub(crate) struct Bench {
    pub(crate) node: Node,
    args: NodeArgs,
    program: Vec<u8>,
}

fn secret(path: &Path) -> Result<String> {
    std::fs::read_to_string(path)
        .map(|text| text.trim().to_owned())
        .context(ReadFileSnafu { path })
}

fn failed(what: &'static str, error: &SdkError) -> LevelsError {
    NodeSnafu {
        what,
        reason: error.to_string(),
    }
    .build()
}

impl Bench {
    pub(crate) fn new(args: &NodeArgs) -> Result<Bench> {
        let needed = |path: &Option<PathBuf>, flag: &str| {
            path.clone().ok_or_else(|| {
                UsageSnafu {
                    message: format!("{flag} is needed"),
                }
                .build()
            })
        };
        let token = secret(&needed(&args.token_file, "--token-file")?)?;
        let control = args.control_token_file.as_deref().map(secret).transpose()?;
        let path = needed(&args.guest_program, "--guest-program")?;
        let program = std::fs::read(&path).context(ReadFileSnafu { path })?;
        Ok(Bench {
            node: Node::new(
                &args.endpoint,
                &token,
                control,
                None,
                Duration::from_secs(args.create_timeout_secs),
            )?,
            args: args.clone(),
            program,
        })
    }

    /// The body of a create with `disks`.
    pub(crate) fn body(&self, disks: &Disks) -> Value {
        let mut body = json!({"source": {
            "kind": "boot",
            "template": self.args.template,
            "vcpus": self.args.vcpus,
            "mem_mib": self.args.mem_mib,
        }});
        let mut versions = json!({"rules": {"keep_last_count": disks.keep_last}});
        if disks.data {
            body["data_disk"] = json!({"path": DATA, "size_gib": self.args.data_disk_gib});
            if let Some(from) = &disks.from {
                body["data_disk"]["from_version"] = json!(from);
            }
        }
        if disks.root {
            versions["root"] = json!(true);
            if let Some(from) = &disks.from {
                versions["root_from_version"] = json!(from);
            }
        }
        if disks.data || disks.root {
            body["disk_versions"] = versions;
        }
        body
    }

    pub(crate) async fn create(&self, disks: &Disks) -> Result<Created> {
        let body = self.body(disks);
        let request = serde_json::from_value(body).map_err(|error| {
            UsageSnafu {
                message: format!("the create request: {error}"),
            }
            .build()
        })?;
        self.node.create(&request).await
    }

    /// Runs `script` in the guest's shell; its standard output.
    pub(crate) async fn shell(&self, id: &SandboxId, script: &str) -> Result<String> {
        self.guest(id, &["sh", "-c", script]).await
    }

    /// Runs the uploaded program with `arguments`; its standard output.
    pub(crate) async fn program(&self, id: &SandboxId, arguments: &[&str]) -> Result<String> {
        let argv: Vec<&str> = std::iter::once(PROGRAM)
            .chain(arguments.iter().copied())
            .collect();
        self.guest(id, &argv).await
    }

    async fn guest(&self, id: &SandboxId, argv: &[&str]) -> Result<String> {
        let agent = (self.node.client().agent(id).await)
            .map_err(|error| failed("the guest agent", &error))?;
        let output = (agent.run(&ExecRequest::new(argv.iter().copied())).await)
            .map_err(|error| failed("an exec", &error))?;
        if output.exit_code != 0 {
            return NodeSnafu {
                what: "an exec",
                reason: format!(
                    "{argv:?} exited {}: {}",
                    output.exit_code,
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            }
            .fail();
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Puts the guest's program in place, and waits until a data disk is mounted.
    pub(crate) async fn equip(&self, id: &SandboxId, disks: &Disks) -> Result<()> {
        let agent = (self.node.client().agent(id).await)
            .map_err(|error| failed("the guest agent", &error))?;
        let options = UploadOptions {
            mode: Some(0o755),
            ..UploadOptions::default()
        };
        (agent.upload_bytes(PROGRAM, &self.program, &options).await)
            .map_err(|error| failed("the upload of the guest's program", &error))?;
        if disks.data {
            let wait = format!(
                "i=0; until grep -q ' {DATA} ' /proc/mounts; do i=$((i+1)); [ $i -lt 200 ] || exit 1; sleep 0.1; done"
            );
            self.shell(id, &wait).await?;
        }
        Ok(())
    }

    /// Takes a version: how long the call took, and the version or the status that refused it.
    pub(crate) async fn take(
        &self,
        id: &SandboxId,
        root: bool,
        durable: bool,
    ) -> Result<(Duration, Result<DiskVersion, u16>)> {
        let key = Uuid::now_v7().to_string();
        let key = IdempotencyKey::parse(&key).map_err(|error| {
            UsageSnafu {
                message: error.to_string(),
            }
            .build()
        })?;
        let request = TakeDiskVersionRequest {
            root: root.then_some(true),
            durable: durable.then_some(true),
            ..TakeDiskVersionRequest::new()
        };
        let start = Instant::now();
        let answer = (self.node.client())
            .take_disk_version(id, key, &request)
            .await;
        let took = start.elapsed();
        match answer {
            Ok(version) => Ok((took, Ok(version))),
            Err(error) => match error.status() {
                Some(status) => Ok((took, Err(status))),
                None => Err(failed("a take", &error)),
            },
        }
    }

    /// The versions of `id`, one page of them.
    pub(crate) async fn versions(&self, id: &SandboxId) -> Result<DiskVersionPage> {
        (self.node.client())
            .list_disk_versions(id, &PageQuery::limit(PAGE))
            .await
            .map_err(|error| failed("a list of versions", &error))
    }
}
