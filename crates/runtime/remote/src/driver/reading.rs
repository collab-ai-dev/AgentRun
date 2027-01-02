//! What every backing reads its chains through, whatever presents them to a guest: the process's
//! sources under a range broker of the backing's own, and the decoded generations of the memory
//! chains that are open.

use std::path::PathBuf;
use std::sync::Arc;

use agentrun_remote_reads::{
    BrokerConfig, BrokerKind, BrokerObject, BrokerSettings, CompleteDirectory, CompleteObjects,
    Naming, RangeBroker, ReadKind, ReadTerms, RequestClass,
};
use snafu::ResultExt;
use tokio::runtime::Handle;

use super::{copies, granted, read_granted_at_once};
use crate::chains::{OpenedMemory, Wanted, open_memory_with};
use crate::error::{ReadSnafu, Result};
use crate::fill::FillSources;
use crate::generations::Generations;
use crate::peer::client::PeerClient;
use crate::records::backing::MemoryBackingSpec;

/// The read side of the process's backings.
#[derive(Clone)]
pub(crate) struct Reading {
    pub(crate) sources: FillSources,
    /// The complete stores: each backing's broker reads them beside the others.
    complete: Vec<Arc<CompleteDirectory>>,
    terms: ReadTerms,
    /// Where brokers run.
    pub(crate) runtime: Handle,
    peers: Option<Arc<PeerClient>>,
    /// The generations of the chains its memory backings serve, each decoded once.
    pub(crate) generations: Arc<Generations>,
}

impl Reading {
    /// Reads through `sources` and the complete stores `complete`, under `terms`; brokers run on
    /// `runtime`.
    pub(crate) fn new(
        sources: FillSources,
        complete: &[PathBuf],
        terms: ReadTerms,
        runtime: Handle,
    ) -> Self {
        Reading {
            sources,
            complete: (complete.iter())
                .map(|dir| Arc::new(CompleteDirectory::new(dir, Naming::Name)))
                .collect(),
            terms,
            runtime,
            peers: None,
            generations: Arc::default(),
        }
    }

    /// The same, reading the holders discovery and seeds name through `client`, after the local
    /// sources and the origins; none reads no peer.
    pub(crate) fn set_peers(&mut self, client: Option<Arc<PeerClient>>) {
        self.peers = client;
    }

    /// A broker of one backing's chain: its holders found by `source` (the manifest digest a
    /// seed names) and read for `tenant` and `artifact`.
    pub(crate) fn broker_for(
        &self,
        kind: BrokerKind,
        source: Option<&str>,
        tenant: Option<&agentrun_identity::TenantId>,
        artifact: Option<agentrun_identity::ArtifactId>,
    ) -> Result<RangeBroker> {
        let holder_source = source
            .and_then(|text| agentrun_identity::ContentDigest::parse(text).ok())
            .map(|digest| agentrun_identity::ObjectDigest::from_bytes(*digest.as_bytes()));
        let peers: Option<Arc<dyn agentrun_remote_reads::PeerSources>> =
            match (&self.peers, holder_source) {
                (Some(client), Some(digest)) => Some(Arc::new(crate::peer::client::PeerSet::new(
                    Arc::clone(client),
                    crate::peer::client::ReadContext {
                        artifact_id: artifact.map(|a| a.to_string()).unwrap_or_default(),
                        manifest_digest: *digest.as_bytes(),
                        blob: String::new(),
                        tenant: tenant.map(ToString::to_string).unwrap_or_default(),
                    },
                ))),
                _ => self.sources.peers.clone(),
            };
        let complete: Vec<Arc<dyn CompleteObjects>> = self
            .complete
            .iter()
            .map(|dir| Arc::new(dir.beside()) as Arc<dyn CompleteObjects>)
            .collect();
        RangeBroker::new(
            Arc::clone(&self.sources.engine),
            BrokerConfig {
                settings: BrokerSettings {
                    kind,
                    background_class: RequestClass::Startup,
                    holder_source,
                    tenant: tenant.copied(),
                    artifact,
                    ..BrokerSettings::under(&self.terms)
                },
                complete,
                cache: self.sources.cache.clone(),
                sources: self.sources.sources.clone(),
                peers,
            },
            self.runtime.clone(),
        )
        .context(ReadSnafu)
    }

    /// Opens the memory chain that `spec` names under its grants, for its tenant. Blocking.
    pub(crate) fn open_memory(
        &self,
        spec: &MemoryBackingSpec,
    ) -> Result<(RangeBroker, OpenedMemory<BrokerObject>)> {
        let broker = self.broker_for(
            BrokerKind::Memory,
            Some(&spec.source),
            Some(&spec.tenant_id),
            spec.artifact,
        )?;
        let copies = copies(&spec.grants);
        let opened = open_memory_with(
            &spec.manifest,
            Some(&*self.generations),
            |objects| {
                let wanted: Vec<Wanted> = objects
                    .iter()
                    .map(|object| (*object, 0, object.size as usize))
                    .collect();
                read_granted_at_once(&broker, &copies, &wanted)
            },
            // Each generation's data object is named under its grant's copy once, here: every
            // read and warm of it after (waiting reads, the playback's warms) carries the copy,
            // so bytes only the durable origin holds can be fetched.
            |object| granted(object, &copies),
            |object| broker.byte_source(object, ReadKind::Guest),
        )?;
        Ok((broker, opened))
    }
}
