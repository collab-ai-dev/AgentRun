//! What a running ingress reads again: at `SIGHUP` its file and every secret, and within a minute a
//! secret that was replaced with no signal. All of it is read and checked first and then installed
//! whole, so a request sees the old values or the new ones, and an error changes nothing.
//!
//! No connection ends for it. A request takes one [`Live`] at its start and keeps it; the pools of
//! an older one close when its last request ends.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_http_server::TrustedProxies;
use agentrun_relay::HeadBounds;
use agentrun_secret_file::FileMarks;
use agentrun_ticket::{ForwardingKey, OfflineVerifier};
use agentrun_tls::{HopIdentity, read_secret_file};
use snafu::ResultExt;
use tokio::signal::unix::Signal;
use tokio::sync::watch;

use crate::api::ApiClient;
use crate::config::IngressConfig;
use crate::connection::ConnectionBounds;
use crate::drain::{Drain, StopBounds};
use crate::error::{IngressError, InvalidConfigSnafu, KeySnafu, NeedsRestartSnafu, TransportSnafu};
use crate::metrics::{METRICS, ReloadResult};
use crate::node_table::NodeTable;
use crate::owner_client::OwnerClients;
use crate::owners::{LookupSettings, OwnerLookup};
use crate::proxy::{IngressSettings, PublicIngress};

/// How often the secret files are looked at.
pub const LOOK_EVERY: Duration = agentrun_tls::LOOK_EVERY;

/// The part of an ingress that a reload replaces.
#[derive(Debug)]
pub struct Live {
    /// The ticket keys and the tickets remembered under them.
    pub verifier: OfflineVerifier,
    /// The key that seals the forwarded metadata.
    pub forwarding: ForwardingKey,
    /// The proxies whose word about the client is taken.
    pub trusted: TrustedProxies,
    /// The bounds of an owner's response head, restarted by body progress.
    pub head_bounds: HeadBounds,
    /// The bounds of a client's connection. An open one keeps those it began with.
    pub connection: ConnectionBounds,
    /// How long the phases of a stop last.
    pub stop: StopBounds,
    /// The connections to owners.
    pub clients: Arc<OwnerClients>,
}

/// The secrets that a configuration names.
struct Secrets {
    forwarding: ForwardingKey,
    token: String,
}

impl Secrets {
    fn read(config: &IngressConfig) -> Result<Self, IngressError> {
        let forwarding = ForwardingKey::from_key_text(&secret_text(&config.metadata_key_file)?)
            .context(KeySnafu)?;
        let token = secret_text(&config.control_plane.service_token_file)?;
        config.check_service_token(&token)?;
        Ok(Secrets { forwarding, token })
    }

    fn marks(config: &IngressConfig) -> FileMarks {
        FileMarks::of([
            &config.metadata_key_file,
            &config.control_plane.service_token_file,
        ])
    }
}

fn secret_text(path: &Path) -> Result<String, IngressError> {
    let bytes = read_secret_file(path).context(TransportSnafu)?;
    let refuse = |what: &str| {
        InvalidConfigSnafu {
            reason: format!("{} {what}", path.display()),
        }
        .build()
    };
    let text = String::from_utf8(bytes).map_err(|_| refuse("is not text"))?;
    match text.trim() {
        "" => Err(refuse("is empty")),
        text => Ok(text.to_owned()),
    }
}

fn load_identity(config: &IngressConfig) -> Result<Option<HopIdentity>, IngressError> {
    let files = config.tls.as_ref().map(|tls| tls.files());
    let identity = files.as_ref().map(HopIdentity::load);
    identity.transpose().context(TransportSnafu)
}

fn installs(identity: Option<&HopIdentity>) -> u64 {
    identity.map_or(0, HopIdentity::installs)
}

fn lookup_settings(config: &IngressConfig) -> LookupSettings {
    let cp = &config.control_plane;
    LookupSettings {
        route_cache_entries: cp.route_cache_entries,
        refresh_period: Duration::from_secs(cp.node_table_refresh_secs),
        unknown_tag_refresh: Duration::from_millis(cp.unknown_tag_refresh_ms),
    }
}

fn owner_clients(
    config: &IngressConfig,
    identity: Option<&HopIdentity>,
) -> Result<Arc<OwnerClients>, IngressError> {
    let timeout = config.owner_connect_timeout();
    let addresses = config.owner_addresses()?;
    let clients = OwnerClients::new(identity.cloned(), timeout, addresses);
    Ok(Arc::new(clients))
}

/// Builds the ingress from its configuration and gives it what changed since.
#[derive(Debug)]
pub struct Reloader {
    path: PathBuf,
    /// The configuration in force.
    config: IngressConfig,
    /// The secret files as they were before they were last read.
    marks: FileMarks,
    identity: Option<HopIdentity>,
    /// The renewals of the identity this has seen.
    installs: u64,
    /// Whether the open pools began with an older certificate than the identity has.
    old_pools: bool,
    api: Arc<ApiClient>,
    ingress: Arc<PublicIngress<ApiClient>>,
}

impl Reloader {
    /// Reads every secret that `config` names, which the file at `path` held, and builds the
    /// ingress. It routes by the node table `kept` until it has a newer one.
    pub fn start(
        path: PathBuf,
        config: IngressConfig,
        kept: Option<NodeTable>,
        drain: Arc<Drain>,
    ) -> Result<Self, IngressError> {
        let marks = Secrets::marks(&config);
        let secrets = Secrets::read(&config)?;
        let identity = load_identity(&config)?;
        let cp = &config.control_plane;
        let api = Arc::new(ApiClient::new(
            cp.endpoints.clone(),
            secrets.token,
            Duration::from_millis(cp.lookup_timeout_ms),
            identity.clone(),
        ));
        let owners = OwnerLookup::new(Arc::clone(&api), lookup_settings(&config), kept);
        let live = Live {
            verifier: OfflineVerifier::new(config.key_set()?, config.clock_skew_secs),
            forwarding: secrets.forwarding,
            trusted: TrustedProxies::new(config.trusted_proxies()?),
            head_bounds: config.head_bounds(),
            connection: config.connection_bounds(),
            stop: config.stop_bounds(),
            clients: owner_clients(&config, identity.as_ref())?,
        };
        let settings = IngressSettings {
            scheme: config.scheme()?,
            domains: config.domains(),
            admission: config.admission_bounds(),
            clients: config.client_bounds(),
        };
        let ingress = Arc::new(PublicIngress::new(settings, live, Arc::new(owners), drain));
        Ok(Reloader {
            path,
            config,
            marks,
            installs: installs(identity.as_ref()),
            identity,
            old_pools: false,
            api,
            ingress,
        })
    }

    /// The ingress this reloader serves.
    pub fn ingress(&self) -> &Arc<PublicIngress<ApiClient>> {
        &self.ingress
    }

    /// Reads the configuration file and every secret again if `asked`, else the secrets if one of
    /// their files or the certificate changed; none where nothing did. An error keeps everything as
    /// it was, and a changed file is not tried again before its next change.
    pub fn turn(&mut self, asked: bool) -> Option<Result<(), IngressError>> {
        let changed =
            self.marks.again() != self.marks || installs(self.identity.as_ref()) != self.installs;
        if !asked && !changed {
            return None;
        }
        let taken = self.take(asked);
        let result = match &taken {
            Ok(()) => {
                tracing::info!(asked, "the configuration and its secrets are reloaded");
                ReloadResult::Ok
            }
            Err(error) => {
                tracing::error!(asked, %error, stack = ?error, "the reload is refused; everything stays as it was");
                ReloadResult::Refused
            }
        };
        METRICS.reloads_total.with(result).inc();
        Some(taken)
    }

    fn take(&mut self, asked: bool) -> Result<(), IngressError> {
        self.marks = self.marks.again();
        let renewed = installs(self.identity.as_ref());
        self.old_pools |= std::mem::replace(&mut self.installs, renewed) != renewed;
        let config = if asked {
            IngressConfig::load(&self.path)?
        } else {
            self.config.clone()
        };
        if let Some(key) = config.needs_restart(&self.config) {
            return NeedsRestartSnafu { key }.fail();
        }
        let marks = Secrets::marks(&config);
        let secrets = Secrets::read(&config)?;
        let other_files = config.tls != self.config.tls;
        // The files in use are renewed on their own, whoever holds the identity.
        let identity = if other_files {
            load_identity(&config)?
        } else {
            self.identity.clone()
        };
        let keys = config.key_set()?;
        let trusted = TrustedProxies::new(config.trusted_proxies()?);
        let held = self.ingress.live();
        let other_pools = other_files
            || self.old_pools
            || config.owner_connect_timeout() != self.config.owner_connect_timeout()
            || config.owner_addresses()? != self.config.owner_addresses()?;
        let clients = if other_pools {
            owner_clients(&config, identity.as_ref())?
        } else {
            Arc::clone(&held.clients)
        };

        // Nothing fails from here on.
        self.ingress.install(Live {
            verifier: held.verifier.reload(keys, config.clock_skew_secs),
            forwarding: secrets.forwarding,
            trusted,
            head_bounds: config.head_bounds(),
            connection: config.connection_bounds(),
            stop: config.stop_bounds(),
            clients,
        });
        self.api.install(
            config.control_plane.endpoints.clone(),
            secrets.token,
            Duration::from_millis(config.control_plane.lookup_timeout_ms),
            identity.clone(),
        );
        self.ingress.owners().set_periods(&lookup_settings(&config));
        self.marks = marks;
        self.installs = installs(identity.as_ref());
        self.old_pools = false;
        self.identity = identity;
        self.config = config;
        Ok(())
    }

    /// Reloads at each `hangup`, and what changed on its own every [`LOOK_EVERY`], until `stop` is
    /// set.
    pub async fn run(mut self, mut hangup: Signal, mut stop: watch::Receiver<bool>) {
        loop {
            let asked = tokio::select! {
                _ = stop.wait_for(|stop| *stop) => return,
                Some(()) = hangup.recv() => true,
                () = tokio::time::sleep(LOOK_EVERY) => false,
            };
            self.turn(asked);
        }
    }
}

#[cfg(test)]
#[path = "reload.test.rs"]
mod tests;
