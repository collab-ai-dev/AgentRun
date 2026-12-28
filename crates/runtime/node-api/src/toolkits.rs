//! The node's toolkit builds: `POST /internal/v1/toolkits:build` starts one build an operation
//! and answers it `building`; `GET /internal/v1/toolkits/builds/{operation}` answers it until
//! [`KEPT`] after it ended. A build runs on a thread of its own, outside the engine's lanes:
//! the builder fetches the source, runs the confined child over it and stores the image in the
//! durable origin, and its result (`ready` with the image's digest, size and copy key, or
//! `failed` with why) is what the settlement worker reads. A build past its deadline fails. A
//! repeat of an operation answers the build it started; the source's key is never kept.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_identity::Uuid;
use agentrun_internal_api::models as internal;
use parking_lot::Mutex;

/// How long an ended build's result is kept.
pub const KEPT: Duration = Duration::from_secs(3_600);

/// The builds that run at once; a build past them is refused, retryable.
pub const AT_ONCE: usize = 2;

/// The longest error of a build that the node keeps, in bytes.
const ERROR_BYTES: usize = 4_096;

/// A built and stored image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltToolkit {
    /// Its digest, `sha256:<hex>`.
    pub digest: String,
    /// Its size in bytes.
    pub size_bytes: u64,
    /// The durable origin that holds it.
    pub origin_id: String,
    /// The origin's key of the copy stored.
    pub origin: String,
}

/// What builds one toolkit: the source fetched, the confined child run, the image stored.
pub trait ToolkitBuilder: Send + Sync {
    /// Builds `request` before `deadline`; `Err` with why it failed.
    fn build(
        &self,
        request: &internal::NodeToolkitBuildRequest,
        deadline: Instant,
    ) -> Result<BuiltToolkit, String>;
}

#[derive(Clone, Debug)]
struct Build {
    status: internal::NodeToolkitBuild,
    ended: Option<Instant>,
}

/// The builds this process started.
pub struct ToolkitBuilds {
    builder: Arc<dyn ToolkitBuilder>,
    builds: Mutex<ahash::AHashMap<Uuid, Build>>,
}

impl std::fmt::Debug for ToolkitBuilds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolkitBuilds")
            .field("builds", &self.builds.lock().len())
            .finish_non_exhaustive()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Why a build is not started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotStarted {
    /// Its deadline passed already.
    Late,
    /// Every place is taken: ask again.
    Busy,
}

impl ToolkitBuilds {
    /// The builds `builder` runs.
    pub fn new(builder: Arc<dyn ToolkitBuilder>) -> Arc<ToolkitBuilds> {
        Arc::new(ToolkitBuilds {
            builder,
            builds: Mutex::new(ahash::AHashMap::new()),
        })
    }

    /// Starts the build of `request`, or answers the one its operation started.
    pub fn start(
        self: &Arc<Self>,
        request: internal::NodeToolkitBuildRequest,
    ) -> Result<internal::NodeToolkitBuild, NotStarted> {
        let operation = request.operation_id;
        let mut builds = self.builds.lock();
        builds.retain(|_, build| build.ended.is_none_or(|ended| ended.elapsed() < KEPT));
        if let Some(build) = builds.get(&operation) {
            return Ok(build.status.clone());
        }
        let left = request.deadline_ms.saturating_sub(now_ms());
        if left == 0 {
            return Err(NotStarted::Late);
        }
        let running = builds
            .values()
            .filter(|build| build.ended.is_none())
            .count();
        if running >= AT_ONCE {
            return Err(NotStarted::Busy);
        }
        let status =
            internal::NodeToolkitBuild::new(operation, internal::NodeToolkitBuildState::Building);
        builds.insert(
            operation,
            Build {
                status: status.clone(),
                ended: None,
            },
        );
        drop(builds);
        let deadline = Instant::now() + Duration::from_millis(left);
        let builds = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("toolkit-build".to_owned())
            .spawn(move || {
                let mut end = EndOf {
                    builds: Some(builds),
                    operation,
                };
                let Some(builds) = &end.builds else { return };
                let built = builds.builder.build(&request, deadline);
                let built = match built {
                    Ok(_) if Instant::now() > deadline => {
                        Err("the build ran past its deadline".to_owned())
                    }
                    other => other,
                };
                if let Some(builds) = end.builds.take() {
                    builds.end(operation, built);
                }
            });
        if let Err(error) = spawned {
            self.end(operation, Err(format!("the build did not start: {error}")));
        }
        Ok(status)
    }

    fn end(&self, operation: Uuid, built: Result<BuiltToolkit, String>) {
        let mut status =
            internal::NodeToolkitBuild::new(operation, internal::NodeToolkitBuildState::Building);
        match built {
            Ok(built) => {
                status.state = internal::NodeToolkitBuildState::Ready;
                status.digest = Some(built.digest);
                status.size_bytes = Some(built.size_bytes);
                status.origin_id = Some(built.origin_id);
                status.origin = Some(built.origin);
            }
            Err(error) => {
                tracing::warn!(%operation, %error, "a toolkit build failed");
                status.state = internal::NodeToolkitBuildState::Failed;
                status.error = Some(agentrun_error::bounded(&error, ERROR_BYTES).to_owned());
            }
        }
        self.builds.lock().insert(
            operation,
            Build {
                status,
                ended: Some(Instant::now()),
            },
        );
    }

    /// The build of `operation`, while it runs and for [`KEPT`] after.
    pub fn status(&self, operation: Uuid) -> Option<internal::NodeToolkitBuild> {
        let builds = self.builds.lock();
        builds
            .get(&operation)
            .filter(|build| build.ended.is_none_or(|ended| ended.elapsed() < KEPT))
            .map(|build| build.status.clone())
    }
}

/// The end that a build's thread owes: where it panics, the build has failed, and its place is
/// free again.
struct EndOf {
    builds: Option<Arc<ToolkitBuilds>>,
    operation: Uuid,
}

impl Drop for EndOf {
    fn drop(&mut self) {
        if let Some(builds) = self.builds.take() {
            builds.end(self.operation, Err("the build's thread stopped".to_owned()));
        }
    }
}

#[cfg(test)]
#[path = "toolkits.test.rs"]
mod tests;
