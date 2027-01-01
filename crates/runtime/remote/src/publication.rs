//! Publication steps the control process orders, carried out under the job's fence by the
//! publication crate's runner: a request for the step running attaches to it; one below the
//! fence is refused; one above it stops the running step first; a repeated request is answered
//! the recorded outcome.

use std::collections::BTreeMap;

use agentrun_identity::ArtifactId;
use agentrun_publication::runner::Publisher;
use agentrun_publication::store::PublicationStore;
use agentrun_publication::target::{CopyRegistry, PublicationOrigin};
use agentrun_publication::{PublicationStep, StepRecord};
use agentrun_remote_reads::BoxFuture;

use crate::error::{PublicationSnafu, Result};
use snafu::ResultExt;

/// The steps of publication jobs, as the channel orders them.
pub trait PublicationSteps: Send + Sync + std::fmt::Debug {
    /// Carries out `step` under `fence` and answers its recorded outcome.
    fn publish(&self, fence: u64, step: PublicationStep) -> BoxFuture<'_, Result<StepRecord>>;

    /// Stops whatever step of `artifact`'s job runs under `fence` or below.
    fn cancel(&self, artifact: ArtifactId, fence: u64) -> BoxFuture<'_, Result<()>>;

    /// Forgets the outcome of `artifact`'s last step.
    fn acknowledge(&self, artifact: ArtifactId, fence: u64) -> Result<()>;

    /// Gives up uploads a job left open; answers those that could not be aborted.
    fn abort_uploads(
        &self,
        uploads: BTreeMap<String, String>,
    ) -> BoxFuture<'_, BTreeMap<String, String>>;

    /// The publication store, which fills keep complete disk inputs in.
    fn store(&self) -> &PublicationStore;
}

impl<O: PublicationOrigin, R: CopyRegistry> PublicationSteps for Publisher<O, R> {
    fn publish(&self, fence: u64, step: PublicationStep) -> BoxFuture<'_, Result<StepRecord>> {
        Box::pin(async move {
            Publisher::store(self)
                .make_dirs()
                .and_then(|()| self.journal().make_dir())
                .context(PublicationSnafu)?;
            Publisher::publish(self, fence, step)
                .await
                .context(PublicationSnafu)
        })
    }

    fn cancel(&self, artifact: ArtifactId, fence: u64) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            Publisher::cancel(self, artifact, fence)
                .await
                .context(PublicationSnafu)
        })
    }

    fn acknowledge(&self, artifact: ArtifactId, fence: u64) -> Result<()> {
        Publisher::acknowledge(self, artifact, fence).context(PublicationSnafu)
    }

    fn abort_uploads(
        &self,
        uploads: BTreeMap<String, String>,
    ) -> BoxFuture<'_, BTreeMap<String, String>> {
        Box::pin(async move { Publisher::abort_uploads(self, &uploads).await })
    }

    fn store(&self) -> &PublicationStore {
        Publisher::store(self)
    }
}
