//! The remote process composed from its settings: the read engine and the hydration store,
//! the durable origin client and the publication steps over it (asking the cell, where the node
//! has one, which copies are present), the peer endpoint (its client, its named-peer imports
//! and, where the node serves its peers, its provider over the objects, documents and roots the
//! node holds) and the backings' driver over a device plane.
//!
//! The device plane is the caller's: ublk on Linux ([`crate::driver::ublk::UblkPlane`]), a fake
//! in tests. With no plane, every backing open is refused as unsupported, as a node that serves
//! no remote memory and no remote root refuses it.

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_layer_codec::FramePool;
use agentrun_origin::{Origin, OriginClient, OriginConfig};
use agentrun_publication::journal::StepJournal;
use agentrun_publication::runner::{Publisher, StepLanes};
use agentrun_publication::store::PublicationStore;
use agentrun_publication::target::{NoOrigin, OriginTarget};
use agentrun_remote_reads::{
    CompleteDirectory, Engine, MissingReport, Naming, OriginSource, RemoteSource,
};
use snafu::ResultExt;
use tokio::runtime::Handle;

use crate::backing::{BackingDriver, Backings, BackingsSettings, LIVENESS_INTERVAL, NoDriver};
use crate::channel::PeerCheck;
use crate::channel::server::ChannelSettings;
use crate::copies::{CellCalls, CellCopies};
use crate::documents::DocumentFetches;
use crate::driver::{DeviceDriver, DevicePlane, Paging};
use crate::durable::{DurableOrigin, PublishPermits};
use crate::error::{IoSnafu, LayerSnafu, OriginSnafu, Result};
use crate::fill::{FillSettings, FillSources, Fills, StoreDirs};
use crate::held_dirs::HeldDirs;
use crate::indexes::ChainIndexes;
use crate::missing::MissingCopies;
use crate::peer::{
    Authorization, ClientSettings, LocalHeld, MemberView, OPEN_FOR, PeerClient, PeerImports,
    PeerServer, ProviderAdmission, RangeIdentity,
};
use crate::process::{DiscoveryRecords, PeerProvider, ProcessParts};
use crate::publication::PublicationSteps;
use crate::service::ServiceParts;
use crate::settings::ProcessSettings;

/// The publication store's directory under the artifact root.
pub const PUBLISHED_DIR: &str = "published";

/// The named-peer imports' directory beside the first hydration directory.
pub const IMPORTS_DIR: &str = "peer-imports";

/// What the composition needs beside the process's settings.
#[derive(Clone, Debug)]
pub struct Composition {
    /// This process.
    pub pid: i32,
    pub start_time: u64,
    /// The hydration store's directories, resolved.
    pub hydration_dirs: Vec<PathBuf>,
    /// The directories that hold the objects of the templates that the node file declares.
    pub template_dirs: Vec<PathBuf>,
    /// The artifact root (`artifact_storage.root`), which holds the publication store.
    pub artifact_root: PathBuf,
    /// The sparse chunk cache's directory, which every broker and fill of the process reads and
    /// fills.
    pub sparse_cache_dir: PathBuf,
    /// The node's durable origin, where the node file names one.
    pub origin: Option<OriginConfig>,
    /// The node incarnation the peer endpoint states (`<node>/<instance>`).
    pub node_instance: String,
    /// The producer every publication's root names.
    pub producer: String,
    /// Who may connect to the channel.
    pub channel: PeerCheck,
    /// The node-to-cell calls of a managed node; none on a standalone node, whose publications
    /// find no present copy.
    pub cell: Option<Arc<dyn CellCalls>>,
    /// The device reads' runtime, where a memory device's reads that must fetch run; none
    /// leaves them on the runtime that composes the process.
    pub device_reads: Option<Handle>,
    /// The background runtime, where the startup floor follows the origin and the publications
    /// run that no stopped guest waits for; none leaves both on the runtime that starts the
    /// process.
    pub background: Option<Handle>,
    /// The guests that an earlier process paged, taken while this one still reached their VMMs.
    pub left_guests: Arc<agentrun_pager::LeftGuests>,
}

/// Loads the range identity at `path`, or mints it where no file exists: 32 random bytes, mode
/// 0600, written whole beside its name and then given it without replacing, so two processes that
/// race to mint it both load the one that won, and neither reads a part of it.
pub fn load_or_mint_identity(path: &Path) -> Result<RangeIdentity> {
    if std::fs::symlink_metadata(path).is_err() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).context(IoSnafu {
                what: "create the range identity's directory",
                path: dir,
            })?;
        }
        let mut secret = [0u8; 32];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut random| random.read_exact(&mut secret))
            .context(IoSnafu {
                what: "read random bytes for",
                path,
            })?;
        match place_secret(path, &secret) {
            Ok(()) => {}
            // Another process minted it first: its file is the identity.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(error).context(IoSnafu {
                    what: "create the range identity",
                    path,
                });
            }
        }
    }
    RangeIdentity::load(path)
}

/// Gives `path` the file of `secret`; one that stands there stays.
fn place_secret(path: &Path, secret: &[u8]) -> std::io::Result<()> {
    let mut staged = path.as_os_str().to_owned();
    staged.push(format!(".{}.tmp", std::process::id()));
    let staged = PathBuf::from(staged);
    // A process of this ID that ended here left it.
    let _ = std::fs::remove_file(&staged);
    let placed = (OpenOptions::new().write(true).create_new(true))
        .mode(0o600)
        .open(&staged)
        .and_then(|mut file| {
            file.write_all(secret)?;
            // Once in a node's life: a name whose bytes a power cut took would refuse every start.
            #[allow(clippy::disallowed_methods)]
            file.sync_all()?;
            std::fs::hard_link(&staged, path)
        });
    let _ = std::fs::remove_file(&staged);
    placed
}

/// Opens the durable origin `config` names, a body that stays silent for `body_stall_percent` of
/// its request's timeout given up (`remote_read.body_stall_percent`).
pub fn open_origin(config: &OriginConfig, body_stall_percent: u32) -> Result<Origin> {
    let settings = agentrun_origin::ClientSettings {
        body_stall_percent,
        ..agentrun_origin::ClientSettings::default()
    };
    let client = match OriginClient::new(settings.clone()) {
        Err(error @ agentrun_origin::OriginError::TlsRoots { .. }) => {
            tracing::error!(%error, "the host's trusted roots are not read: an https origin is refused at its handshake");
            OriginClient::plain(settings)
        }
        opened => opened,
    };
    Origin::late(config, &client.context(OriginSnafu)?).context(OriginSnafu)
}

/// The composed process: its parts, and what the composition decided.
#[derive(Debug)]
pub struct Composed {
    pub parts: ProcessParts,
    /// The peer endpoint's ID; none where the range identity cannot be read, so that the process
    /// reads from no peer and serves none.
    pub endpoint: Option<String>,
    /// Whether backings are served by a device plane.
    pub serves_devices: bool,
}

/// What the provider serves, its files closed every [`OPEN_FOR`] for as long as it serves.
fn serving(held: LocalHeld, runtime: &Handle) -> Arc<LocalHeld> {
    let held = Arc::new(held);
    let serves = Arc::downgrade(&held);
    runtime.spawn(async move {
        let mut tick = tokio::time::interval(OPEN_FOR);
        loop {
            tick.tick().await;
            let Some(held) = serves.upgrade() else {
                return;
            };
            let _ = tokio::task::spawn_blocking(move || held.close_files()).await;
        }
    });
    held
}

/// Composes the remote process over `plane` (none: every backing open is refused as
/// unsupported). What the process offers and does not need for a guest's device (the peer endpoint,
/// the range identity, the origin, the publication store) keeps it from no start: what does not
/// open is named in the log, and refused or tried again by itself.
pub async fn compose<P: DevicePlane + 'static>(
    settings: &ProcessSettings,
    composition: Composition,
    plane: Option<P>,
) -> Result<Composed> {
    let runtime = Handle::current();
    let engine = Engine::new(settings.engine);
    let hydration = StoreDirs::new(
        composition.hydration_dirs.clone(),
        settings.refuse_above_percent,
    );
    let hydration = Arc::new(hydration.preferring_below(settings.evict_above_percent));
    let origin = composition
        .origin
        .as_ref()
        .map(|config| open_origin(config, settings.body_stall_percent))
        .transpose()?;
    // The cell of a managed node learns which copies its origin does not hold.
    let report = origin
        .as_ref()
        .zip(composition.cell.clone())
        .map(|(origin, cell)| {
            let report = MissingCopies::new(cell, origin.id(), runtime.clone());
            Arc::new(report) as Arc<dyn MissingReport>
        });
    let sources: Vec<Arc<dyn RemoteSource>> = origin
        .iter()
        .map(|origin| {
            let source = OriginSource::new(origin.clone()).reporting(report.clone());
            Arc::new(source) as Arc<dyn RemoteSource>
        })
        .collect();
    // The startup floor follows the first-byte times of an origin that keeps them, where the
    // node file says so, on the background runtime.
    let floor = sources
        .iter()
        .find(|source| source.first_byte_times().is_some())
        .filter(|_| settings.floor_follows)
        .map(|origin| {
            let follow =
                crate::floor::FloorFollow::of(Arc::clone(origin), engine.scheduler().clone());
            match &composition.background {
                Some(background) => follow.on(background.clone()),
                None => follow,
            }
        });
    let published = composition.artifact_root.join(PUBLISHED_DIR);
    let store = PublicationStore::at(&published);
    let imports_root = composition
        .hydration_dirs
        .first()
        .and_then(|dir| dir.parent())
        .map_or_else(
            || settings.unit.system_dir.join(IMPORTS_DIR),
            |dir| dir.join(IMPORTS_DIR),
        );
    let held = HeldDirs::new(&composition.hydration_dirs, store.root(), &imports_root)
        .with_templates(&composition.template_dirs);
    let cache = agentrun_remote_reads::SparseCache::new(&composition.sparse_cache_dir);
    let cache: Option<Arc<dyn agentrun_remote_reads::ChunkStore>> = Some(Arc::new(cache));
    let fill_sources = FillSources {
        engine: Arc::clone(&engine),
        cache: cache.clone(),
        sources,
        peers: None,
        complete: (held.objects.iter())
            .map(|dir| Arc::new(CompleteDirectory::new(dir, Naming::Name)))
            .collect(),
        indexes: ChainIndexes::of(settings.bounds.chain_index_bytes()),
    };
    let fills = Fills::new(
        Arc::clone(&hydration),
        Some(Arc::new(StoreDirs::new(
            vec![store.objects()],
            settings.refuse_above_percent,
        ))),
        fill_sources.clone(),
        FillSettings {
            verify_digest: settings.verify_digest,
            reads: settings.driver.reads,
        },
        runtime.clone(),
    );
    let durable = origin.as_ref().map(|origin| {
        let durable = DurableOrigin::new(
            origin.clone(),
            engine.scheduler().clone(),
            DocumentFetches::default(),
            Arc::clone(&fills),
        );
        Arc::new(durable.reporting(report.clone()))
    });
    let journal = StepJournal::at(&settings.unit.system_dir);
    // Each step makes them again where they are missing.
    if let Err(error) = store.make_dirs().and_then(|()| journal.make_dir()) {
        tracing::error!(%error, "the publication store does not open yet: steps are refused, retryable");
    }
    let encode_threads = usize::try_from(settings.bounds.encode_threads).unwrap_or(1);
    let lanes = StepLanes {
        background: composition.background.clone(),
        frames: Some(FramePool::new(encode_threads).context(LayerSnafu)?),
    };
    let copies = (composition.cell.clone()).map_or_else(CellCopies::none, CellCopies::over);
    let producer = &composition.producer;
    let publications: Arc<dyn PublicationSteps> = match &origin {
        Some(origin) => {
            let permits = Arc::new(PublishPermits::new(engine.scheduler().clone()));
            let target = Arc::new(OriginTarget::with_permits(origin.clone(), permits));
            let store = store.clone();
            Arc::new(Publisher::new(
                store, journal, target, copies, producer, lanes,
            ))
        }
        // The node hands guests over to its peers all the same.
        None => {
            let (store, target) = (store.clone(), Arc::new(NoOrigin));
            Arc::new(Publisher::new(
                store, journal, target, copies, producer, lanes,
            ))
        }
    };

    let identity = match load_or_mint_identity(&settings.range_identity) {
        Ok(identity) => Some(identity),
        Err(error) => {
            let error = crate::error::chain_text(&error);
            tracing::error!(
                error,
                "the range identity is not read: no peer is read and none served"
            );
            None
        }
    };
    let endpoint = identity.as_ref().map(|identity| identity.endpoint_id());
    let client = identity.clone().map(|identity| {
        PeerClient::new(
            identity,
            composition.node_instance.clone(),
            ClientSettings {
                concurrency_limit: settings.admission.concurrency_limit,
                ..ClientSettings::default()
            },
        )
    });
    let peer_client = client.clone();
    // A fill reads the holders discovery names, as a backing does, and so do the reads of roots
    // and chain documents.
    if let Some(client) = &client {
        fills.set_peers(Arc::clone(client));
        if let Some(durable) = &durable {
            durable.set_peers(crate::durable::DocumentPeers::new(
                Arc::clone(&engine),
                Arc::clone(client),
            ));
        }
    }
    let imports = client.map(|client| {
        PeerImports::new(
            client,
            imports_root,
            held.objects.clone(),
            Some(Arc::clone(fills.hydration())),
            engine.scheduler().clone(),
        )
    });
    let served_as = identity.filter(|_| settings.provider_enabled);
    let (provider, members, admission) = if let Some(identity) = served_as {
        let members = MemberView::new();
        let authorization = if settings.allowed_endpoints.is_empty() {
            Authorization::Membership(Arc::clone(&members))
        } else {
            Authorization::AllowList(Arc::new(
                settings
                    .allowed_endpoints
                    .iter()
                    .cloned()
                    .collect::<HashSet<_>>(),
            ))
        };
        let admission = ProviderAdmission::new(settings.admission);
        let server = PeerServer::new(
            identity,
            composition.node_instance.clone(),
            authorization,
            admission.clone(),
            serving(LocalHeld::new(held.clone()), &runtime),
            settings.provider,
        )?;
        let provider = PeerProvider {
            server,
            bind: settings.provider_bind,
            record: (settings.unit.run_dir).join(crate::records::peer::PEER_ENDPOINT_RECORD),
        };
        (Some(provider), Some(members), Some(admission))
    } else {
        (None, None, None)
    };

    let serves_devices = plane.is_some();
    let stock = plane.as_ref().and_then(DevicePlane::stock);
    // A process that serves no device keeps no decoded block, and neither does one whose
    // `remote.decoded_cache_mib` is 0.
    let decoded = serves_devices
        .then(|| crate::decoded::DecodedCache::of_mib(settings.bounds.decoded_cache_mib))
        .flatten();
    let driver: Arc<dyn BackingDriver> = match plane {
        Some(plane) => Arc::new(
            DeviceDriver::new(
                plane,
                &settings.unit.run_dir,
                fill_sources,
                held.objects.clone(),
                settings.driver,
                runtime.clone(),
                composition.device_reads.clone().unwrap_or(runtime),
            )
            .with_peers(peer_client)
            .with_left(composition.left_guests)
            .with_decoded_option(
                decoded
                    .clone()
                    .map(|cache| cache as Arc<dyn agentrun_layer_codec::DecodedBlocks>),
            ),
        ),
        // A guest's memory still comes from here where the node lets its faults be answered.
        None => match settings.driver.pager {
            Some(terms) => Arc::new(
                Paging::new(
                    terms,
                    fill_sources,
                    &held.objects,
                    settings.driver.reads,
                    runtime,
                    peer_client,
                )
                .with_left(composition.left_guests),
            ),
            None => Arc::new(NoDriver),
        },
    };
    let backings = Backings::new(
        driver,
        BackingsSettings {
            system_dir: settings.unit.system_dir.clone(),
            pid: composition.pid,
            start_time: composition.start_time,
            read_admission: None,
            liveness_interval: LIVENESS_INTERVAL,
        },
    );
    let parts = ProcessParts {
        service: ServiceParts {
            pid: composition.pid,
            start_time: composition.start_time,
            backings,
            engine: Some(engine),
            fills: Some(fills),
            publications: Some(publications),
            origin: durable,
            imports,
            stock,
            chunks: cache,
        },
        channel: ChannelSettings::new(composition.channel),
        provider,
        members,
        admission,
        discovery: Some(DiscoveryRecords::under(&settings.unit.run_dir)),
        held,
        measured: vec![hydration],
        measure_every: settings.measure_every.max(Duration::from_millis(100)),
        decoded,
        floor,
    };
    Ok(Composed {
        parts,
        endpoint,
        serves_devices,
    })
}

/// The durable origin the node file names, as the origin client takes it.
pub fn origin_config(origin: &agentrun_node_config::Origin) -> OriginConfig {
    use agentrun_node_config as config;
    match origin {
        config::Origin::Filesystem { id, root } => {
            OriginConfig::Filesystem(agentrun_origin::FilesystemConfig {
                id: id.clone(),
                root: root.clone(),
            })
        }
        config::Origin::S3(s3) => OriginConfig::S3(Box::new(agentrun_origin::S3Config {
            id: s3.id.clone(),
            endpoint: s3.endpoint.clone(),
            region: s3.region.clone(),
            bucket: s3.bucket.clone(),
            prefix: s3.prefix.clone(),
            addressing: match s3.addressing {
                config::Addressing::Path => agentrun_origin::Addressing::Path,
                config::Addressing::VirtualHost => agentrun_origin::Addressing::VirtualHost,
            },
            credentials: match &s3.credentials {
                config::Credentials::Static {
                    access_key_id,
                    secret_access_key,
                } => agentrun_origin::CredentialsConfig::Static {
                    access_key_id: access_key_id.clone(),
                    secret_access_key: secret_access_key.clone(),
                },
                config::Credentials::Environment {} => {
                    agentrun_origin::CredentialsConfig::Environment {}
                }
                config::Credentials::File { path } => {
                    agentrun_origin::CredentialsConfig::File { path: path.clone() }
                }
                config::Credentials::Process { command } => {
                    agentrun_origin::CredentialsConfig::Process {
                        command: command.clone(),
                    }
                }
            },
            conditional_create: s3.conditional_create.as_ref().map(|conditional| {
                agentrun_origin::ConditionalCreate {
                    header: conditional.header.clone(),
                    value: conditional.value.clone(),
                    on_multipart: conditional.on_multipart,
                }
            }),
            part_bytes: s3.part_bytes,
            max_concurrent_parts: usize::try_from(s3.max_concurrent_parts).unwrap_or(usize::MAX),
            request_timeout_secs: s3.request_timeout_secs,
        })),
    }
}

/// The plane of a process that runs none: no value exists, so `compose::<NoPlane>(.., None)`
/// composes a process that refuses every backing open as unsupported.
#[derive(Debug)]
pub enum NoPlane {}

impl DevicePlane for NoPlane {
    fn bring_up(
        &self,
        _shape: agentrun_ublk::DeviceShape,
        _size: u64,
        _backing: Box<dyn agentrun_ublk::BlockBacking>,
    ) -> std::result::Result<Box<dyn crate::driver::PlaneDevice>, Box<crate::driver::Unserved>>
    {
        match *self {}
    }

    fn stands(&self, _record: &crate::records::backing::DeviceRecord) -> crate::driver::Stands {
        match *self {}
    }

    fn settled(&self, _record: &crate::records::backing::DeviceRecord) -> Result<()> {
        match *self {}
    }

    fn reopened(&self) {
        match *self {}
    }

    fn recovery(&self) -> agentrun_node_channel::remote::v1::DeviceRecovery {
        match *self {}
    }
}

#[cfg(test)]
#[path = "compose.test.rs"]
mod tests;
