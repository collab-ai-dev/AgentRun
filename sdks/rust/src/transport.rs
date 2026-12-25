//! The HTTP transport: one pooled HTTP/1.1 client over TCP or rustls (ring), and dialing of a
//! fresh connection for a data-plane upgrade.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http::Uri;
use http_body_util::Full;
use hyper_rustls::{ConfigBuilderExt, HttpsConnector, HttpsConnectorBuilder, MaybeHttpsStream};
use hyper_util::client::legacy::Client as HyperClient;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use rustls::RootCertStore;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::net::TcpStream;
use tower::Service;

use crate::error::{DialSnafu, Result, TlsSnafu};

/// The connector of every connection: TCP, and TLS for an `https` URI.
pub(crate) type Connector = HttpsConnector<HttpConnector>;

/// A connection a dial opened.
pub(crate) type Dialed = MaybeHttpsStream<TokioIo<TcpStream>>;

/// Which certificate authorities a TLS connection trusts.
#[derive(Clone, Default)]
pub(crate) enum Roots {
    /// The host's native roots.
    #[default]
    Native,
    /// Only these certificates.
    Only(Vec<CertificateDer<'static>>),
}

impl fmt::Debug for Roots {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Roots::Native => f.write_str("Native"),
            Roots::Only(certs) => write!(f, "Only({} certificates)", certs.len()),
        }
    }
}

/// The certificate that the client shows to a server that asks for one, and its key.
#[derive(Clone)]
pub(crate) struct ClientIdentity {
    chain: Vec<CertificateDer<'static>>,
    key: Arc<PrivateKeyDer<'static>>,
}

impl ClientIdentity {
    /// Parses a certificate with its chain, and its private key, each PEM text.
    pub(crate) fn parse(chain: &[u8], key: &[u8]) -> Result<Self> {
        let key = PrivateKeyDer::from_pem_slice(key).map_err(|error| {
            TlsSnafu {
                reason: format!("a PEM private key does not parse: {error}"),
            }
            .build()
        })?;
        Ok(ClientIdentity {
            chain: parse_pem(chain)?,
            key: Arc::new(key),
        })
    }
}

impl fmt::Debug for ClientIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ClientIdentity({} certificates)", self.chain.len())
    }
}

/// Parses every certificate of a PEM bundle.
pub(crate) fn parse_pem(pem: &[u8]) -> Result<Vec<CertificateDer<'static>>> {
    let mut certs = Vec::new();
    for cert in CertificateDer::pem_slice_iter(pem) {
        match cert {
            Ok(cert) => certs.push(cert),
            Err(error) => {
                return TlsSnafu {
                    reason: format!("a PEM certificate does not parse: {error}"),
                }
                .fail();
            }
        }
    }
    if certs.is_empty() {
        return TlsSnafu {
            reason: "the PEM bundle holds no certificate".to_string(),
        }
        .fail();
    }
    Ok(certs)
}

fn tls_config(roots: &Roots, identity: Option<&ClientIdentity>) -> Result<rustls::ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| {
            TlsSnafu {
                reason: error.to_string(),
            }
            .build()
        })?;
    let builder = match roots {
        Roots::Native => match builder.clone().with_native_roots() {
            Ok(builder) => builder,
            // A host without a root store still reaches `http` endpoints; an `https` one then
            // fails its certificate check, which names the cause.
            Err(_) => builder.with_root_certificates(RootCertStore::empty()),
        },
        Roots::Only(certs) => {
            let mut store = RootCertStore::empty();
            for cert in certs {
                store.add(cert.clone()).map_err(|error| {
                    TlsSnafu {
                        reason: format!("a root certificate is not usable: {error}"),
                    }
                    .build()
                })?;
            }
            builder.with_root_certificates(store)
        }
    };
    match identity {
        Some(identity) => builder
            .with_client_auth_cert(identity.chain.clone(), identity.key.clone_key())
            .map_err(|error| {
                TlsSnafu {
                    reason: format!("the client's certificate is not usable: {error}"),
                }
                .build()
            }),
        None => Ok(builder.with_no_client_auth()),
    }
}

/// The pooled client and the connector it dials with.
#[derive(Clone)]
pub(crate) struct Transport {
    pub(crate) client: HyperClient<Connector, Full<Bytes>>,
    connector: Connector,
}

impl fmt::Debug for Transport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Transport")
    }
}

impl Transport {
    /// A transport trusting `roots` and showing `identity` where a server asks for one, bounding
    /// each connect by `connect_timeout`.
    pub(crate) fn new(
        roots: &Roots,
        identity: Option<&ClientIdentity>,
        connect_timeout: Duration,
    ) -> Result<Self> {
        let mut http = HttpConnector::new();
        http.enforce_http(false);
        http.set_nodelay(true);
        http.set_connect_timeout(Some(connect_timeout));
        http.set_keepalive(Some(Duration::from_secs(30)));
        let connector = HttpsConnectorBuilder::new()
            .with_tls_config(tls_config(roots, identity)?)
            .https_or_http()
            .enable_http1()
            .wrap_connector(http);
        let client = HyperClient::builder(TokioExecutor::new())
            .pool_idle_timeout(Duration::from_secs(30))
            .pool_timer(TokioTimer::new())
            .build(connector.clone());
        Ok(Transport { client, connector })
    }

    /// A fresh connection to `uri`'s host, for a request that takes the connection over.
    pub(crate) async fn dial(&self, uri: &Uri) -> Result<Dialed> {
        let mut connector = self.connector.clone();
        let endpoint = || {
            uri.authority()
                .map_or_else(String::new, |authority| authority.to_string())
        };
        std::future::poll_fn(|cx| connector.poll_ready(cx))
            .await
            .map_err(|error| {
                DialSnafu {
                    endpoint: endpoint(),
                    reason: error.to_string(),
                }
                .build()
            })?;
        connector.call(uri.clone()).await.map_err(|error| {
            DialSnafu {
                endpoint: endpoint(),
                reason: error.to_string(),
            }
            .build()
        })
    }
}

#[cfg(test)]
#[path = "transport.test.rs"]
mod tests;
