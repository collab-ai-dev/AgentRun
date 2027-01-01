//! Credentials of a signing origin and the provider that keeps them fresh.
//!
//! A provider refreshes on a thread of its own; no request waits for it. A request that finds
//! no usable credential is refused at once as retryable (`credentials pending`). A `401` or `403`
//! tells the provider what was refused ([`Refusal`]): it withholds a refused credential and
//! refreshes, and goes on serving one whose object was refused.

use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime};

use agentrun_secret_file::{Error as SecretFileError, read_secret_file};
use parking_lot::{Condvar, Mutex};
use serde::Deserialize;

use crate::error::{CredentialSourceSnafu, CredentialsPendingSnafu, OriginError, Result};
use crate::metrics::{CredentialFetch, METRICS};
use crate::refusal::Refusal;

/// The least time between two fetches of one source.
pub const MIN_FETCH_SPACING: Duration = Duration::from_secs(1);
/// The first wait after a failed fetch.
pub const FIRST_BACKOFF: Duration = Duration::from_secs(1);
/// The longest wait after failed fetches.
pub const MAX_BACKOFF: Duration = Duration::from_secs(60);
/// How long a credential command may run.
pub const PROCESS_TIMEOUT: Duration = Duration::from_secs(60);
/// How often a process that waits for its first credential looks for it.
const WARM_POLL: Duration = Duration::from_millis(5);
/// How long until a source that gave the refused credential again is asked once more: its own cache
/// may lag behind a rotation.
const SAME_AGAIN: Duration = Duration::from_secs(10);
/// How long until a refusal that does not say what it refuses asks for a fetch again.
const UNKNOWN_AGAIN: Duration = Duration::from_secs(60);
/// The longest output a credential command or file may have.
const MAX_DOCUMENT_BYTES: u64 = 64 << 10;

/// One credential: an access key, its secret, an optional session token and expiry.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    access_key_id: String,
    secret_access_key: String,
    session_token: Option<String>,
    expiration: Option<SystemTime>,
}

impl Credentials {
    /// A credential of these parts.
    pub fn new(
        access_key_id: impl Into<String>,
        secret_access_key: impl Into<String>,
        session_token: Option<String>,
        expiration: Option<SystemTime>,
    ) -> Self {
        Credentials {
            access_key_id: access_key_id.into(),
            secret_access_key: secret_access_key.into(),
            session_token,
            expiration,
        }
    }

    /// The access key ID.
    pub fn access_key_id(&self) -> &str {
        &self.access_key_id
    }

    /// The secret access key.
    pub fn secret_access_key(&self) -> &str {
        &self.secret_access_key
    }

    /// The session token, sent as `x-amz-security-token`.
    pub fn session_token(&self) -> Option<&str> {
        self.session_token.as_deref()
    }

    /// When the credential stops being valid, if it does.
    pub fn expiration(&self) -> Option<SystemTime> {
        self.expiration
    }

    /// Whether `other` signs as this one does, whenever either ends.
    fn is_key_of(&self, other: &Credentials) -> bool {
        self.access_key_id == other.access_key_id
            && self.secret_access_key == other.secret_access_key
            && self.session_token == other.session_token
    }

    /// Whether the credential is still valid at `now`.
    pub fn is_valid_at(&self, now: SystemTime) -> bool {
        self.expiration.is_none_or(|expiry| now < expiry)
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The secret and the token print as nothing.
        f.debug_struct("Credentials")
            .field("access_key_id", &self.access_key_id)
            .field("expiration", &self.expiration)
            .finish_non_exhaustive()
    }
}

/// Where a signing origin's credentials come from.
#[derive(Clone, PartialEq, Eq)]
pub enum CredentialSource {
    /// An access key and secret in the configuration (tests).
    Static {
        access_key_id: String,
        secret_access_key: String,
    },
    /// `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and an optional `AWS_SESSION_TOKEN`, read once.
    Environment,
    /// A secret file in the `credential_process` JSON form, checked by a stat at most once a second
    /// and read again when it changes.
    File { path: PathBuf },
    /// A command (program and arguments) whose output is the `credential_process` JSON form.
    Process { command: Vec<String> },
}

impl fmt::Debug for CredentialSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CredentialSource::Static { access_key_id, .. } => f
                .debug_struct("Static")
                .field("access_key_id", access_key_id)
                .finish_non_exhaustive(),
            CredentialSource::Environment => f.write_str("Environment"),
            CredentialSource::File { path } => f.debug_struct("File").field("path", path).finish(),
            CredentialSource::Process { command } => {
                f.debug_struct("Process").field("command", command).finish()
            }
        }
    }
}

impl CredentialSource {
    /// Refuses a credential file that is there and is no secret file, or holds no credential. One
    /// that is missing may still come: the provider looks for it.
    pub fn check(&self) -> Result<()> {
        let CredentialSource::File { path } = self else {
            return Ok(());
        };
        let reason = match read_secret_file(path) {
            Err(SecretFileError::Read { .. }) => return Ok(()),
            Err(error) => error.to_string(),
            Ok(text) => match document_of(path, &text) {
                Err(reason) => reason,
                Ok(_) => return Ok(()),
            },
        };
        CredentialSourceSnafu { reason }.fail()
    }
}

/// When a credential fetched at `fetched` that expires at `expiry` is due for a refresh:
/// `fetched + max(lifetime / 4, min(lifetime / 2, lifetime − 15 min))`.
pub fn refresh_due(fetched: SystemTime, expiry: SystemTime) -> SystemTime {
    let lifetime = expiry.duration_since(fetched).unwrap_or(Duration::ZERO);
    let quarter = lifetime / 4;
    let half = lifetime / 2;
    let before_end = lifetime.saturating_sub(Duration::from_secs(15 * 60));
    fetched + quarter.max(half.min(before_end))
}

/// The wait after `failures` failed fetches in a row (at least one): 1 s doubling to 60 s, the
/// upper half drawn by `jitter` (0.0 to 1.0), never under one second.
pub fn failure_backoff(failures: u32, jitter: f64) -> Duration {
    let exponent = failures.saturating_sub(1).min(16);
    let full = FIRST_BACKOFF
        .saturating_mul(1u32 << exponent)
        .min(MAX_BACKOFF);
    let half = full / 2;
    let jittered = half + half.mul_f64(jitter.clamp(0.0, 1.0));
    jittered.max(MIN_FETCH_SPACING)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ProcessDocument {
    version: u32,
    access_key_id: String,
    secret_access_key: String,
    session_token: Option<String>,
    expiration: Option<String>,
}

/// Parses the `credential_process` JSON form.
pub fn parse_credential_document(text: &[u8]) -> Result<Credentials> {
    let document: ProcessDocument = serde_json::from_slice(text).map_err(|error| {
        CredentialSourceSnafu {
            reason: format!("not a credential_process document: {error}"),
        }
        .build()
    })?;
    if document.version != 1 {
        return CredentialSourceSnafu {
            reason: format!("credential document version {}", document.version),
        }
        .fail();
    }
    if document.access_key_id.is_empty() || document.secret_access_key.is_empty() {
        return CredentialSourceSnafu {
            reason: "an empty access key or secret",
        }
        .fail();
    }
    let expiration = match document.expiration {
        None => None,
        Some(text) => {
            let at: jiff::Timestamp = text.parse().map_err(|error| {
                CredentialSourceSnafu {
                    reason: format!("expiration {text:?}: {error}"),
                }
                .build()
            })?;
            Some(SystemTime::from(at))
        }
    };
    Ok(Credentials {
        access_key_id: document.access_key_id,
        secret_access_key: document.secret_access_key,
        session_token: document.session_token.filter(|t| !t.is_empty()),
        expiration,
    })
}

/// A draw from 0.0 to 1.0 for jitter.
pub(crate) fn jitter() -> f64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0),
    );
    (hasher.finish() >> 11) as f64 / (1u64 << 53) as f64
}

#[derive(Default)]
struct State {
    current: Option<Arc<Credentials>>,
    /// The current credential was refused; it is withheld until a fetch replaces it, or the source
    /// fails: it may still serve what the refusal was not about.
    withheld: bool,
    /// The source gave the refused credential again: it is handed out, and the source is asked
    /// at most every [`SAME_AGAIN`] for it.
    is_refused: bool,
    /// When a refusal that does not say what it refuses last asked for a fetch.
    unknown_asked: Option<SystemTime>,
    refresh_requested: bool,
    fetched_at: Option<SystemTime>,
    last_attempt: Option<SystemTime>,
    failures: u32,
    retry_at: Option<SystemTime>,
    last_error: Option<String>,
    fetches: u64,
}

struct Shared {
    source: CredentialSource,
    state: Mutex<State>,
    wake: Condvar,
    stop: AtomicBool,
}

struct Handle {
    shared: Arc<Shared>,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        let _guard = self.shared.state.lock();
        self.shared.wake.notify_all();
    }
}

/// The credentials of one signing origin, shared by every request and broker that signs for it.
#[derive(Clone)]
pub struct CredentialsProvider {
    handle: Arc<Handle>,
}

impl fmt::Debug for CredentialsProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.handle.shared.state.lock();
        f.debug_struct("CredentialsProvider")
            .field("source", &self.handle.shared.source)
            .field("ready", &state.current.is_some())
            .field("withheld", &state.withheld)
            .field("failures", &state.failures)
            .finish()
    }
}

impl CredentialsProvider {
    /// A provider over `source`, warmed when made: a static or environment credential is read
    /// now; a file or command is fetched at once on the provider's own thread. A file that is no
    /// secret file is refused here, and later is not read.
    pub fn new(source: CredentialSource) -> Result<Self> {
        source.check()?;
        Self::over(source)
    }

    /// The same for a process that serves without its origin too: a file that is no secret file
    /// is named in the log and looked at again, as one that is missing is.
    pub fn late(source: CredentialSource) -> Result<Self> {
        if let Err(error) = source.check() {
            tracing::error!(%error, "the origin's credential is not read yet; it is looked at again");
        }
        Self::over(source)
    }

    fn over(source: CredentialSource) -> Result<Self> {
        let shared = Arc::new(Shared {
            source,
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let threaded = match &shared.source {
            CredentialSource::Static {
                access_key_id,
                secret_access_key,
            } => {
                let credentials =
                    Credentials::new(access_key_id.clone(), secret_access_key.clone(), None, None);
                shared.state.lock().current = Some(Arc::new(credentials));
                false
            }
            CredentialSource::Environment => {
                let credentials = read_environment()?;
                shared.state.lock().current = Some(Arc::new(credentials));
                false
            }
            CredentialSource::File { .. } | CredentialSource::Process { .. } => true,
        };
        if threaded {
            let worker = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("origin-credentials".to_owned())
                .spawn(move || refresh_loop(&worker))
                .map_err(|error| {
                    CredentialSourceSnafu {
                        reason: format!("cannot start the refresh thread: {error}"),
                    }
                    .build()
                })?;
        }
        Ok(CredentialsProvider {
            handle: Arc::new(Handle { shared }),
        })
    }

    /// A provider of one fixed credential (tests and drills).
    pub fn fixed(credentials: Credentials) -> Self {
        let shared = Arc::new(Shared {
            source: CredentialSource::Static {
                access_key_id: credentials.access_key_id.clone(),
                secret_access_key: credentials.secret_access_key.clone(),
            },
            state: Mutex::new(State {
                current: Some(Arc::new(credentials)),
                ..State::default()
            }),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        CredentialsProvider {
            handle: Arc::new(Handle { shared }),
        }
    }

    /// The usable credential, or `credentials pending` at once.
    pub fn current(&self) -> Result<Arc<Credentials>> {
        let state = self.handle.shared.state.lock();
        match &state.current {
            Some(credentials)
                if (!state.withheld || state.failures > 0)
                    && credentials.is_valid_at(SystemTime::now()) =>
            {
                Ok(Arc::clone(credentials))
            }
            _ => CredentialsPendingSnafu.fail(),
        }
    }

    /// Waits until a credential is usable, for a process that sends one round of requests and
    /// ends. Answers the source's own error at its first failed fetch, and `credentials pending`
    /// where nothing was fetched within [`PROCESS_TIMEOUT`]. A serving process does not wait: it
    /// answers the pending request as retryable.
    pub async fn warmed(&self) -> Result<()> {
        let deadline = tokio::time::Instant::now() + PROCESS_TIMEOUT;
        loop {
            let pending = match self.current() {
                Ok(_) => return Ok(()),
                Err(pending) => pending,
            };
            if let Some(reason) = self.last_error() {
                return CredentialSourceSnafu { reason }.fail();
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(pending);
            }
            tokio::time::sleep(WARM_POLL).await;
        }
    }

    /// The origin refused a request signed with `credentials` for `refusal`. Whether a fresh
    /// credential may answer it: one is held by now, or asked of the source. A refused object, a
    /// wrong clock and a source that is read once (static, environment) are helped by none, and
    /// the credential serves every other request as before.
    pub fn refused(&self, credentials: &Arc<Credentials>, refusal: Refusal) -> bool {
        METRICS.refusals_total.with(refusal).inc();
        let shared = &self.handle.shared;
        let refreshable = matches!(
            shared.source,
            CredentialSource::File { .. } | CredentialSource::Process { .. }
        );
        if !refreshable || matches!(refusal, Refusal::Object | Refusal::Clock) {
            return false;
        }
        let mut state = shared.state.lock();
        let is_current = (state.current.as_ref()).is_some_and(|held| held.is_key_of(credentials));
        if !is_current {
            return true;
        }
        let now = SystemTime::now();
        let is_past = |at: Option<SystemTime>, wait: Duration| {
            at.is_none_or(|at| now.duration_since(at).unwrap_or(Duration::ZERO) >= wait)
        };
        if refusal == Refusal::Unknown {
            // The credential goes on serving: it may be the object. One fetch is worth the
            // question; what a fetch did not repair is taken for the object's.
            if state.refresh_requested {
                return true;
            }
            if !is_past(state.unknown_asked, UNKNOWN_AGAIN) {
                return false;
            }
            state.unknown_asked = Some(now);
        } else if state.is_refused {
            if !is_past(state.last_attempt, SAME_AGAIN) {
                return true;
            }
        } else {
            state.withheld = true;
        }
        state.refresh_requested = true;
        shared.wake.notify_all();
        true
    }

    /// Waits until `refused` is no longer the credential handed out, or until `until`.
    pub(crate) async fn renewed(&self, refused: &Arc<Credentials>, until: tokio::time::Instant) {
        while !(self.current()).is_ok_and(|held| !held.is_key_of(refused))
            && self.handle.shared.state.lock().refresh_requested
            && tokio::time::Instant::now() < until
        {
            tokio::time::sleep(WARM_POLL).await;
        }
    }

    /// The last fetch error, if the source is failing.
    pub fn last_error(&self) -> Option<String> {
        self.handle.shared.state.lock().last_error.clone()
    }

    /// The number of fetches made so far.
    pub fn fetches(&self) -> u64 {
        self.handle.shared.state.lock().fetches
    }
}

fn read_environment() -> Result<Credentials> {
    let read = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    match (read("AWS_ACCESS_KEY_ID"), read("AWS_SECRET_ACCESS_KEY")) {
        (Some(key), Some(secret)) => Ok(Credentials::new(
            key,
            secret,
            read("AWS_SESSION_TOKEN"),
            None,
        )),
        _ => CredentialSourceSnafu {
            reason: "AWS_ACCESS_KEY_ID or AWS_SECRET_ACCESS_KEY is not set",
        }
        .fail(),
    }
}

/// What a file looked like at its last stat.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(Stamp {
        len: meta.len(),
        modified: meta.modified().ok(),
    })
}

/// The credential of the file at `path`, which holds `text`.
fn document_of(path: &Path, text: &[u8]) -> std::result::Result<Credentials, String> {
    parse_credential_document(text).map_err(|error| match error {
        OriginError::CredentialSource { reason, .. } => format!("{}: {reason}", path.display()),
        error => format!("{}: {error}", path.display()),
    })
}

fn fetch(source: &CredentialSource) -> std::result::Result<Credentials, String> {
    match source {
        CredentialSource::File { path } => {
            let text = read_secret_file(path).map_err(|error| match error {
                SecretFileError::Read { path, error, .. } => format!("{}: {error}", path.display()),
                error => error.to_string(),
            })?;
            document_of(path, &text)
        }
        CredentialSource::Process { command } => run_process(command),
        CredentialSource::Static { .. } | CredentialSource::Environment => {
            Err("this source is read once".to_owned())
        }
    }
}

fn run_process(command: &[String]) -> std::result::Result<Credentials, String> {
    let Some((program, args)) = command.split_first() else {
        return Err("an empty credential command".to_owned());
    };
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    // Both are read while the command runs: one that says more than a pipe holds would wait.
    let output = said(child.stdout.take(), "output")?;
    let errors = said(child.stderr.take(), "errors")?;
    let started = std::time::Instant::now();
    let status = ended(&mut child, program, started)?;
    // A program that the command left running may hold a pipe open.
    let rest = || PROCESS_TIMEOUT.saturating_sub(started.elapsed());
    if !status.success() {
        let errors = errors.recv_timeout(rest()).unwrap_or_default();
        return Err(format!(
            "{program} exited with {status}{}",
            first_line(&errors)
        ));
    }
    let output = (output.recv_timeout(rest()))
        .map_err(|_| format!("{program} ended, and its output stays open"))?;
    if output.len() as u64 > MAX_DOCUMENT_BYTES {
        return Err(format!("{program}'s output is too long"));
    }
    parse_credential_document(&output).map_err(|e| e.to_string())
}

/// What a command prints to `pipe`, once it closed: one byte past the longest document at most, the
/// rest is read and dropped.
fn said(
    pipe: Option<impl Read + Send + 'static>,
    what: &str,
) -> std::result::Result<mpsc::Receiver<Vec<u8>>, String> {
    let (tell, told) = mpsc::channel();
    std::thread::Builder::new()
        .name(format!("credential-{what}"))
        .spawn(move || {
            let mut text = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = (pipe.by_ref())
                    .take(MAX_DOCUMENT_BYTES + 1)
                    .read_to_end(&mut text);
                let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            }
            let _ = tell.send(text);
        })
        .map_err(|error| format!("cannot read the command's {what}: {error}"))?;
    Ok(told)
}

/// The start of the first line of `text` after a colon, or nothing.
fn first_line(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    match text.lines().map(str::trim).find(|line| !line.is_empty()) {
        Some(line) => format!(": {}", line.chars().take(200).collect::<String>()),
        None => String::new(),
    }
}

/// Waits for the end of `child`, and ends it once it ran past [`PROCESS_TIMEOUT`].
fn ended(
    child: &mut Child,
    program: &str,
    started: std::time::Instant,
) -> std::result::Result<ExitStatus, String> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if started.elapsed() > PROCESS_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} ran past {PROCESS_TIMEOUT:?}"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => return Err(format!("cannot wait for {program}: {e}")),
        }
    }
}

/// `credentials`, unless their time is over: they would serve no request, and be due for another
/// fetch at once.
fn unexpired(credentials: Credentials) -> std::result::Result<Credentials, String> {
    match credentials.expiration {
        Some(over) if !credentials.is_valid_at(SystemTime::now()) => {
            let at = jiff::Timestamp::try_from(over).map(|at| at.to_string());
            Err(format!(
                "a credential that expired at {}",
                at.unwrap_or_default()
            ))
        }
        _ => Ok(credentials),
    }
}

fn refresh_loop(shared: &Shared) {
    let watch_file = match &shared.source {
        CredentialSource::File { path } => Some(path.clone()),
        _ => None,
    };
    let mut last_stamp: Option<Stamp> = None;
    let mut last_stat: Option<SystemTime> = None;
    loop {
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let now = SystemTime::now();
        let mut fetch_now = false;
        {
            let state = shared.state.lock();
            let spaced = state.last_attempt.is_none_or(|at| {
                now.duration_since(at).unwrap_or(Duration::ZERO) >= MIN_FETCH_SPACING
            });
            if state.current.is_none() && state.last_attempt.is_none() {
                fetch_now = true;
            } else if let Some(retry_at) = state.retry_at {
                fetch_now = now >= retry_at;
            } else if state.refresh_requested && spaced {
                fetch_now = true;
            } else if let (Some(fetched), Some(expiry)) = (
                state.fetched_at,
                state.current.as_ref().and_then(|c| c.expiration),
            ) {
                fetch_now = now >= refresh_due(fetched, expiry) && spaced;
            }
        }
        if !fetch_now
            && let Some(path) = &watch_file
            && last_stat.is_none_or(|at| {
                now.duration_since(at).unwrap_or(Duration::ZERO) >= MIN_FETCH_SPACING
            })
        {
            last_stat = Some(now);
            let stamp = stamp_of(path);
            if stamp != last_stamp {
                fetch_now = stamp.is_some() || last_stamp.is_some();
            }
        }
        if fetch_now {
            if let Some(path) = &watch_file {
                last_stamp = stamp_of(path);
            }
            let outcome = fetch(&shared.source).and_then(unexpired);
            let at = SystemTime::now();
            let mut state = shared.state.lock();
            state.last_attempt = Some(at);
            state.fetches += 1;
            match outcome {
                Ok(credentials) => {
                    let was_refused = state.withheld || state.is_refused;
                    let is_same =
                        (state.current.as_ref()).is_some_and(|held| held.is_key_of(&credentials));
                    let fetch = if is_same {
                        CredentialFetch::Same
                    } else {
                        CredentialFetch::Fresh
                    };
                    METRICS.credential_fetches_total.with(fetch).inc();
                    state.is_refused = is_same && was_refused;
                    state.current = Some(Arc::new(credentials));
                    state.withheld = false;
                    state.refresh_requested = false;
                    state.fetched_at = Some(at);
                    state.failures = 0;
                    state.retry_at = None;
                    state.last_error = None;
                }
                Err(reason) => {
                    METRICS
                        .credential_fetches_total
                        .with(CredentialFetch::Failed)
                        .inc();
                    state.failures = state.failures.saturating_add(1);
                    if state.failures.is_power_of_two() {
                        tracing::warn!(
                            source = ?shared.source,
                            failures = state.failures,
                            %reason,
                            "the origin's credential could not be fetched"
                        );
                    }
                    state.retry_at = Some(at + failure_backoff(state.failures, jitter()));
                    state.last_error = Some(reason);
                }
            }
            continue;
        }
        let mut state = shared.state.lock();
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        // Wake for the next due time, at least once a second, or when asked.
        let mut wait = MIN_FETCH_SPACING;
        if let Some(retry_at) = state.retry_at {
            wait = wait.min(retry_at.duration_since(now).unwrap_or(Duration::ZERO));
        }
        if let (Some(fetched), Some(expiry)) = (
            state.fetched_at,
            state.current.as_ref().and_then(|c| c.expiration),
        ) {
            let mut due = refresh_due(fetched, expiry);
            if let Some(at) = state.last_attempt {
                due = due.max(at + MIN_FETCH_SPACING);
            }
            wait = wait.min(due.duration_since(now).unwrap_or(Duration::ZERO));
        }
        if state.refresh_requested
            && let Some(at) = state.last_attempt
        {
            let spaced = at + MIN_FETCH_SPACING;
            wait = wait.min(spaced.duration_since(now).unwrap_or(Duration::ZERO));
        }
        shared
            .wake
            .wait_for(&mut state, wait.max(Duration::from_millis(1)));
    }
}

#[cfg(test)]
#[path = "credentials.test.rs"]
mod tests;
