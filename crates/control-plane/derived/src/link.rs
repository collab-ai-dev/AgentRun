//! The connection to Redis, and what is known of its health.
//!
//! A Redis that refuses costs a caller nothing. One that goes silent costs each caller its whole
//! deadline, and a connection whose peer vanished without a word stays "open" for minutes. So the
//! link counts the calls in a row that nobody answered. After [`SILENT_CALLS`] of them every call
//! fails at once, but for one in each [`PROBE_EVERY`]; and a new connection is made beside the old
//! one, which it replaces as soon as it answers.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use arc_swap::ArcSwapOption;
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::io::tcp::{TcpSettings, socket2};
use redis::{Client, IntoConnectionInfo, RedisError, RedisResult};
use snafu::IntoError;
use tokio::sync::Notify;
use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::config::check_clock;
use crate::error::{ClientSnafu, DerivedError, Result, TimedOutSnafu, UnavailableSnafu};
use crate::metrics::{CallEndLabel, CallLabel, CallLabels, DERIVED_METRICS};

/// The first wait between two connection attempts.
pub const CONNECT_FIRST: Duration = Duration::from_millis(100);
/// The longest wait between two connection attempts.
pub const CONNECT_MAX: Duration = Duration::from_secs(30);
/// The longest one connection attempt takes.
const CONNECT_DEADLINE: Duration = Duration::from_secs(5);

/// The calls in a row that nobody answered before Redis is held to be silent.
pub const SILENT_CALLS: u32 = 5;
/// How often one call is let through to a silent Redis.
pub const PROBE_EVERY: Duration = Duration::from_millis(500);

/// One warning for so many failed connection attempts; the first is always one.
const WARN_EVERY: u32 = 20;

/// Whether Redis answers, as the last calls saw it.
#[derive(Debug)]
struct Health {
    began: Instant,
    /// Calls in a row without an answer.
    silent: AtomicU32,
    /// Until when calls fail at once, in milliseconds since `began`; 0 while Redis answers.
    shut_until: AtomicU64,
    /// Told when Redis is found silent.
    fell_silent: Notify,
}

impl Health {
    fn new() -> Self {
        Health {
            began: Instant::now(),
            silent: AtomicU32::new(0),
            shut_until: AtomicU64::new(0),
            fell_silent: Notify::new(),
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.began.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Whether a call may be sent now: one in each [`PROBE_EVERY`] while Redis is silent.
    fn admits(&self) -> bool {
        let until = self.shut_until.load(Ordering::Relaxed);
        if until == 0 {
            return true;
        }
        let now = self.now_ms();
        let next = now + PROBE_EVERY.as_millis() as u64;
        now >= until
            && self
                .shut_until
                .compare_exchange(until, next, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
    }

    fn answered(&self) {
        // Every call comes here: write only what changes.
        if self.silent.load(Ordering::Relaxed) != 0 {
            self.silent.store(0, Ordering::Relaxed);
        }
        if self.shut_until.load(Ordering::Relaxed) != 0 {
            self.shut_until.store(0, Ordering::Relaxed);
            DERIVED_METRICS.derived_connected.set(1);
            tracing::info!("Redis answers again");
        }
    }

    fn unanswered(&self) {
        let silent = self.silent.fetch_add(1, Ordering::Relaxed) + 1;
        if silent < SILENT_CALLS {
            return;
        }
        let until = self.now_ms() + PROBE_EVERY.as_millis() as u64;
        if self.shut_until.swap(until, Ordering::Relaxed) == 0 {
            DERIVED_METRICS.derived_connected.set(0);
            tracing::warn!(silent, "Redis does not answer: calls to it fail at once");
        }
        self.fell_silent.notify_one();
    }
}

/// What a call's error says of the connection: true where Redis itself answered.
fn answered(error: &RedisError) -> bool {
    !(error.is_io_error()
        || error.is_connection_dropped()
        || error.is_connection_refusal()
        || error.is_timeout())
}

/// An error of the client as the derived state's.
pub(crate) fn client_error(error: RedisError) -> DerivedError {
    ClientSnafu.into_error(Box::new(error))
}

struct Shared {
    client: Client,
    settings: ConnectionManagerConfig,
    deadline: Duration,
    /// The client's connection, which it makes again itself where the peer says that it is gone.
    manager: ArcSwapOption<ConnectionManager>,
    health: Health,
}

/// One process's connection to Redis.
pub(crate) struct Link {
    shared: Arc<Shared>,
    keeper: AbortHandle,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("connected", &self.connected())
            .field("health", &self.shared.health)
            .finish_non_exhaustive()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.keeper.abort();
    }
}

impl Link {
    /// Connects to `url` in the background, on the caller's runtime. Every call ends within
    /// `deadline`.
    pub(crate) fn open(url: &str, deadline: Duration) -> Result<Self> {
        let keepalive = socket2::TcpKeepalive::new()
            .with_time(Duration::from_secs(5))
            .with_interval(Duration::from_secs(2))
            .with_retries(3);
        let tcp = TcpSettings::default()
            .set_nodelay(true)
            .set_keepalive(keepalive);
        #[cfg(target_os = "linux")]
        let tcp = tcp.set_user_timeout(Duration::from_secs(10));
        let info = url
            .into_connection_info()
            .map_err(client_error)?
            .set_tcp_settings(tcp);
        let shared = Arc::new(Shared {
            client: Client::open(info).map_err(client_error)?,
            // The link's own deadline is the only one: the client's would hide a silence as an
            // error of its own.
            settings: ConnectionManagerConfig::new()
                .set_response_timeout(None)
                .set_connection_timeout(Some(Duration::from_secs(1))),
            deadline,
            manager: ArcSwapOption::empty(),
            health: Health::new(),
        });
        let keeper = tokio::spawn(Arc::clone(&shared).keep()).abort_handle();
        Ok(Link { shared, keeper })
    }

    /// Whether a connection stands and Redis answers on it.
    pub(crate) fn connected(&self) -> bool {
        self.shared.manager.load().is_some()
            && self.shared.health.shut_until.load(Ordering::Relaxed) == 0
    }

    /// The connection for one call of the kind `call`, or an error at once where Redis was never
    /// reached or is silent.
    pub(crate) fn connection(&self, call: CallLabel) -> Result<ConnectionManager> {
        let manager = self.shared.manager.load();
        let reason = match manager.as_deref() {
            None => "Redis is not connected yet",
            Some(_) if !self.shared.health.admits() => "Redis does not answer",
            Some(manager) => return Ok(manager.clone()),
        };
        ended(call, CallEndLabel::Unsent);
        UnavailableSnafu { reason }.fail()
    }

    /// A connection of its own that hears what is published on `channel`.
    pub(crate) async fn listen(&self, channel: &str) -> Result<redis::aio::PubSub> {
        let subscribed = async {
            let mut listener = self.shared.client.get_async_pubsub().await?;
            listener.subscribe(channel).await?;
            Ok(listener)
        };
        match tokio::time::timeout(CONNECT_DEADLINE, subscribed).await {
            Ok(listener) => listener.map_err(client_error),
            Err(_) => TimedOutSnafu {
                deadline_ms: u64::try_from(CONNECT_DEADLINE.as_millis()).unwrap_or(u64::MAX),
            }
            .fail(),
        }
    }

    /// The answer of `work`, a call of the kind `call`, within the deadline.
    pub(crate) async fn ask<T>(
        &self,
        call: CallLabel,
        work: impl Future<Output = RedisResult<T>>,
    ) -> Result<T> {
        let health = &self.shared.health;
        match tokio::time::timeout(self.shared.deadline, work).await {
            Ok(Ok(value)) => {
                health.answered();
                ended(call, CallEndLabel::Ok);
                Ok(value)
            }
            Ok(Err(error)) if answered(&error) => {
                health.answered();
                ended(call, CallEndLabel::Error);
                Err(client_error(error))
            }
            Ok(Err(error)) => {
                health.unanswered();
                ended(call, CallEndLabel::Silent);
                Err(client_error(error))
            }
            Err(_) => {
                health.unanswered();
                ended(call, CallEndLabel::Silent);
                TimedOutSnafu {
                    deadline_ms: u64::try_from(self.shared.deadline.as_millis())
                        .unwrap_or(u64::MAX),
                }
                .fail()
            }
        }
    }
}

fn ended(call: CallLabel, result: CallEndLabel) {
    DERIVED_METRICS
        .derived_calls_total
        .with(CallLabels { call, result })
        .inc();
}

impl Shared {
    /// Makes the first connection, and a new one whenever Redis falls silent, until dropped.
    async fn keep(self: Arc<Self>) {
        loop {
            let mut wait = CONNECT_FIRST;
            let mut failed = 0_u32;
            loop {
                match tokio::time::timeout(CONNECT_DEADLINE, self.connect()).await {
                    Ok(Ok(())) => break,
                    Ok(Err(error)) => complain(failed, &format!("{error:?}")),
                    Err(_) => complain(failed, "no connection in time"),
                }
                failed = failed.saturating_add(1);
                tokio::time::sleep(jittered(wait)).await;
                wait = (wait * 2).min(CONNECT_MAX);
                // The old connection may have come back meanwhile.
                if self.manager.load().is_some() && !self.silent() {
                    break;
                }
            }
            self.health.fell_silent.notified().await;
        }
    }

    fn silent(&self) -> bool {
        self.health.shut_until.load(Ordering::Relaxed) != 0
    }

    async fn connect(&self) -> Result<()> {
        let mut manager = self
            .client
            .get_connection_manager_with_config(self.settings.clone())
            .await
            .map_err(client_error)?;
        let (secs, micros): (i64, i64) = redis::cmd("TIME")
            .query_async(&mut manager)
            .await
            .map_err(client_error)?;
        check_clock(secs * 1000 + micros / 1000, local_now_ms())?;
        self.manager.store(Some(Arc::new(manager)));
        self.health.answered();
        DERIVED_METRICS.derived_connected.set(1);
        DERIVED_METRICS.derived_connections_total.inc();
        Ok(())
    }
}

fn complain(failed: u32, why: &str) {
    if failed.is_multiple_of(WARN_EVERY) {
        tracing::warn!(attempts = failed + 1, why, "Redis cannot be used");
    } else {
        tracing::debug!(attempts = failed + 1, why, "Redis cannot be used");
    }
}

/// `wait`, 20% to either side.
fn jittered(wait: Duration) -> Duration {
    // The last byte of a UUIDv7 is random.
    let random = f64::from(agentrun_identity::Uuid::now_v7().as_bytes()[15]) / 255.0;
    wait.mul_f64(0.8 + 0.4 * random)
}

pub(crate) fn local_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "link.test.rs"]
mod tests;
