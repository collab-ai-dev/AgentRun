//! A replica's background tasks, watched.
//!
//! A task the replica cannot serve without (the policy refresh, the node table, the directory
//! writer) ends the process when it ends: a replica that missed every later revocation would go on
//! saying that it is ready. A task whose loss costs only freshness is started again in place.

use std::collections::HashMap;
use std::time::Duration;

use tokio::task::{Id, JoinError, JoinSet};

use crate::metrics::{API_EVENTS, ApiEvent};

/// How long a task started again in place waits.
const RESTART: Duration = Duration::from_secs(1);

/// The background tasks of one replica. Dropping it stops them.
#[derive(Debug, Default)]
pub struct Tasks {
    vital: JoinSet<()>,
    names: HashMap<Id, &'static str>,
    others: JoinSet<()>,
}

/// A vital task that ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    /// The task.
    pub task: &'static str,
    /// Why: its panic, or that it returned.
    pub why: String,
}

impl std::fmt::Display for Ended {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the task {} ended: {}", self.task, self.why)
    }
}

fn why(ended: Result<(), JoinError>) -> String {
    match ended {
        Ok(()) => "it returned".to_owned(),
        Err(error) => error.to_string(),
    }
}

impl Tasks {
    /// No task.
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs a task whose end ends the replica.
    pub fn vital(&mut self, name: &'static str, task: impl Future<Output = ()> + Send + 'static) {
        let id = self.vital.spawn(task).id();
        self.names.insert(id, name);
    }

    /// Runs a task that is started again 1 s after it ends.
    pub fn restarted<F>(&mut self, name: &'static str, start: impl Fn() -> F + Send + 'static)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.others.spawn(async move {
            loop {
                // Its own task, so that a panic ends it and not this loop.
                let mut one = JoinSet::new();
                one.spawn(start());
                let why = one.join_next().await.map(why).unwrap_or_default();
                API_EVENTS.record(ApiEvent::TaskEnded);
                tracing::error!(task = name, why = %why, "a background task ended and starts again");
                tokio::time::sleep(RESTART).await;
            }
        });
    }

    /// Waits for a vital task to end. Without a vital task it never answers.
    pub async fn ended(&mut self) -> Ended {
        let (id, why) = match self.vital.join_next_with_id().await {
            Some(Ok((id, ()))) => (id, "it returned".to_owned()),
            Some(Err(error)) => (error.id(), error.to_string()),
            None => std::future::pending().await,
        };
        API_EVENTS.record(ApiEvent::TaskEnded);
        Ended {
            task: self.names.remove(&id).unwrap_or("unknown"),
            why,
        }
    }

    /// Stops every task and waits for their ends.
    pub async fn stop(&mut self) {
        self.vital.shutdown().await;
        self.others.shutdown().await;
    }
}

#[cfg(test)]
#[path = "tasks.test.rs"]
mod tests;
