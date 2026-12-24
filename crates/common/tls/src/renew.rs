//! Renewed certificates, taken without a restart: at `SIGHUP`, and within a minute where nobody
//! sends one, for a certificate manager writes files and knows no process.

use std::pin::pin;
use std::time::Duration;

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet, Registry};
use agentrun_secret_file::FileMarks;
use parking_lot::Mutex;
use tokio::signal::unix::{SignalKind, signal};
use tokio::time::Instant;

use crate::error::Error;
use crate::identity::{HopIdentity, Reloaded, WeakIdentity, now_secs};

/// How often the files are looked at.
pub const LOOK_EVERY: Duration = Duration::from_secs(60);

/// The part of its life at whose rest a certificate should have been renewed long ago.
const LATE: f64 = 0.2;

/// How often a late renewal is reported.
const REPORT_EVERY: Duration = Duration::from_secs(3_600);

/// How a try to take changed files ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum RenewalResult {
    /// The new certificate or CA is in use.
    Renewed,
    /// The files hold what is in use.
    Unchanged,
    /// The files were refused; what was in use still is.
    Refused,
}

/// The families of a process that holds a transport identity.
#[derive(Collection, Debug)]
#[metrics(prefix = "agentrun_tls_")]
pub struct TlsMetrics {
    /// Tries to take the identity's files again, by how they ended.
    pub renewals_total: Counter<RenewalResult, { RenewalResult::CARDINALITY }>,
    /// The end of the certificate in use, in Unix seconds; the soonest one of a process with more
    /// than one identity, and 0 for none.
    pub certificate_not_after_timestamp_seconds: Gauge,
}

static METRICS: TlsMetrics = TlsMetrics::new();

/// Registers the families in the registry of a process.
pub fn register_metrics(registry: &Registry) {
    registry.register_collection(&METRICS);
}

/// The identities loaded from files that no keeper has taken yet.
static ENROLLED: Mutex<Vec<WeakIdentity>> = Mutex::new(Vec::new());

/// Gives an identity to the keeper of this process.
pub(crate) fn enroll(identity: WeakIdentity) {
    ENROLLED.lock().push(identity);
}

/// One identity and what is known of its files.
#[derive(Debug)]
struct Renewal {
    identity: WeakIdentity,
    /// The files as they were at the last try; empty before the first, which therefore always takes
    /// place: a file may have changed since the start read it.
    tried: FileMarks,
    reported: Option<Instant>,
}

impl Renewal {
    fn new(identity: WeakIdentity) -> Self {
        Renewal {
            identity,
            tried: FileMarks::default(),
            reported: None,
        }
    }

    /// Takes the files again if one changed since the last try, or if `asked`. A refusal is
    /// reported once for each change and leaves the identity as it is.
    fn turn(&mut self, identity: &HopIdentity, asked: bool) -> Option<Result<Reloaded, Error>> {
        let marks = identity.marks();
        if !asked && marks == self.tried {
            return None;
        }
        self.tried = marks;
        let taken = identity.reload();
        let result = match &taken {
            Ok(Reloaded::New) => {
                tracing::info!(not_after = ?not_after(identity), "the renewed certificate is in use");
                RenewalResult::Renewed
            }
            Ok(Reloaded::Same) => RenewalResult::Unchanged,
            Err(error) => {
                tracing::warn!(%error, "the certificate files are refused; the old certificate stays in use");
                RenewalResult::Refused
            }
        };
        METRICS.renewals_total.with(result).inc();
        Some(taken)
    }

    /// Warns, once an hour, of a certificate with less than a fifth of its life left.
    fn report_late(&mut self, identity: &HopIdentity) {
        let Some(validity) = identity.validity() else {
            return;
        };
        let now = now_secs();
        let due = self.reported.is_none_or(|at| at.elapsed() >= REPORT_EVERY);
        if validity.left(now) < LATE && due {
            self.reported = Some(Instant::now());
            tracing::warn!(
                left_secs = validity.not_after.saturating_sub(now),
                "the certificate ends soon and was not renewed; after its end no peer accepts it"
            );
        }
    }
}

/// The end of the certificate an identity presents.
fn not_after(identity: &HopIdentity) -> Option<i64> {
    identity.validity().map(|validity| validity.not_after)
}

/// Looks after every identity this process loaded from files, or loads later, until `stop`: takes
/// their files again at `SIGHUP` and when one of them changed. A process runs one of these.
pub async fn keep_identities(stop: impl Future<Output = ()>) {
    keep(&ENROLLED, stop).await;
}

async fn keep(enrolled: &Mutex<Vec<WeakIdentity>>, stop: impl Future<Output = ()>) {
    let mut kept: Vec<Renewal> = Vec::new();
    let mut hangup = signal(SignalKind::hangup())
        .inspect_err(|error| tracing::warn!(%error, "no signal renews the certificates; a changed file does"))
        .ok();
    let mut stop = pin!(stop);
    let mut asked = false;
    loop {
        kept.extend(enrolled.lock().drain(..).map(Renewal::new));
        let mut soonest: Option<i64> = None;
        kept.retain_mut(|renewal| {
            let Some(identity) = renewal.identity.upgrade() else {
                return false;
            };
            renewal.turn(&identity, asked);
            renewal.report_late(&identity);
            soonest = soonest.into_iter().chain(not_after(&identity)).min();
            true
        });
        METRICS
            .certificate_not_after_timestamp_seconds
            .set(soonest.unwrap_or(0));
        asked = tokio::select! {
            () = &mut stop => return,
            () = tokio::time::sleep(LOOK_EVERY) => false,
            () = received(hangup.as_mut()) => true,
        };
    }
}

/// The next signal, or never.
async fn received(signal: Option<&mut tokio::signal::unix::Signal>) {
    let received = match signal {
        Some(signal) => signal.recv().await,
        None => None,
    };
    if received.is_none() {
        std::future::pending::<()>().await;
    }
}

#[cfg(test)]
#[path = "renew.test.rs"]
mod tests;
