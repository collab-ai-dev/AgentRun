//! The process around a gateway: what it reads at its start and again while it runs, its two
//! listeners, and its stop.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agentrun_http_server::{ServeBounds, Stop};
use agentrun_metrics::Registry;
use agentrun_secret_file::FileMarks;
use agentrun_telemetry::{MetricsAddress, MetricsListener};
use agentrun_tls::{HopListener, HopPeer, ListenerMode, ListenerSettings, PeerCertificates};
use http::Extensions;
use snafu::ResultExt;
use tokio::signal::unix::Signal;
use tokio_util::sync::CancellationToken;

use crate::assets::Assets;
use crate::config::{MAX_CONNECTIONS, Settings};
use crate::connector::SdkPortConnector;
use crate::error::{ListenSnafu, MetricsSnafu, NeedsRestartSnafu, ReadSnafu, Result};
use crate::metrics::{METRICS, ReloadResult};
use crate::owners::Owners;
use crate::server::{Gateway, Peer};

/// How often the files are looked at that somebody else writes.
const LOOK_EVERY: Duration = Duration::from_secs(10);

/// The bounds of the browsers' listener. A proxy in front keeps its connections for less than
/// `idle`, or it would send a request into one that closes.
const BOUNDS: ServeBounds = ServeBounds {
    connections: 2 * *MAX_CONNECTIONS.end(),
    head: Duration::from_secs(10),
    head_bytes: 16 << 10,
    idle: Duration::from_secs(75),
    stuck: Duration::from_secs(60),
};

fn owner_ca(settings: &Settings) -> Result<Option<Vec<u8>>> {
    let read = |path| std::fs::read(path).context(ReadSnafu { path });
    settings.owner_ca_file.as_ref().map(read).transpose()
}

/// A gateway of `settings`: the assets read, the owner endpoints known and the owner connector
/// built. A configuration check prepares one and serves nothing.
pub fn prepare(settings: Settings) -> Result<Arc<Gateway<SdkPortConnector>>> {
    let assets = Assets::load(
        &settings.assets_dir,
        settings.browser_origin.socket_origin(),
    )?;
    let owners = Owners::new(settings.owners.read()?.unwrap_or_default());
    let connector = SdkPortConnector::new(owner_ca(&settings)?.as_deref(), settings.limits.owner)?;
    Ok(Gateway::new(settings, owners, connector, assets))
}

/// Gives a running gateway what changed in its files: its owner endpoints and the CA of its owners.
/// Everything is read and checked before the first of it is taken, and no session ends for it.
pub struct Reloader {
    /// The configuration file, where there is one.
    file: Option<PathBuf>,
    read: Box<dyn Fn() -> Result<Settings> + Send + Sync>,
    settings: Settings,
    /// The configuration file as it was when it was last read.
    written: FileMarks,
    /// The files that the settings name, as they were when they were last read.
    marks: FileMarks,
    gateway: Arc<Gateway<SdkPortConnector>>,
}

impl std::fmt::Debug for Reloader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reloader")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

fn marks(settings: &Settings) -> FileMarks {
    let table = settings.owners.table();
    FileMarks::of(table.into_iter().chain(settings.owner_ca_file.as_deref()))
}

impl Reloader {
    /// A gateway of the settings that `read` gives, and its reloader. `read` is asked again at
    /// each reload; `file` is what it reads, if anything.
    pub fn start(
        file: Option<PathBuf>,
        read: impl Fn() -> Result<Settings> + Send + Sync + 'static,
    ) -> Result<Self> {
        let written = FileMarks::of(&file);
        let settings = read()?;
        Ok(Reloader {
            read: Box::new(read),
            written,
            marks: marks(&settings),
            gateway: prepare(settings.clone())?,
            settings,
            file,
        })
    }

    /// The gateway.
    pub fn gateway(&self) -> &Arc<Gateway<SdkPortConnector>> {
        &self.gateway
    }

    /// Reads the settings again and installs the owner endpoints and the CA. A change of another
    /// setting needs a restart, and refuses the whole reload.
    pub fn reload(&mut self) -> Result<()> {
        // The marks come first: a file that changes while it is read is read again.
        self.written = FileMarks::of(&self.file);
        let settings = (self.read)()?;
        let same_but_owners = Settings {
            owners: settings.owners.clone(),
            owner_ca_file: settings.owner_ca_file.clone(),
            ..self.settings.clone()
        };
        if same_but_owners != settings {
            return NeedsRestartSnafu.fail();
        }
        self.install(settings)
    }

    fn install(&mut self, settings: Settings) -> Result<()> {
        self.marks = marks(&settings);
        let ca = owner_ca(&settings)?;
        let endpoints = settings.owners.read()?;
        self.gateway.connector().trust(ca.as_deref())?;
        // A table that vanished is one that is about to come again.
        if let Some(endpoints) = endpoints {
            self.gateway.owners().replace(endpoints);
        }
        self.settings = settings;
        Ok(())
    }

    /// Reads again what changed; `None` where nothing did. A file that was refused is not read
    /// again before it changes.
    fn look(&mut self) -> Option<Result<()>> {
        if self.written.again() != self.written {
            return Some(self.reload());
        }
        (self.marks.again() != self.marks).then(|| self.install(self.settings.clone()))
    }

    /// Reloads at each `hangup` and looks at the files in between, for as long as it is polled.
    pub async fn run(mut self, mut hangup: Signal) {
        let mut look = tokio::time::interval(LOOK_EVERY);
        look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let outcome = tokio::select! {
                Some(()) = hangup.recv() => Some(self.reload()),
                _ = look.tick() => self.look(),
            };
            match outcome {
                None => {}
                Some(Ok(())) => {
                    METRICS.reloads_total.with(ReloadResult::Ok).inc();
                    tracing::info!(owners = self.gateway.owners().now().len(), "reloaded");
                }
                Some(Err(error)) => {
                    METRICS.reloads_total.with(ReloadResult::Refused).inc();
                    tracing::error!(error = ?error, "not reloaded: the gateway serves on as it was");
                }
            }
        }
    }
}

/// Serves the gateway of `reloader` until `shutdown` completes and its stop is over: browsers on
/// the loopback listener, the metrics of `registry` and the health routes on theirs.
pub async fn serve<F>(
    reloader: Reloader,
    registry: &'static Registry,
    hangup: Signal,
    shutdown: F,
) -> Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    let gateway = Arc::clone(reloader.gateway());
    let listener = HopListener::bind(
        reloader.settings.listen,
        ListenerSettings::new(
            ListenerMode::LoopbackCleartext,
            PeerCertificates::WherePresented,
        ),
        None,
    )
    .await
    .context(ListenSnafu)?;
    let metrics = MetricsListener::bind(
        MetricsAddress::Tcp(reloader.settings.metrics_listen),
        &reloader.settings.metrics_access,
        registry,
    )
    .await
    .context(MetricsSnafu)?
    .with_routes(gateway.health());
    tracing::info!(
        listen = %listener.local_addr(),
        metrics = %metrics.local_address(),
        owners = gateway.owners().now().len(),
        "desktop gateway serving"
    );
    let metrics_stop = CancellationToken::new();
    let metrics = tokio::spawn(metrics.serve(metrics_stop.clone().cancelled_owned()));
    let stop = Stop::default();
    let mark = |peer: &HopPeer, extensions: &mut Extensions| {
        extensions.insert(Peer(peer.address.ip()));
    };
    let served = tokio::spawn(agentrun_http_server::serve(
        listener,
        gateway.router(),
        BOUNDS,
        stop.clone(),
        mark,
    ));
    tokio::select! {
        () = shutdown => {}
        () = reloader.run(hangup) => {}
    }
    let left = gateway.stop(|| stop.finish.cancel()).await;
    if left > 0 {
        tracing::warn!(sessions = left, "desktop sessions still open at stop");
    }
    stop.cut.cancel();
    let _ = served.await;
    metrics_stop.cancel();
    let _ = metrics.await;
    Ok(())
}

#[cfg(test)]
#[path = "process.test.rs"]
mod tests;
