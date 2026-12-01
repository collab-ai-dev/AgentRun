//! The guest's TLS, terminated by the gateway: TLS 1.2 or 1.3 with ring, the listener's
//! certificate checked against its pin, the handshake signatures verified with the pinned
//! certificate's key. No certificate authority is involved: the pin is the trust.

use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};

use agentrun_desktop_protocol::CertificatePin;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    CryptoProvider, WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature,
};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::refusal::Refusal;

/// The verifier of one pin.
#[derive(Debug)]
struct PinVerifier {
    pin: CertificatePin,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if self.pin.matches(end_entity.as_ref()) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

fn provider() -> &'static Arc<CryptoProvider> {
    static PROVIDER: OnceLock<Arc<CryptoProvider>> = OnceLock::new();
    PROVIDER.get_or_init(|| Arc::new(rustls::crypto::ring::default_provider()))
}

/// The guest's RDP listener: guest loopback, as the port forwarder reaches it. A name for the
/// handshake only; an IP address sends no SNI.
const GUEST_LISTENER: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// A TLS client to one guest's RDP listener, pinned to its certificate.
#[derive(Clone)]
pub struct PinnedRdpTls {
    connector: TlsConnector,
}

impl std::fmt::Debug for PinnedRdpTls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PinnedRdpTls")
    }
}

impl PinnedRdpTls {
    /// The client of a listener whose certificate has the SHA-256 `pin`.
    pub fn new(pin: CertificatePin) -> Result<Self, Refusal> {
        let provider = Arc::clone(provider());
        let verifier = Arc::new(PinVerifier {
            pin,
            algorithms: provider.signature_verification_algorithms,
        });
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
            .map_err(|_| Refusal::Tls)?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth();
        config.enable_sni = false;
        // A desktop session is one connection; nothing resumes it.
        config.resumption = rustls::client::Resumption::disabled();
        Ok(PinnedRdpTls {
            connector: TlsConnector::from(Arc::new(config)),
        })
    }

    /// Runs the handshake over `stream`.
    pub async fn connect<S>(&self, stream: S) -> Result<TlsStream<S>, Refusal>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        self.connector
            .connect(ServerName::IpAddress(GUEST_LISTENER.into()), stream)
            .await
            .map_err(|error| classify(&error))
    }
}

/// The refusal a failed handshake stands for.
pub fn classify(error: &io::Error) -> Refusal {
    let tls = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>());
    match tls {
        Some(rustls::Error::InvalidCertificate(
            CertificateError::ApplicationVerificationFailure,
        )) => Refusal::CertificatePin,
        Some(rustls::Error::InvalidCertificate(
            CertificateError::BadSignature | CertificateError::BadEncoding,
        )) => Refusal::TlsSignature,
        Some(_) => Refusal::Tls,
        None => Refusal::Guest,
    }
}

/// A guest stream whose reads are bounded until the handshake is done: an X.224 confirm and a
/// TLS handshake of at most the handshake bound, so a guest cannot make the gateway buffer more.
#[derive(Debug)]
pub struct HandshakeBudget<S> {
    inner: S,
    remaining: Option<usize>,
}

impl<S> HandshakeBudget<S> {
    /// `inner`, of which at most `bytes` are read until [`HandshakeBudget::lift`].
    pub fn new(inner: S, bytes: usize) -> Self {
        HandshakeBudget {
            inner,
            remaining: Some(bytes),
        }
    }

    /// Ends the bound: the handshake is done.
    pub fn lift(&mut self) {
        self.remaining = None;
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for HandshakeBudget<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let Some(remaining) = this.remaining else {
            return Pin::new(&mut this.inner).poll_read(cx, buf);
        };
        if remaining == 0 {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the guest's handshake is over its bound",
            )));
        }
        let room = buf.remaining().min(remaining);
        let mut limited = ReadBuf::new(buf.initialize_unfilled_to(room));
        let poll = Pin::new(&mut this.inner).poll_read(cx, &mut limited);
        let read = limited.filled().len();
        if let Poll::Ready(Ok(())) = &poll {
            buf.advance(read);
            this.remaining = Some(remaining - read);
        }
        poll
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for HandshakeBudget<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
}

#[cfg(test)]
#[path = "tls.test.rs"]
mod tests;
