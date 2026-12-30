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
use agentrun_publication::target::OriginTarget;
use agentrun_remote_reads::{Engine, MissingReport, OriginSource, RemoteSource};
use snafu::ResultExt;
use tokio::net::TcpListener;
use tokio::runtime::Handle;

use crate::backing::{BackingDriver, Backings, BackingsSettings, LIVENESS_INTERVAL, NoDriver};
use crate::channel::PeerCheck;
use crate::channel::server::ChannelSettings;
use crate::copies::{CellCalls, CellCopies};
use crate::documents::DocumentFetches;
use crate::driver::{DeviceDriver, DevicePlane};
use crate::durable::{DurableOrigin, PublishPermits};
use crate::error::{IoSnafu, LayerSnafu, OriginSnafu, PublicationSnafu, Result};
use crate::fill::{FillSettings, FillSources, Fills, StoreDirs};
use crate::missing::MissingCopies;
use crate::peer::{
    Authorization, ClientSettings, LocalHeld, MemberView, PeerClient, PeerImports, PeerServer,
    ProviderAdmission, RangeIdentity,
};
use crate::process::{DiscoveryRecords, ProcessParts};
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
}

/// Where the peer provider reads what this node holds: objects in the hydration store and the
/// publication store; canonical documents (chain documents are content-named objects) in the
/// publication store, then the hydration store; publication roots where the publication store
/// keeps them.
pub fn held_dirs(
    hydration_dirs: &[PathBuf],
    store: &PublicationStore,
) -> (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
    let mut objects = hydration_dirs.to_vec();
    objects.push(store.objects());
    let mut documents = vec![store.objects()];
    documents.extend(hydration_dirs.iter().cloned());
    (objects, documents, vec![store.roots()])
}

/// Where the node installs the objects of a closure imported from a peer, beside the imports
/// root: `<data>/published/objects`.
pub const INSTALLED_OBJECTS: [&str; 2] = ["published", "objects"];

/// The directories a peer import links complete objects from before it fetches any: the
/// hydration store, the publication store and where the node installs what it imported, so a
/// hold sent again for a closure the node holds fetches nothing.
pub fn import_object_dirs(
    hydration_dirs: &[PathBuf],
    store_objects: &Path,
    imports_root: &Path,
) -> Vec<PathBuf> {
    let mut dirs = hydration_dirs.to_vec();
    dirs.push(store_objects.to_path_buf());
    if let Some(data) = imports_root.parent() {
        let installed = INSTALLED_OBJECTS
            .iter()
            .fold(data.to_path_buf(), |dir, part| dir.join(part));
        if !dirs.contains(&installed) {
            dirs.push(installed);
        }
    }
    dirs
}

/// Loads the range identity at `path`, or mints it where no file exists: 32 random bytes, mode
/// 0600, created without replacing, so two processes that race to mint it both load the one
/// that won.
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
        let created = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path);
        match created {
            Ok(mut file) => file.write_all(&secret).context(IoSnafu {
                what: "write the range identity",
                path,
            })?,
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

/// Opens the durable origin `config` names, a body that stays silent for `body_stall_percent` of
/// its request's timeout given up (`remote_read.body_stall_percent`).
pub fn open_origin(config: &OriginConfig, body_stall_percent: u32) -> Result<Origin> {
    let client = OriginClient::new(agentrun_origin::ClientSettings {
        body_stall_percent,
        ..agentrun_origin::ClientSettings::default()
    })
    .context(OriginSnafu)?;
    Origin::open(config, &client).context(OriginSnafu)
}

/// The sparse chunk cache at `dir`. One that cannot be opened is none: every read still
/// answers, from its other classes, and the node says so.
fn open_sparse_cache(dir: &Path) -> Option<Arc<dyn agentrun_remote_reads::ChunkStore>> {
    match agentrun_remote_reads::SparseCache::new(dir) {
        Ok(cache) => Some(Arc::new(cache)),
        Err(error) => {
            tracing::warn!(
                dir = %dir.display(),
                %error,
                "the sparse chunk cache is not open: every read that misses fetches"
            );
            None
        }
    }
}

/// The composed process: its parts, and what the composition decided.
#[derive(Debug)]
pub struct Composed {
    pub parts: ProcessParts,
    /// The peer endpoint's ID.
    pub endpoint: String,
    /// Whether backings are served by a device plane.
    pub serves_devices: bool,
}

/// Composes the remote process over `plane` (none: every backing open is refused as
/// unsupported). Binds the provider's listener where the node serves its peers.
pub async fn compose<P: DevicePlane + 'static>(
    settings: &ProcessSettings,
    composition: Composition,
    plane: Option<P>,
) -> Result<Composed> {
    let runtime = Handle::current();
    let engine = Engine::new(settings.engine);
    let hydration = Arc::new(StoreDirs::new(
        composition.hydration_dirs.clone(),
        settings.refuse_above_percent,
    ));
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
    let store = PublicationStore::open(&published).context(PublicationSnafu)?;
    let fill_sources = FillSources {
        engine: Arc::clone(&engine),
        cache: open_sparse_cache(&composition.sparse_cache_dir),
        sources,
        peers: None,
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
    let publications: Option<Arc<dyn PublicationSteps>> = match &origin {
        Some(origin) => {
            let journal = StepJournal::open(&settings.unit.system_dir).context(PublicationSnafu)?;
            let encode_threads = usize::try_from(settings.bounds.encode_threads).unwrap_or(1);
            let target = OriginTarget::with_permits(
                origin.clone(),
                Arc::new(PublishPermits::new(engine.scheduler().clone())),
            );
            Some(Arc::new(Publisher::new(
                store.clone(),
                journal,
                Arc::new(target),
                composition
                    .cell
                    .clone()
                    .map_or_else(CellCopies::none, CellCopies::over),
                &composition.producer,
                StepLanes {
                    background: composition.background.clone(),
                    frames: Some(FramePool::new(encode_threads).context(LayerSnafu)?),
                },
            )))
        }
        None => None,
    };

    let identity = load_or_mint_identity(&settings.range_identity)?;
    let endpoint = identity.endpoint_id();
    let client = PeerClient::new(
        identity.clone(),
        composition.node_instance.clone(),
        ClientSettings {
            concurrency_limit: settings.admission.concurrency_limit,
            ..ClientSettings::default()
        },
    );
    let imports_root = composition
        .hydration_dirs
        .first()
        .and_then(|dir| dir.parent())
        .map_or_else(
            || settings.unit.system_dir.join(IMPORTS_DIR),
            |dir| dir.join(IMPORTS_DIR),
        );
    let peer_client = Arc::clone(&client);
    // A fill reads the holders discovery names, as a backing does, and so do the reads of roots
    // and chain documents.
    fills.set_peers(Arc::clone(&client));
    if let Some(durable) = &durable {
        durable.set_peers(crate::durable::DocumentPeers::new(
            Arc::clone(&engine),
            Arc::clone(&client),
        ));
    }
    let object_dirs =
        import_object_dirs(&composition.hydration_dirs, &store.objects(), &imports_root);
    // A backing reads whole the objects a peer import installed for the node, as an import does.
    let complete = object_dirs.clone();
    let complete_dirs = object_dirs.clone();
    let imports = PeerImports::new(
        client,
        imports_root,
        object_dirs,
        engine.scheduler().clone(),
    );
    let (objects, documents, roots) = held_dirs(&composition.hydration_dirs, &store);
    let (provider, members, admission) = if settings.provider_enabled {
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
            Arc::new(LocalHeld::new(objects, documents.clone(), roots.clone())),
            settings.provider,
        )?;
        let listener = TcpListener::bind(settings.provider_bind)
            .await
            .context(IoSnafu {
                what: "bind the peer endpoint at",
                path: PathBuf::from(settings.provider_bind.to_string()),
            })?;
        // The control process states the endpoint to its cell from this record.
        if let Ok(bound) = listener.local_addr() {
            let record = crate::records::peer::PeerEndpointRecord {
                endpoint: endpoint.clone(),
                bound,
            };
            let path = settings
                .unit
                .run_dir
                .join(crate::records::peer::PEER_ENDPOINT_RECORD);
            if let Err(error) = crate::records::store(&path, &record) {
                tracing::warn!(%error, "the peer endpoint's record was not written");
            }
        }
        (Some((server, listener)), Some(members), Some(admission))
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
                complete,
                settings.driver,
                runtime.clone(),
                composition.device_reads.clone().unwrap_or(runtime),
            )
            .with_peers(Arc::clone(&peer_client))
            .with_decoded_option(
                decoded
                    .clone()
                    .map(|cache| cache as Arc<dyn agentrun_layer_codec::DecodedBlocks>),
            ),
        ),
        None => Arc::new(NoDriver),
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
            publications,
            origin: durable,
            imports: Some(imports),
            stock,
        },
        channel: ChannelSettings::new(composition.channel),
        provider,
        members,
        admission,
        discovery: Some(DiscoveryRecords::under(&settings.unit.run_dir)),
        inventory_dirs: complete_dirs,
        inventory_documents: documents,
        inventory_roots: roots,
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
