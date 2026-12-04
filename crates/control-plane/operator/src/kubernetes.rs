//! The Kubernetes side: status and finalizer writes over `kube`, and the controllers that run
//! each resource's reconcile, every one requeued after 5 s and every error after its wait.

use std::sync::Arc;
use std::time::Duration;

use kube::Client;
use kube::api::{Api, Patch, PatchParams};
use kube::runtime::controller::{Action, Controller};
use kube::runtime::watcher;
use serde_json::json;
use snafu::ResultExt;
use tokio_stream::StreamExt;

use crate::api::SandboxApi;
use crate::crd::{Sandbox, SandboxBatch, SandboxBatchStatus, SandboxStatus};
use crate::error::{KubeSnafu, OperatorError, Result};
use crate::reconcile::{Writer, reconcile_batch, reconcile_sandbox};

/// The field manager of every write.
pub const MANAGER: &str = "agentrun-operator";

/// The wait after an error the reconcile could not judge (a Kubernetes or finalizer error).
pub const ERROR_REQUEUE: Duration = Duration::from_secs(10);

/// Writes through the Kubernetes API.
#[derive(Clone)]
pub struct KubeWriter {
    client: Client,
}

impl std::fmt::Debug for KubeWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KubeWriter")
    }
}

impl KubeWriter {
    /// Writes over `client`.
    pub fn new(client: Client) -> Self {
        KubeWriter { client }
    }
}

impl Writer for KubeWriter {
    async fn sandbox_status(
        &self,
        namespace: &str,
        name: &str,
        status: &SandboxStatus,
    ) -> Result<()> {
        let api: Api<Sandbox> = Api::namespaced(self.client.clone(), namespace);
        api.patch_status(
            name,
            &PatchParams::apply(MANAGER),
            &Patch::Merge(json!({ "status": status })),
        )
        .await
        .context(KubeSnafu {
            what: "a sandbox's status",
        })?;
        Ok(())
    }

    async fn batch_status(
        &self,
        namespace: &str,
        name: &str,
        status: &SandboxBatchStatus,
    ) -> Result<()> {
        let api: Api<SandboxBatch> = Api::namespaced(self.client.clone(), namespace);
        api.patch_status(
            name,
            &PatchParams::apply(MANAGER),
            &Patch::Merge(json!({ "status": status })),
        )
        .await
        .context(KubeSnafu {
            what: "a batch's status",
        })?;
        Ok(())
    }

    async fn finalizers(
        &self,
        namespace: &str,
        name: &str,
        finalizers: &[String],
        resource_version: Option<&str>,
    ) -> Result<()> {
        let api: Api<Sandbox> = Api::namespaced(self.client.clone(), namespace);
        let mut metadata = json!({ "finalizers": finalizers });
        if let Some(version) = resource_version {
            metadata["resourceVersion"] = json!(version);
        }
        api.patch(
            name,
            &PatchParams::apply(MANAGER),
            &Patch::Merge(json!({ "metadata": metadata })),
        )
        .await
        .context(KubeSnafu {
            what: "a sandbox's finalizers",
        })?;
        Ok(())
    }
}

/// What every reconcile shares.
#[derive(Debug)]
pub struct Shared<A> {
    /// The public API.
    pub api: A,
    /// The Kubernetes writes.
    pub writer: KubeWriter,
}

fn now() -> String {
    k8s_openapi::jiff::Timestamp::now().to_string()
}

fn action(requeue: Option<Duration>) -> Action {
    match requeue {
        Some(d) => Action::requeue(d),
        None => Action::await_change(),
    }
}

fn on_error<K, A>(_: Arc<K>, error: &OperatorError, _: Arc<Shared<A>>) -> Action {
    tracing::warn!(error = %error, "a reconcile failed");
    Action::requeue(ERROR_REQUEUE)
}

async fn drain<T, E: std::fmt::Display>(
    stream: impl tokio_stream::Stream<Item = std::result::Result<T, E>>,
    what: &'static str,
) {
    let mut stream = std::pin::pin!(stream);
    while let Some(result) = stream.next().await {
        if let Err(error) = result {
            tracing::debug!(error = %error, what, "a reconcile did not run");
        }
    }
}

/// Runs both controllers over `namespace` until the process stops.
pub async fn run<A: SandboxApi>(client: Client, namespace: &str, api: A) {
    let shared = Arc::new(Shared {
        api,
        writer: KubeWriter::new(client.clone()),
    });
    let sandboxes: Api<Sandbox> = Api::namespaced(client.clone(), namespace);
    let batches: Api<SandboxBatch> = Api::namespaced(client, namespace);
    let sandbox_loop = Controller::new(sandboxes, watcher::Config::default())
        .shutdown_on_signal()
        .run(
            |obj: Arc<Sandbox>, ctx: Arc<Shared<A>>| async move {
                reconcile_sandbox(&ctx.api, &ctx.writer, &obj, &now())
                    .await
                    .map(action)
            },
            on_error,
            Arc::clone(&shared),
        );
    let sandbox_loop = drain(sandbox_loop, "sandbox");
    let batch_loop = Controller::new(batches, watcher::Config::default())
        .shutdown_on_signal()
        .run(
            |obj: Arc<SandboxBatch>, ctx: Arc<Shared<A>>| async move {
                reconcile_batch(&ctx.api, &ctx.writer, &obj, &now())
                    .await
                    .map(action)
            },
            on_error,
            shared,
        );
    let batch_loop = drain(batch_loop, "batch");
    tokio::join!(sandbox_loop, batch_loop);
}

#[cfg(test)]
#[path = "kubernetes.test.rs"]
mod tests;
