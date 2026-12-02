//! Serving an admission: its listeners bound in the hub it was handed, each accepted TCP flow
//! served from its pre-NAT destination, every socket upstream marked with the admission's mark.

use std::io;
use std::net::SocketAddr;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use agentrun_node_channel::net::v1 as wire;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::task::JoinHandle;

use crate::admission::Admission;
use crate::audit::AuditLog;
use crate::cache::{DnsTransport, Resolver};
use crate::flow::{FlowContext, Upstream};
use crate::settings::WorkerSettings;
use crate::sys::{self, MarkedUpstream};
use crate::worker::{Binder, Bound};

/// The largest DNS message.
const MAX_DNS_MESSAGE: usize = 65_535;

/// Checks that `hub` is the namespace `jail` names, by device and inode.
// The widths of a device and an inode number differ between platforms.
#[allow(clippy::useless_conversion)]
pub fn check_jail(hub: &OwnedFd, jail: Option<&wire::NamespaceIdentity>) -> Result<(), String> {
    let Some(jail) = jail else {
        return Err("the admission names no hub".into());
    };
    let stat = rustix::fs::fstat(hub.as_fd()).map_err(|error| error.to_string())?;
    let device = u64::try_from(stat.st_dev).unwrap_or(u64::MAX);
    let inode = u64::try_from(stat.st_ino).unwrap_or(u64::MAX);
    if device == jail.device && inode == jail.inode {
        Ok(())
    } else {
        Err("the hub descriptor is another namespace".into())
    }
}

/// DNS exchanges on sockets that carry an admission's mark.
#[derive(Clone, Copy, Debug)]
pub struct MarkedDns {
    /// The admission's mark.
    pub mark: u32,
}

impl DnsTransport for MarkedDns {
    async fn udp(&self, server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
        let socket = marked_udp(server, self.mark)?;
        socket.connect(server).await?;
        socket.send(query).await?;
        let mut answer = vec![0u8; MAX_DNS_MESSAGE];
        let length = socket.recv(&mut answer).await?;
        answer.truncate(length);
        Ok(answer)
    }

    async fn tcp(&self, server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
        let mut stream = MarkedUpstream.connect(server, self.mark).await?;
        let length = u16::try_from(query.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        stream.write_all(&length.to_be_bytes()).await?;
        stream.write_all(query).await?;
        let length = stream.read_u16().await?;
        let mut answer = vec![0u8; usize::from(length)];
        stream.read_exact(&mut answer).await?;
        Ok(answer)
    }
}

#[cfg(target_os = "linux")]
fn marked_udp(server: SocketAddr, mark: u32) -> io::Result<tokio::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(
        Domain::for_address(server),
        Type::DGRAM,
        Some(Protocol::UDP),
    )?;
    socket.set_mark(mark)?;
    socket.set_nonblocking(true)?;
    tokio::net::UdpSocket::from_std(socket.into())
}

#[cfg(not(target_os = "linux"))]
fn marked_udp(_server: SocketAddr, _mark: u32) -> io::Result<tokio::net::UdpSocket> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a marked socket needs Linux",
    ))
}

/// The tasks of an admission, ended when it retires.
struct Tasks(Vec<JoinHandle<()>>);

impl Drop for Tasks {
    fn drop(&mut self) {
        for task in &self.0 {
            task.abort();
        }
    }
}

/// Binds admissions in the hub and serves their TCP flows on the runtime.
#[derive(Debug)]
pub struct HubBinder {
    settings: Arc<WorkerSettings>,
    resolver: Arc<Resolver>,
    audit: Option<Arc<AuditLog>>,
    flows: Arc<AtomicU64>,
    runtime: tokio::runtime::Handle,
}

impl HubBinder {
    /// A binder serving on `runtime`, auditing to `audit` where the worker has a file.
    pub fn new(
        settings: Arc<WorkerSettings>,
        resolver: Arc<Resolver>,
        audit: Option<Arc<AuditLog>>,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        HubBinder {
            settings,
            resolver,
            audit,
            flows: Arc::new(AtomicU64::new(1)),
            runtime,
        }
    }
}

/// What every flow of an admission's listeners shares.
struct Shared {
    admission: Arc<Admission>,
    settings: Arc<WorkerSettings>,
    resolver: Arc<Resolver>,
    audit: Option<Arc<AuditLog>>,
    flows: Arc<AtomicU64>,
}

impl Binder for HubBinder {
    fn bind(
        &self,
        hub: Option<OwnedFd>,
        jail: Option<&wire::NamespaceIdentity>,
        admission: &Arc<Admission>,
    ) -> Result<Bound, String> {
        let hub = hub.ok_or("the admission came without its hub")?;
        check_jail(&hub, jail)?;
        let listeners = sys::bind_in_hub(hub, &admission.listeners, admission.identity.mark)
            .map_err(|error| format!("cannot bind the listeners: {error}"))?;
        let mut tasks = Vec::with_capacity(listeners.tcp.len());
        let _guard = self.runtime.enter();
        for listener in listeners.tcp {
            let listener = tokio::net::TcpListener::from_std(listener)
                .map_err(|error| format!("cannot serve a listener: {error}"))?;
            let shared = Shared {
                admission: Arc::clone(admission),
                settings: Arc::clone(&self.settings),
                resolver: Arc::clone(&self.resolver),
                audit: self.audit.clone(),
                flows: Arc::clone(&self.flows),
            };
            tasks.push(self.runtime.spawn(accept_loop(listener, shared)));
        }
        // The UDP sockets stay bound for the admission's life.
        Ok(Box::new((Tasks(tasks), listeners.udp)))
    }
}

async fn accept_loop(listener: tokio::net::TcpListener, shared: Shared) {
    let admission = shared.admission;
    let upstream = Arc::new(MarkedUpstream);
    let dns = Arc::new(MarkedDns {
        mark: admission.identity.mark,
    });
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = admission.cut.cancelled() => return,
        };
        let stream = match accepted {
            Ok((stream, _)) => stream,
            Err(error) => {
                tracing::warn!(%error, "an accept failed");
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                continue;
            }
        };
        // The flow bound refuses before a task is spent on the flow.
        let Some(permit) = admission.flows.take() else {
            crate::metrics::count(
                crate::metrics::FlowKind::Opaque,
                crate::metrics::FlowDecision::Capacity,
            );
            continue;
        };
        let Ok(original) = sys::original_destination(&stream) else {
            continue;
        };
        // The flow's guest-side socket joins the admission's live sockets, cut with it or
        // alone by a live update.
        let live = admission
            .sockets
            .register(sys::descriptor_of(&stream), admission.cut.child_token());
        let context = FlowContext {
            admission: Arc::clone(&admission),
            original,
            settings: Arc::clone(&shared.settings),
            resolver: Arc::clone(&shared.resolver),
            upstream: Arc::clone(&upstream),
            dns: Arc::clone(&dns),
            audit: shared.audit.clone(),
            flow: shared.flows.fetch_add(1, Ordering::Relaxed),
            recognized_tls: AtomicBool::new(false),
            live: Some(live),
        };
        tokio::spawn(async move {
            let _ = stream.set_nodelay(true);
            context.serve_tcp(stream, Some(permit)).await;
        });
    }
}

#[cfg(test)]
#[path = "serve.test.rs"]
mod tests;
