//! The node-to-cell calls of a managed node: a client of the API servers at
//! `node.control_plane_url` with the node's `nodeIdentity` token (mutual TLS where the URL is
//! https, cleartext otherwise), and the engine's [`ArchiveAuthority`] over it (`archives:commit`,
//! `archives:abandon`, `archives:fail`).
//!
//! Each attempt of an archive is named by an [`ArchiveAttemptId`] minted once and kept under
//! `<system_dir>/archive-attempts/`, so a call sent again after a lost answer or a restart names
//! the same attempt; a decided answer forgets it. A transport error or an answer that does not
//! decode is never an answer: the engine sends the call again.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_identity::{ArchiveAttemptId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::{ArchiveAnswer, ArchiveAttempt, ArchiveAuthority};
use agentrun_node_api::NodeApi;
use agentrun_node_api::cell::{abandon_answer, archive_abandon, archive_fail, commit_answer};
use agentrun_tls::{ConnectorSettings, HopIdentity, PooledConnector};
use bytes::Bytes;
use http::{Method, Request, StatusCode, Uri};
use http_body_util::{BodyExt, Full};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use tokio::runtime::Handle;

use crate::error::{DaemonError, Result};

/// The most bytes of an answer a node-to-cell call reads.
pub const MAX_ANSWER_BYTES: usize = 4 << 20;

/// The directory of the archive attempts' names under the system directory.
pub const ATTEMPTS_DIR: &str = "archive-attempts";

#[derive(Debug, Clone)]
enum Transport {
    Tls(Box<PooledConnector<Full<Bytes>>>),
    Cleartext(Box<Client<HttpConnector, Full<Bytes>>>),
}

/// A client of the cell's API servers.
#[derive(Clone)]
pub struct CellClient {
    base: String,
    token: String,
    transport: Transport,
    timeout: Duration,
}

impl std::fmt::Debug for CellClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CellClient")
            .field("base", &self.base)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// A call that got no answer the node can act on: the engine sends it again.
fn unanswered(reason: impl Into<String>) -> BoxError {
    BoxError::new(DaemonError::refused(format!(
        "the cell did not answer: {}",
        reason.into()
    )))
}

impl CellClient {
    /// A client of the API servers at `base` (`http://` or `https://`), with the node's
    /// `token`; an https URL dials with `identity`. Each call is bounded by `timeout`.
    pub fn new(
        base: &str,
        token: String,
        identity: Option<HopIdentity>,
        timeout: Duration,
    ) -> Result<CellClient> {
        let base = base.trim_end_matches('/').to_owned();
        let transport = if base.starts_with("https://") {
            let identity = identity.ok_or_else(|| {
                DaemonError::refused("an https control_plane_url needs the node's [tls] identity")
            })?;
            Transport::Tls(Box::new(PooledConnector::new(
                identity,
                ConnectorSettings::default(),
            )))
        } else if base.starts_with("http://") {
            Transport::Cleartext(Box::new(Client::builder(TokioExecutor::new()).build_http()))
        } else {
            return Err(DaemonError::refused(
                "node.control_plane_url is an http or https URL",
            ));
        };
        Ok(CellClient {
            base,
            token,
            transport,
            timeout,
        })
    }

    /// POSTs `body` as JSON to `path`; answers the status and the body, at most
    /// [`MAX_ANSWER_BYTES`].
    pub async fn post<T: serde::Serialize>(
        &self,
        path: &str,
        body: &T,
    ) -> std::result::Result<(StatusCode, Bytes), BoxError> {
        let bytes = serde_json::to_vec(body).map_err(|error| unanswered(error.to_string()))?;
        let uri: Uri = format!("{}{path}", self.base)
            .parse()
            .map_err(|error: http::uri::InvalidUri| unanswered(error.to_string()))?;
        let request = Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header(http::header::CONTENT_TYPE, "application/json")
            .header(
                http::header::AUTHORIZATION,
                format!("Bearer {}", self.token),
            )
            .body(Full::new(Bytes::from(bytes)))
            .map_err(|error| unanswered(error.to_string()))?;
        let exchange = async {
            let response = match &self.transport {
                Transport::Tls(pool) => pool.request(request).await,
                Transport::Cleartext(client) => client.request(request).await,
            }
            .map_err(|error| unanswered(error.to_string()))?;
            let status = response.status();
            let limited = http_body_util::Limited::new(response.into_body(), MAX_ANSWER_BYTES);
            let body = limited
                .collect()
                .await
                .map_err(|error| unanswered(error.to_string()))?
                .to_bytes();
            Ok((status, body))
        };
        tokio::time::timeout(self.timeout, exchange)
            .await
            .map_err(|_| unanswered(format!("no answer within {:?}", self.timeout)))?
    }
}

/// The names of archive attempts, kept on disk: one file per (sandbox, checkpoint, attempt).
#[derive(Debug, Clone)]
pub struct AttemptNames {
    dir: PathBuf,
}

impl AttemptNames {
    /// The names kept under `system_dir`.
    pub fn under(system_dir: &Path) -> Self {
        AttemptNames {
            dir: system_dir.join(ATTEMPTS_DIR),
        }
    }

    fn path(&self, attempt: &ArchiveAttempt) -> PathBuf {
        self.dir.join(format!(
            "{}.{}.{}",
            attempt.sandbox, attempt.artifact, attempt.attempt
        ))
    }

    /// The attempt's name: the one kept, else one minted and kept.
    pub fn name(&self, attempt: &ArchiveAttempt) -> std::result::Result<Uuid, BoxError> {
        let path = self.path(attempt);
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(id) = Uuid::parse(text.trim())
        {
            return Ok(id);
        }
        std::fs::create_dir_all(&self.dir).map_err(|error| unanswered(error.to_string()))?;
        let id = ArchiveAttemptId::new_v7().uuid();
        let staged = path.with_extension("tmp");
        std::fs::write(&staged, id.to_string())
            .and_then(|()| std::fs::rename(&staged, &path))
            .map_err(|error| unanswered(error.to_string()))?;
        Ok(id)
    }

    /// The attempt is decided: its name is forgotten.
    pub fn forget(&self, attempt: &ArchiveAttempt) {
        let _ = std::fs::remove_file(self.path(attempt));
    }
}

/// The engine's archive calls to the cell, over `client`, with bodies the node's interfaces
/// build once they exist.
pub struct CellArchives<B: agentrun_vmm_driver::Driver + 'static> {
    client: CellClient,
    names: AttemptNames,
    api: Arc<OnceLock<NodeApi<B>>>,
    runtime: Handle,
}

impl<B: agentrun_vmm_driver::Driver + 'static> std::fmt::Debug for CellArchives<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CellArchives")
            .field("client", &self.client)
            .field("names", &self.names)
            .finish_non_exhaustive()
    }
}

impl<B: agentrun_vmm_driver::Driver + 'static> CellArchives<B> {
    /// The archives of a node whose interfaces `api` will hold, calling the cell through
    /// `client` on `runtime`.
    pub fn new(
        client: CellClient,
        names: AttemptNames,
        api: Arc<OnceLock<NodeApi<B>>>,
        runtime: Handle,
    ) -> Self {
        CellArchives {
            client,
            names,
            api,
            runtime,
        }
    }

    fn call<T: serde::Serialize, A: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &T,
    ) -> std::result::Result<A, BoxError> {
        let (status, bytes) = self.runtime.block_on(self.client.post(path, body))?;
        if !status.is_success() {
            return Err(unanswered(format!(
                "{path} answered {status}: {}",
                String::from_utf8_lossy(&bytes)
            )));
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| unanswered(format!("{path} answered an undecodable body: {error}")))
    }
}

impl<B: agentrun_vmm_driver::Driver + 'static> ArchiveAuthority for CellArchives<B> {
    fn available(&self) -> bool {
        true
    }

    fn commit(&self, attempt: &ArchiveAttempt) -> std::result::Result<ArchiveAnswer, BoxError> {
        let api = self
            .api
            .get()
            .ok_or_else(|| unanswered("the node's interfaces are not built yet"))?;
        let id = self.names.name(attempt)?;
        let request = api.archive_commit(attempt, id).map_err(BoxError::new)?;
        let answer: internal::ArchiveCommitAnswer =
            self.call("/internal/v1/archives:commit", &request)?;
        let decided = commit_answer(&answer)
            .ok_or_else(|| unanswered("the cell refused the commit for now"))?;
        if decided != ArchiveAnswer::Expired {
            self.names.forget(attempt);
        }
        Ok(decided)
    }

    fn abandon(&self, attempt: &ArchiveAttempt) -> std::result::Result<ArchiveAnswer, BoxError> {
        let id = self.names.name(attempt)?;
        let answer: internal::ArchiveAbandonAnswer = self.call(
            "/internal/v1/archives:abandon",
            &archive_abandon(attempt, id),
        )?;
        self.names.forget(attempt);
        Ok(abandon_answer(&answer))
    }

    fn fail(&self, attempt: &ArchiveAttempt, reason: &str) -> std::result::Result<(), BoxError> {
        let Some(request) = archive_fail(attempt, reason) else {
            return Ok(());
        };
        let (status, bytes) = self
            .runtime
            .block_on(self.client.post("/internal/v1/archives:fail", &request))?;
        if status.is_success() {
            Ok(())
        } else {
            Err(unanswered(format!(
                "archives:fail answered {status}: {}",
                String::from_utf8_lossy(&bytes)
            )))
        }
    }
}

#[cfg(test)]
#[path = "cell.test.rs"]
mod tests;
