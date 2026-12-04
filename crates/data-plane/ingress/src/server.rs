//! The public listener: HTTP/1.1 with upgrades, every accepted connection with `TCP_NODELAY`.
//! A stop closes admission (no new connection, and each open one finishes its request and
//! closes), and ends every connection once the drain ends.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;

use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::{TcpListener, TcpStream};

use crate::checks::MAX_HEADER_BYTES;
use crate::drain::wait_phase;
use crate::owners::ControlPlane;
use crate::proxy::PublicIngress;

/// The read buffer of a connection: a head of 64 KiB fits with room for the request line, so the
/// ingress answers an oversize head with its own error body.
pub const READ_BUFFER_BYTES: usize = MAX_HEADER_BYTES + 32 * 1024;

/// Headers a request may carry at most.
pub const MAX_HEADERS: usize = 512;

/// Serves `listener` until the ingress's drain closes admission.
pub async fn serve<C: ControlPlane>(listener: TcpListener, ingress: Arc<PublicIngress<C>>) {
    let mut phase = ingress.drain().subscribe();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => {
                    let ingress = Arc::clone(&ingress);
                    tokio::spawn(connection(stream, peer, ingress));
                }
                Err(error) => {
                    tracing::warn!(error = %error, "accept failed");
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            },
            _ = wait_phase(&mut phase, false) => return,
        }
    }
}

async fn connection<C: ControlPlane>(
    stream: TcpStream,
    peer: SocketAddr,
    ingress: Arc<PublicIngress<C>>,
) {
    let _guard = ingress.drain().guard();
    let mut phase = ingress.drain().subscribe();
    if let Err(error) = stream.set_nodelay(true) {
        tracing::debug!(error = %error, "cannot set TCP_NODELAY");
    }
    let handler = Arc::clone(&ingress);
    let service = service_fn(move |request| {
        let handler = Arc::clone(&handler);
        async move { Ok::<_, Infallible>(handler.handle(request, peer).await) }
    });
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .max_buf_size(READ_BUFFER_BYTES)
        .max_headers(MAX_HEADERS)
        .keep_alive(true);
    let conn = builder
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades();
    tokio::pin!(conn);
    tokio::select! {
        _ = conn.as_mut() => return,
        _ = wait_phase(&mut phase, false) => conn.as_mut().graceful_shutdown(),
    }
    tokio::select! {
        _ = conn.as_mut() => {}
        _ = wait_phase(&mut phase, true) => {}
    }
}
