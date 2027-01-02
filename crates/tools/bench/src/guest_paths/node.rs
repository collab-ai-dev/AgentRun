//! The node whose guests the bench reaches, and the one guest of a run.

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_bench::levels::error::{LevelsError, NodeSnafu, ReadFileSnafu, Result, UsageSnafu};
use agentrun_bench::levels::node::Node;
use agentrun_sdk::{Client, Error as SdkError, SandboxId};
use serde_json::json;
use snafu::ResultExt;

/// Which node is measured, and the guest on it.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct NodeArgs {
    /// The node's public API, `http://HOST:PORT`.
    #[arg(long, global = true, default_value = "http://127.0.0.1:2790")]
    endpoint: String,
    /// The tenant's bearer.
    #[arg(long, global = true, value_name = "FILE")]
    token_file: Option<PathBuf>,
    /// A sandbox that runs already. It is left as it is.
    #[arg(long, global = true, conflicts_with = "template")]
    sandbox: Option<String>,
    /// The template that the guest boots where no sandbox is named.
    #[arg(long, global = true, default_value = "default")]
    template: String,
    #[arg(long, global = true, default_value_t = 2)]
    vcpus: u32,
    #[arg(long, global = true, default_value_t = 1_024)]
    mem_mib: u64,
    /// The bound of the create.
    #[arg(long, global = true, default_value_t = 120)]
    create_timeout_secs: u64,
}

/// The bench's hold of the node.
#[derive(Debug)]
pub(crate) struct Guests {
    node: Node,
    args: NodeArgs,
}

pub(crate) fn usage(message: String) -> LevelsError {
    UsageSnafu { message }.build()
}

pub(crate) fn failed(what: &str, error: &SdkError) -> LevelsError {
    NodeSnafu {
        what,
        reason: error.to_string(),
    }
    .build()
}

fn secret(path: &Path) -> Result<String> {
    std::fs::read_to_string(path)
        .map(|text| text.trim().to_owned())
        .context(ReadFileSnafu { path })
}

impl Guests {
    pub(crate) fn new(args: &NodeArgs) -> Result<Guests> {
        let token = args.token_file.as_deref();
        let token = secret(token.ok_or_else(|| usage("--token-file is needed".to_owned()))?)?;
        let bound = Duration::from_secs(args.create_timeout_secs);
        Ok(Guests {
            node: Node::new(&args.endpoint, &token, None, None, bound)?,
            args: args.clone(),
        })
    }

    pub(crate) fn client(&self) -> &Client {
        self.node.client()
    }

    /// Runs `work` with the run's guest. One that was booted for it is deleted after it, also where
    /// the work failed.
    pub(crate) async fn with_guest<T>(
        &self,
        work: impl AsyncFnOnce(&SandboxId) -> Result<T>,
    ) -> Result<T> {
        if let Some(id) = &self.args.sandbox {
            let id = SandboxId::parse(id).map_err(|error| usage(format!("{id}: {error}")))?;
            return work(&id).await;
        }
        let request = json!({"source": {
            "kind": "boot",
            "template": self.args.template,
            "vcpus": self.args.vcpus,
            "mem_mib": self.args.mem_mib,
        }});
        let request = serde_json::from_value(request)
            .map_err(|error| usage(format!("the create request: {error}")))?;
        let created = self.node.create(&request).await?;
        let done = work(&created.id).await;
        let deleted = self.node.delete(&created.id).await;
        let done = done?;
        deleted?;
        Ok(done)
    }
}
