//! How the operator reaches the public API: over TLS that trusts one certificate authority, the
//! cell's own or the host's roots, and with a client that a new authority replaces.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agentrun_secret_file::read_public_file;
use arc_swap::ArcSwap;
use bytes::Bytes;
use http_body_util::Full;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioTimer};
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use rustls::{ClientConfig, RootCertStore};

use crate::error::{ConfigSnafu, Result};

/// The longest a connection takes to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// The client of one certificate authority.
pub type Client = legacy::Client<HttpsConnector<HttpConnector>, Full<Bytes>>;

/// The client in use. Every clone is the same, and a new authority replaces it in all of them.
#[derive(Clone, Debug)]
pub struct Dialer {
    client: Arc<ArcSwap<Client>>,
}

fn refused<T>(reason: String) -> Result<T> {
    ConfigSnafu { reason }.fail()
}

/// A TLS configuration that trusts the certificates of PEM text, and only those.
fn trusting(pem: &[u8], what: &str) -> Result<ClientConfig> {
    let mut roots = RootCertStore::empty();
    for certificate in CertificateDer::pem_slice_iter(pem) {
        let added = certificate
            .map_err(|e| e.to_string())
            .and_then(|der| roots.add(der).map_err(|e| e.to_string()));
        if let Err(error) = added {
            return refused(format!("a certificate of {what} is refused: {error}"));
        }
    }
    if roots.is_empty() {
        return refused(format!("{what} holds no certificate"));
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    match ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions() {
        Ok(builder) => Ok(builder.with_root_certificates(roots).with_no_client_auth()),
        Err(error) => refused(format!("the TLS configuration is refused: {error}")),
    }
}

fn client(ca_file: Option<&Path>) -> Result<Client> {
    let builder = match ca_file {
        Some(path) => {
            let what = path.display().to_string();
            let pem = read_public_file(path).or_else(|error| refused(error.to_string()))?;
            HttpsConnectorBuilder::new().with_tls_config(trusting(&pem, &what)?)
        }
        None => match HttpsConnectorBuilder::new()
            .with_provider_and_native_roots(rustls::crypto::ring::default_provider())
        {
            Ok(builder) => builder,
            Err(error) => return refused(format!("the host's trust roots do not load: {error}")),
        },
    };
    let mut http = HttpConnector::new();
    http.enforce_http(false);
    http.set_nodelay(true);
    http.set_connect_timeout(Some(CONNECT_TIMEOUT));
    let connector = builder.https_or_http().enable_http1().wrap_connector(http);
    Ok(legacy::Client::builder(TokioExecutor::new())
        .pool_timer(TokioTimer::new())
        .build(connector))
}

impl Dialer {
    /// A dialer that trusts the certificates of `ca_file` alone, or the host's roots without one.
    pub fn new(ca_file: Option<&Path>) -> Result<Self> {
        Ok(Dialer {
            client: Arc::new(ArcSwap::from_pointee(client(ca_file)?)),
        })
    }

    /// The client in use.
    pub(crate) fn client(&self) -> Arc<Client> {
        self.client.load_full()
    }

    /// Takes the client of `next`, in every clone. Calls on their way end over the old one, whose
    /// kept connections go with it.
    pub fn replace(&self, next: &Dialer) {
        self.client.store(next.client());
    }
}
