//! How a client gets to a guest's agent and stays with a process over lost connections.

use std::time::Duration;

use agentrun_api::models::SandboxState;
use agentrun_error::ErrorExt;
use http::HeaderMap;
use tokio::time::{Instant, timeout_at};

use super::agent::{AgentConnection, fresh_agent_key, within};
use super::process::{Collected, ExecOutput, RunOptions, StreamCursor};
use super::wire::ExecRequest;
use super::{DataPlaneTarget, owner_endpoint};
use crate::client::Client;
use crate::error::{ConnectTimedOutSnafu, Error, Result, SandboxPausedSnafu};

/// How long a client waits for an agent that its stream reached. A guest that was restored a moment
/// ago may never answer a connection that was made before; a new one it answers at once.
///
/// The time in which the owner opens the stream is no part of it: it holds the request of a sandbox
/// that wakes for it, within the client's
/// [`request_timeout`](crate::ClientBuilder::request_timeout).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectPolicy {
    /// How long the agent may take to answer one connection's hello.
    pub answer: Duration,
    /// The pause before another connection.
    pub pause: Duration,
    /// How long new connections are made, from the first stream that was opened.
    pub total: Duration,
}

impl Default for ConnectPolicy {
    fn default() -> Self {
        ConnectPolicy {
            answer: Duration::from_secs(2),
            pause: Duration::from_millis(100),
            total: Duration::from_secs(10),
        }
    }
}

/// Whether another connection may be answered where this one was not.
fn passes(error: &Error) -> bool {
    match error {
        Error::Timeout { .. } | Error::ConnectionClosed { .. } | Error::Io { .. } => true,
        Error::Agent { .. } => error.is_retryable(),
        _ => false,
    }
}

/// Whether the connection was lost and what ran on it may go on over another.
fn lost(error: &Error) -> bool {
    matches!(error, Error::ConnectionClosed { .. } | Error::Io { .. })
}

impl Client {
    /// Opens the agent stream of `target`'s sandbox and runs the handshake. A ticket about to
    /// expire is renewed first; a retryable refusal is retried after its wait, an expired
    /// ticket renewed, and an unreachable owner looked up again. An agent that does not answer is
    /// asked over new connections, as the client's [`ConnectPolicy`] says.
    pub async fn connect_agent(&self, target: &mut DataPlaneTarget) -> Result<AgentConnection> {
        let policy = self.inner.connect;
        let request_timeout = self.inner.agent_timeout;
        let path = format!("/v1/sandboxes/{}/agent", target.sandbox_id);
        let greet = |io| AgentConnection::handshake(io, policy.answer, request_timeout);
        let io = self.upgrade(target, &path, &HeaderMap::new()).await?;
        let deadline = Instant::now() + policy.total;
        let mut attempts = 1u32;
        let mut last = match greet(io).await {
            Err(error) if passes(&error) => error,
            answered => return answered,
        };
        let again = async {
            loop {
                tokio::time::sleep(policy.pause).await;
                attempts += 1;
                let io = self.upgrade(target, &path, &HeaderMap::new()).await?;
                match greet(io).await {
                    Err(error) if passes(&error) => last = error,
                    answered => return answered,
                }
            }
        };
        match timeout_at(deadline, again).await {
            Ok(answered) => answered,
            Err(_) => ConnectTimedOutSnafu { attempts, last }.fail(),
        }
    }

    /// Runs a process with no input to its end, as [`AgentConnection::run`] does, over as many
    /// connections as it takes: when one is lost, another attaches to the process and goes on where
    /// the output ended, so nothing of it is missing or comes twice. It gives up once several
    /// connections in a row bring nothing new, as many as the client's
    /// [`RetryPolicy`](crate::RetryPolicy) has attempts.
    ///
    /// A pause ends every connection to its sandbox and keeps the process. It is not resumed for
    /// this: the call ends with [`Error::SandboxPaused`], which names the process and where its
    /// output ended.
    pub async fn run_resumable(
        &self,
        target: &mut DataPlaneTarget,
        request: &ExecRequest,
        options: &RunOptions,
    ) -> Result<ExecOutput> {
        within(options.timeout, self.follow(target, request, options)).await
    }

    async fn follow(
        &self,
        target: &mut DataPlaneTarget,
        request: &ExecRequest,
        options: &RunOptions,
    ) -> Result<ExecOutput> {
        // A start whose answer was lost is asked for again under this key, which starts nothing
        // twice.
        let key = fresh_agent_key()?;
        let mut collected = Collected::new(options);
        let mut execution = None;
        let mut cursor = StreamCursor::default();
        let mut fruitless = 0;
        loop {
            let agent = self.connect_agent(target).await?;
            let opened = match execution {
                None => agent.exec_held(request, key.clone()).await,
                Some(id) => agent.attach_held(id, cursor).await,
            };
            let before = cursor;
            let error = match opened {
                Ok(mut running) => {
                    execution = Some(running.execution_id);
                    // Its loss is the stream's, which says so next.
                    let _ = running.close_stdin().await;
                    let followed = collected.follow(&mut running.events).await;
                    cursor = running.cursor();
                    match followed {
                        Ok(result) => return collected.finish(result, options),
                        Err(error) => error,
                    }
                }
                Err(error) => error,
            };
            if !lost(&error) {
                return Err(error);
            }
            fruitless = if cursor == before { fruitless + 1 } else { 0 };
            if fruitless >= self.inner.retry.max_attempts {
                return Err(error);
            }
            // Without the API the owner that is known is asked.
            if let Ok(sandbox) = self.get_sandbox(&target.sandbox_id).await {
                if matches!(sandbox.state, SandboxState::Pausing | SandboxState::Paused) {
                    return SandboxPausedSnafu { execution, cursor }.fail();
                }
                if let Ok(endpoint) = owner_endpoint(&sandbox) {
                    target.endpoint = endpoint;
                }
            }
            if fruitless > 0 {
                tokio::time::sleep(self.inner.retry.backoff(fruitless)).await;
            }
        }
    }
}
