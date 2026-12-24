//! A process's transport identity: its certificate, its key, and the CA its peers chain to.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use agentrun_secret_file::{FileMarks, read_public_file};
use arc_swap::ArcSwap;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{NoServerSessionStorage, ProducesTickets, WebPkiClientVerifier};
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use snafu::{OptionExt, ResultExt, ensure};

use crate::error::{
    CaCertificateSnafu, ConfigSnafu, Error, FileSnafu, NoCertificateSnafu, NotInDateSnafu,
    NotReloadableSnafu, PemSnafu, VerifierSnafu,
};
use crate::renew;
use crate::validity::Validity;

/// The ALPN protocols a listener offers, in order.
pub const SERVER_ALPN: [&[u8]; 2] = [b"h2", b"http/1.1"];

/// The ALPN protocol a pooled connector asks for.
pub const CLIENT_ALPN: &[u8] = b"h2";

/// The files of a transport identity (`tls` in each configuration).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityFiles {
    /// The certificate chain, PEM, leaf first.
    pub certificate: PathBuf,
    /// The private key, PEM: a secret file.
    pub key: PathBuf,
    /// The CA certificates the peers' certificates chain to, PEM.
    pub ca: PathBuf,
}

/// Whether a listener requires its peers' certificates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PeerCertificates {
    /// A peer without a certificate that chains to the CA is refused: the node control API, the
    /// fact and placement listener, the control store.
    Required,
    /// A certificate is checked where a peer presents one; a peer without one (a tenant) is
    /// served: a node's data plane, the API servers.
    WherePresented,
}

/// The configurations an identity serves and dials with.
struct Configs {
    server_required: Arc<ServerConfig>,
    server_where_presented: Arc<ServerConfig>,
    client: Arc<ClientConfig>,
    /// The leaf certificate, to compare what a peer saw.
    leaf: CertificateDer<'static>,
    roots: usize,
    /// The keys of the session tickets. A resumed session shows no certificate again, so tickets
    /// live as long as the CA that their holders' certificates chained to, and no longer.
    ticketer: Arc<dyn ProducesTickets>,
    /// Which installation of this identity this is, from 0.
    installs: u64,
    /// The bytes of the certificate and the CA file, to tell a new one.
    certificate: Vec<u8>,
    ca: Vec<u8>,
}

/// An identity that the process may have dropped.
#[derive(Clone, Debug)]
pub(crate) struct WeakIdentity {
    configs: Weak<ArcSwap<Configs>>,
    files: Option<IdentityFiles>,
}

impl WeakIdentity {
    /// The identity, if a listener or a connector still holds it.
    pub(crate) fn upgrade(&self) -> Option<HopIdentity> {
        Some(HopIdentity {
            configs: self.configs.upgrade()?,
            files: self.files.clone(),
        })
    }
}

/// What a reload found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reloaded {
    /// The certificate and the CA in use: nothing was installed.
    Same,
    /// Another certificate or CA, which the next handshakes take.
    New,
}

/// One process's transport identity. Every listener and connector of the process shares it, and
/// a reload ([`HopIdentity::reload`]) installs new configurations whole: new handshakes take
/// them, and connections already made keep theirs.
///
/// Every connection is TLS 1.3 with ring as the only provider. A listener offers ALPN `h2` then
/// `http/1.1` and issues stateless session tickets, keeping no session state; a connector asks
/// for `h2` and resumes sessions from tickets. The key never leaves the configurations, and no
/// output of this type prints it.
#[derive(Clone)]
pub struct HopIdentity {
    configs: Arc<ArcSwap<Configs>>,
    files: Option<IdentityFiles>,
}

impl HopIdentity {
    /// Loads the identity from its files. The key is read under the secret-file rules.
    pub fn load(files: &IdentityFiles) -> Result<Self, Error> {
        let configs = load_configs(files, None)?;
        let identity = Self {
            configs: Arc::new(ArcSwap::from_pointee(configs)),
            files: Some(files.clone()),
        };
        renew::enroll(identity.downgrade());
        Ok(identity)
    }

    pub(crate) fn downgrade(&self) -> WeakIdentity {
        WeakIdentity {
            configs: Arc::downgrade(&self.configs),
            files: self.files.clone(),
        }
    }

    /// The identity of PEM text: a certificate chain, its key and the CA certificates. It has no
    /// files, so it does not reload.
    pub fn from_pem(certificate: &[u8], key: &[u8], ca: &[u8]) -> Result<Self, Error> {
        let configs = build(
            Material { certificate, ca },
            parse_chain(certificate, "the certificate")?,
            parse_key(key, "the key")?,
            parse_roots(ca, "the CA")?,
            new_ticketer()?,
        )?;
        Ok(Self {
            configs: Arc::new(ArcSwap::from_pointee(configs)),
            files: None,
        })
    }

    /// Reads the identity's files again and installs the new configurations whole. Refused, and
    /// the old configurations kept, when any file does not load, when the key is not the
    /// certificate's (one of the two is not written yet), or when the certificate is not valid now.
    pub fn reload(&self) -> Result<Reloaded, Error> {
        let files = self.files.as_ref().context(NotReloadableSnafu)?;
        let held = self.configs.load();
        let mut next = load_configs(files, Some(&held))?;
        next.installs = held.installs + 1;
        if next.certificate == held.certificate && next.ca == held.ca {
            return Ok(Reloaded::Same);
        }
        let now = now_secs();
        if let Some(times) = Validity::of(&next.leaf)
            && !times.includes(now)
        {
            return NotInDateSnafu {
                path: &files.certificate,
                not_before: times.not_before,
                not_after: times.not_after,
                now,
            }
            .fail();
        }
        self.configs.store(Arc::new(next));
        Ok(Reloaded::New)
    }

    /// How often another certificate or CA was installed. An open connection keeps the one it began
    /// with; a holder of a pool learns here that it is an old one.
    pub fn installs(&self) -> u64 {
        self.configs.load().installs
    }

    /// The marks of the identity's files now; none for one of PEM text.
    pub fn marks(&self) -> FileMarks {
        let files = self.files.iter();
        FileMarks::of(files.flat_map(|files| [&files.certificate, &files.key, &files.ca]))
    }

    /// From when until when the certificate this identity presents now is valid.
    pub fn validity(&self) -> Option<Validity> {
        Validity::of(&self.configs.load().leaf)
    }

    /// The configuration a listener serves with.
    pub fn server_config(&self, peers: PeerCertificates) -> Arc<ServerConfig> {
        let configs = self.configs.load();
        match peers {
            PeerCertificates::Required => Arc::clone(&configs.server_required),
            PeerCertificates::WherePresented => Arc::clone(&configs.server_where_presented),
        }
    }

    /// The configuration a connector dials with.
    pub fn client_config(&self) -> Arc<ClientConfig> {
        Arc::clone(&self.configs.load().client)
    }

    /// The leaf certificate this identity presents now.
    pub fn certificate(&self) -> CertificateDer<'static> {
        self.configs.load().leaf.clone()
    }

    /// Whether the identity reloads from files.
    pub fn reloads(&self) -> bool {
        self.files.is_some()
    }
}

impl fmt::Debug for HopIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let configs = self.configs.load();
        f.debug_struct("HopIdentity")
            .field("files", &self.files)
            .field("certificate_bytes", &configs.leaf.len())
            .field("ca_certificates", &configs.roots)
            .finish_non_exhaustive()
    }
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn new_ticketer() -> Result<Arc<dyn ProducesTickets>, Error> {
    rustls::crypto::ring::Ticketer::new().context(ConfigSnafu {
        what: "session ticket keys",
    })
}

/// Now, in Unix seconds.
pub(crate) fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

/// Reads a secret file under the rule every process shares.
pub fn read_secret_file(path: &Path) -> Result<Vec<u8>, Error> {
    agentrun_secret_file::read_secret_file(path).context(FileSnafu)
}

/// Loads the files. With the CA of `held` its session tickets stay good; with another one they end,
/// or a client of the old CA would go on by resuming.
fn load_configs(files: &IdentityFiles, held: Option<&Configs>) -> Result<Configs, Error> {
    let certificate = read_public_file(&files.certificate).context(FileSnafu)?;
    let mut key = read_secret_file(&files.key)?;
    let ca = read_public_file(&files.ca).context(FileSnafu)?;
    let parsed_key = parse_key(&key, &files.key.display().to_string());
    key.fill(0);
    let ticketer = match held {
        Some(held) if held.ca == ca => Arc::clone(&held.ticketer),
        _ => new_ticketer()?,
    };
    build(
        Material {
            certificate: &certificate,
            ca: &ca,
        },
        parse_chain(&certificate, &files.certificate.display().to_string())?,
        parsed_key?,
        parse_roots(&ca, &files.ca.display().to_string())?,
        ticketer,
    )
}

fn parse_chain(pem: &[u8], what: &str) -> Result<Vec<CertificateDer<'static>>, Error> {
    let chain = CertificateDer::pem_slice_iter(pem)
        .collect::<Result<Vec<_>, _>>()
        .context(PemSnafu {
            what,
            kind: "certificate",
        })?;
    ensure!(!chain.is_empty(), NoCertificateSnafu { what });
    Ok(chain)
}

fn parse_key(pem: &[u8], what: &str) -> Result<PrivateKeyDer<'static>, Error> {
    PrivateKeyDer::from_pem_slice(pem).context(PemSnafu {
        what,
        kind: "private key",
    })
}

fn parse_roots(pem: &[u8], what: &str) -> Result<RootCertStore, Error> {
    let certificates = parse_chain(pem, what)?;
    let mut roots = RootCertStore::empty();
    for (index, certificate) in certificates.into_iter().enumerate() {
        roots
            .add(certificate)
            .context(CaCertificateSnafu { what, index })?;
    }
    Ok(roots)
}

/// The bytes the public part of an identity was read from.
struct Material<'a> {
    certificate: &'a [u8],
    ca: &'a [u8],
}

fn build(
    material: Material<'_>,
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
    roots: RootCertStore,
    ticketer: Arc<dyn ProducesTickets>,
) -> Result<Configs, Error> {
    let provider = provider();
    let root_count = roots.len();
    let roots = Arc::new(roots);
    let leaf = chain.first().cloned().context(NoCertificateSnafu {
        what: "the certificate chain",
    })?;

    let server = |verifier| -> Result<Arc<ServerConfig>, Error> {
        let mut config = ServerConfig::builder_with_provider(Arc::clone(&provider))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .context(ConfigSnafu {
                what: "server configuration",
            })?
            .with_client_cert_verifier(verifier)
            .with_single_cert(chain.clone(), key.clone_key())
            .context(ConfigSnafu {
                what: "server certificate",
            })?;
        config.alpn_protocols = SERVER_ALPN
            .iter()
            .map(|protocol| protocol.to_vec())
            .collect();
        config.session_storage = Arc::new(NoServerSessionStorage {});
        config.ticketer = Arc::clone(&ticketer);
        Ok(Arc::new(config))
    };
    let required =
        WebPkiClientVerifier::builder_with_provider(Arc::clone(&roots), Arc::clone(&provider))
            .build()
            .context(VerifierSnafu)?;
    let where_presented =
        WebPkiClientVerifier::builder_with_provider(Arc::clone(&roots), Arc::clone(&provider))
            .allow_unauthenticated()
            .build()
            .context(VerifierSnafu)?;
    let server_required = server(required)?;
    let server_where_presented = server(where_presented)?;

    let mut client = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .context(ConfigSnafu {
            what: "client configuration",
        })?
        .with_root_certificates(roots)
        .with_client_auth_cert(chain, key)
        .context(ConfigSnafu {
            what: "client certificate",
        })?;
    client.alpn_protocols = vec![CLIENT_ALPN.to_vec()];

    Ok(Configs {
        server_required,
        server_where_presented,
        client: Arc::new(client),
        leaf,
        roots: root_count,
        ticketer: Arc::clone(&ticketer),
        installs: 0,
        certificate: material.certificate.to_vec(),
        ca: material.ca.to_vec(),
    })
}

#[cfg(test)]
#[path = "identity.test.rs"]
mod tests;
