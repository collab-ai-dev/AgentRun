//! `agentrun-bench-quic-transport`: a QUIC peer, and the client that a guest runs against it.
//!
//! The server sends every stream back, after a line with the address that it sees the client at. The
//! client opens streams beside each other on one connection and compares what comes back. With
//! `rebind` it then goes on from another port: the connection must carry on, and the server must see
//! another address. So a guest's QUIC is shown to pass the node's egress, and to live through what a
//! phone does as it changes its network.

#![forbid(unsafe_code)]

use std::net::{SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use agentrun_allocator as _;
use bytes::Bytes;
use clap::{Parser, Subcommand};
use futures_util::future::try_join_all;
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{ClientConfig, Connection, Endpoint, RecvStream, SendStream, ServerConfig};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::AsyncReadExt as _;

type Failure = Box<dyn std::error::Error + Send + Sync>;
type Fallible<T> = Result<T, Failure>;

/// The protocol that both sides name in their handshake.
const PROTOCOL: &[u8] = b"agentrun-echo";
/// The streams of one round, and the bytes of each: more than the windows that a connection starts
/// with, so that the two sides must hear each other.
const STREAMS: usize = 4;
const STREAM_BYTES: usize = 2 << 20;
/// The longest line that a server answers with: an address.
const LINE: usize = 64;
/// How long a client may take with all it does.
const WITHIN: Duration = Duration::from_secs(60);

/// The flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-quic-transport", version)]
struct Flags {
    #[command(subcommand)]
    side: Side,
}

#[derive(Debug, Subcommand)]
enum Side {
    /// Serves until it is stopped; says `ready` once it listens.
    Server {
        listen: SocketAddr,
        /// The certificate, for `localhost`, and its key, in PEM files.
        certificate: PathBuf,
        key: PathBuf,
    },
    /// Connects from the address `local`, and ends with 0 if all came back as it was sent.
    Client {
        local: SocketAddr,
        server: SocketAddr,
        /// The authority of the server's certificate, in a PEM file.
        authority: PathBuf,
        /// Goes on from another port once the first round is through.
        #[arg(long)]
        rebind: bool,
    },
}

fn server_config(certificate: &Path, key: &Path) -> Fallible<ServerConfig> {
    let chain = CertificateDer::pem_file_iter(certificate)?.collect::<Result<Vec<_>, _>>()?;
    let key = PrivateKeyDer::from_pem_file(key)?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(chain, key)?;
    tls.alpn_protocols = vec![PROTOCOL.to_vec()];
    Ok(ServerConfig::with_crypto(Arc::new(
        QuicServerConfig::try_from(tls)?,
    )))
}

fn client_config(authority: &Path) -> Fallible<ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    for certificate in CertificateDer::pem_file_iter(authority)? {
        roots.add(certificate?)?;
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls.alpn_protocols = vec![PROTOCOL.to_vec()];
    Ok(ClientConfig::new(Arc::new(QuicClientConfig::try_from(
        tls,
    )?)))
}

/// Serves the connections of `endpoint` until it is closed.
async fn serve(endpoint: Endpoint) {
    while let Some(incoming) = endpoint.accept().await {
        tokio::spawn(async move {
            let connection = match incoming.await {
                Ok(connection) => connection,
                Err(error) => {
                    eprintln!("a handshake failed: {error}");
                    return;
                }
            };
            while let Ok((send, receive)) = connection.accept_bi().await {
                let connection = connection.clone();
                tokio::spawn(async move {
                    if let Err(error) = echo(&connection, send, receive).await {
                        eprintln!("a stream failed: {error}");
                    }
                });
            }
        });
    }
}

async fn echo(
    connection: &Connection,
    mut send: SendStream,
    mut receive: RecvStream,
) -> Fallible<()> {
    let line = format!("{}\n", connection.remote_address());
    send.write_all(line.as_bytes()).await?;
    while let Some(chunk) = receive.read_chunk(STREAM_BYTES, true).await? {
        send.write_chunk(chunk.bytes).await?;
    }
    send.finish()?;
    Ok(())
}

/// What the stream `stream` of the round `round` carries: no two alike.
fn payload(round: usize, stream: usize) -> Bytes {
    let tag = u32::try_from(round * STREAMS + stream).unwrap_or(u32::MAX) << 24;
    (0..STREAM_BYTES / 4)
        .flat_map(|word| (tag | u32::try_from(word).unwrap_or(u32::MAX)).to_le_bytes())
        .collect()
}

/// One stream there and back; answers the address that the server saw.
async fn there_and_back(connection: &Connection, sent: Bytes) -> Fallible<SocketAddr> {
    let (mut send, mut receive) = connection.open_bi().await?;
    let asks = async {
        send.write_chunk(sent.clone()).await?;
        send.finish()?;
        Ok::<_, Failure>(())
    };
    let answers = async {
        let mut line = Vec::new();
        loop {
            match receive.read_u8().await? {
                b'\n' => break,
                _ if line.len() == LINE => return Err("the server's first line has no end".into()),
                byte => line.push(byte),
            }
        }
        let back = receive.read_to_end(STREAM_BYTES).await?;
        if back != sent {
            return Err(format!("{} bytes came back, and not those sent", back.len()).into());
        }
        let seen: SocketAddr = std::str::from_utf8(&line)?.parse()?;
        Ok::<_, Failure>(seen)
    };
    let ((), seen) = tokio::try_join!(asks, answers)?;
    Ok(seen)
}

/// The streams of one round beside each other; answers the one address that the server saw.
async fn round(connection: &Connection, round: usize) -> Fallible<SocketAddr> {
    let streams = (0..STREAMS).map(|stream| there_and_back(connection, payload(round, stream)));
    let seen = try_join_all(streams).await?;
    match seen.first() {
        Some(first) if seen.iter().all(|address| address == first) => Ok(*first),
        _ => Err(format!("one round was seen at {seen:?}").into()),
    }
}

/// What a client does; answers the addresses it was seen at.
async fn ask(
    local: SocketAddr,
    server: SocketAddr,
    config: ClientConfig,
    rebind: bool,
) -> Fallible<Vec<SocketAddr>> {
    let mut endpoint = Endpoint::client(local)?;
    endpoint.set_default_client_config(config);
    let connection = endpoint.connect(server, "localhost")?.await?;
    let mut seen = vec![round(&connection, 0).await?];
    if rebind {
        endpoint.rebind(UdpSocket::bind(SocketAddr::new(local.ip(), 0))?)?;
        seen.push(round(&connection, 1).await?);
        if seen.first() == seen.last() {
            return Err(format!("the server saw {seen:?}: the client never moved").into());
        }
    }
    connection.close(0u32.into(), b"done");
    endpoint.wait_idle().await;
    Ok(seen)
}

async fn run(side: Side) -> Fallible<()> {
    match side {
        Side::Server {
            listen,
            certificate,
            key,
        } => {
            let endpoint = Endpoint::server(server_config(&certificate, &key)?, listen)?;
            println!("{}", serde_json::json!({"ready": endpoint.local_addr()?}));
            serve(endpoint).await;
            Ok(())
        }
        Side::Client {
            local,
            server,
            authority,
            rebind,
        } => {
            let asked = ask(local, server, client_config(&authority)?, rebind);
            let seen = tokio::time::timeout(WITHIN, asked)
                .await
                .map_err(|_| format!("not done within {} s", WITHIN.as_secs()))??;
            println!("{}", serde_json::json!({"seen_at": seen}));
            Ok(())
        }
    }
}

fn main() -> ExitCode {
    let ran = tokio::runtime::Runtime::new()
        .map_err(Failure::from)
        .and_then(|runtime| runtime.block_on(run(Flags::parse().side)));
    match ran {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("agentrun-bench-quic-transport: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[path = "quic_transport.test.rs"]
mod tests;
