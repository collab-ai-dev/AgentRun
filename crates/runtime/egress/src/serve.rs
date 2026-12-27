//! Serving an admission: its listeners bound in the hub it was handed, each accepted TCP flow
//! served from its pre-NAT destination, every socket upstream marked with the admission's mark.

use std::io;
use std::net::SocketAddr;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_node_channel::net::v1 as wire;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::task::JoinHandle;

use crate::admission::Admission;
use crate::audit::AuditLog;
use crate::cache::{DnsTransport, Resolver};
use crate::flow::{Course, FlowContext, Upstream};
use crate::live::{Dial, Marked};
use crate::ports::{HostSockets, MAX_PORTS, PortPool};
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

/// DNS exchanges on sockets that carry the mark an admission has at the time.
#[derive(Clone, Debug)]
pub struct MarkedDns(pub Arc<Admission>);

impl DnsTransport for MarkedDns {
    async fn udp(&self, server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
        let socket = marked_udp(server, self.0.mark())?;
        socket.connect(server).await?;
        exchange(&socket, query).await
    }

    async fn tcp(&self, server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
        let mut stream = MarkedUpstream
            .connect(server, Dial::alone(self.0.mark()))
            .await?;
        // An exchange that is given up leaves nothing in the kernel.
        stream.set_zero_linger()?;
        let length = u16::try_from(query.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        stream.write_all(&length.to_be_bytes()).await?;
        stream.write_all(query).await?;
        let length = stream.read_u16().await?;
        let mut answer = vec![0u8; usize::from(length)];
        stream.read_exact(&mut answer).await?;
        rustix::net::sockopt::set_socket_linger(&stream, None)?;
        Ok(answer)
    }
}

/// Sends `query` on the connected `socket` and waits for an answer, or for the error that the
/// server's host sent back.
async fn exchange(socket: &tokio::net::UdpSocket, query: &[u8]) -> io::Result<Vec<u8>> {
    use tokio::io::Interest;
    socket.send(query).await?;
    loop {
        let ready = socket.ready(Interest::READABLE | Interest::ERROR).await?;
        // An error alone (EPOLLERR with nothing to read) is no reason to read.
        if ready.is_error() {
            if let Some(error) = socket.take_error()? {
                return Err(error);
            }
            let _ = socket.try_io(Interest::ERROR, || {
                Err::<(), _>(io::ErrorKind::WouldBlock.into())
            });
        }
        if ready.is_readable() {
            // The room for an answer is taken once there is one: a server may let many wait.
            let mut answer = vec![0u8; MAX_DNS_MESSAGE];
            match socket.try_recv(&mut answer) {
                Ok(length) => return Ok(answer[..length].to_vec()),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error),
            }
        }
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

/// The TCP listeners and the tasks of an admission, ended when it retires.
struct Tasks {
    listeners: Vec<Arc<tokio::net::TcpListener>>,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for Tasks {
    fn drop(&mut self) {
        for listener in &self.listeners {
            // A task lets its listener go only once the runtime comes to it. The slot's next
            // admission binds the same address at once: until then its bind would be refused, and
            // its guest left without a network.
            let _ = rustix::net::shutdown(&**listener, rustix::net::Shutdown::Both);
        }
        for task in &self.tasks {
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
    /// The source ports of the worker's UDP sessions.
    ports: Arc<PortPool>,
    /// Where every UDP datagram of the worker is received.
    scratch: Arc<crate::udp::Scratch>,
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
        let cooldown = std::time::Duration::from_secs(settings.udp_reuse_delay_secs);
        let ports = PortPool::new(HostSockets, MAX_PORTS, cooldown);
        runtime.spawn(crate::ports::keep(Arc::downgrade(&ports)));
        HubBinder {
            settings,
            resolver,
            audit,
            flows: Arc::new(AtomicU64::new(1)),
            ports,
            scratch: Arc::new(crate::udp::Scratch::default()),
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
        // The UDP sessions make their reply sockets in the hub.
        let udp_hub = Arc::new(
            hub.try_clone()
                .map_err(|error| format!("cannot hold the hub: {error}"))?,
        );
        let mark = admission.mark();
        let listeners = sys::bind_in_hub(hub, &admission.listeners, mark)
            .map_err(|error| format!("cannot bind the listeners: {error}"))?;
        // Each listener joins the admission's live sockets: a live update's prepare retags it
        // with the held flows, and one that is given up restores it; a listener left on another
        // mark than the gates pass would answer no guest's SYN.
        let mut guards = Vec::with_capacity(listeners.tcp.len() + listeners.udp.len());
        let descriptors = listeners
            .tcp
            .iter()
            .map(|listener| std::os::fd::AsFd::as_fd(listener).try_clone_to_owned())
            .chain(
                listeners
                    .udp
                    .iter()
                    .map(|socket| std::os::fd::AsFd::as_fd(socket).try_clone_to_owned()),
            );
        for descriptor in descriptors {
            let descriptor =
                descriptor.map_err(|error| format!("cannot hold a listener: {error}"))?;
            guards.push(
                admission
                    .sockets
                    .register_listener(Marked::new(descriptor, mark), admission.cut.child_token()),
            );
        }
        let mut serving = Tasks {
            listeners: Vec::with_capacity(listeners.tcp.len()),
            tasks: Vec::with_capacity(listeners.tcp.len() + listeners.udp.len()),
        };
        let _guard = self.runtime.enter();
        for listener in listeners.tcp {
            let listener = tokio::net::TcpListener::from_std(listener)
                .map_err(|error| format!("cannot serve a listener: {error}"))?;
            let listener = Arc::new(listener);
            serving.listeners.push(Arc::clone(&listener));
            let shared = Shared {
                admission: Arc::clone(admission),
                settings: Arc::clone(&self.settings),
                resolver: Arc::clone(&self.resolver),
                audit: self.audit.clone(),
                flows: Arc::clone(&self.flows),
            };
            let task = admission
                .tasks
                .spawn_on(accept_loop(listener, shared), &self.runtime);
            serving.tasks.push(task);
        }
        for socket in listeners.udp {
            let shared = crate::udp::Shared {
                admission: Arc::clone(admission),
                hub: Arc::clone(&udp_hub),
                settings: Arc::clone(&self.settings),
                resolver: Arc::clone(&self.resolver),
                audit: self.audit.clone(),
                flows: Arc::clone(&self.flows),
                ports: Arc::clone(&self.ports),
                scratch: Arc::clone(&self.scratch),
            };
            let task = admission
                .tasks
                .spawn_on(crate::udp::serve(socket, shared), &self.runtime);
            serving.tasks.push(task);
        }
        Ok(Box::new((serving, guards)))
    }
}

async fn accept_loop(listener: Arc<tokio::net::TcpListener>, shared: Shared) {
    let admission = shared.admission;
    let upstream = Arc::new(MarkedUpstream);
    let dns = Arc::new(MarkedDns(Arc::clone(&admission)));
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = admission.cut.cancelled() => return,
        };
        let stream = match accepted {
            Ok((stream, _)) => stream,
            // The retirement shut the listener down.
            Err(_) if admission.cut.is_cancelled() => return,
            Err(error) => {
                tracing::warn!(%error, "an accept failed");
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                continue;
            }
        };
        let Ok(original) = sys::original_destination(&stream) else {
            continue;
        };
        let mut context = FlowContext {
            admission: Arc::clone(&admission),
            original,
            settings: Arc::clone(&shared.settings),
            resolver: Arc::clone(&shared.resolver),
            upstream: Arc::clone(&upstream),
            dns: Arc::clone(&dns),
            audit: shared.audit.clone(),
            flow: shared.flows.fetch_add(1, Ordering::Relaxed),
            course: Course::default(),
            live: None,
        };
        // The flow bound refuses before a task is spent on the flow.
        let permit = match admission.budget.flows.take() {
            Ok(permit) => permit,
            Err(refusal) => {
                context.limited(crate::metrics::FlowKind::Opaque, refusal);
                continue;
            }
        };
        // The flow's guest-side socket joins the admission's live sockets, cut with it or
        // alone by a live update. It has the mark its listener had when the guest asked for it.
        let guest = sys::descriptor_of(&stream).map(|socket| {
            let mark = sys::mark_of(stream.as_fd()).unwrap_or_else(|_| admission.mark());
            Marked::new(socket, mark)
        });
        let cut = admission.cut.child_token();
        context.live = Some(admission.sockets.register(guest, cut));
        admission.tasks.spawn(async move {
            let _ = stream.set_nodelay(true);
            context.serve_tcp(stream, Some(permit)).await;
        });
    }
}

#[cfg(test)]
#[path = "serve.test.rs"]
mod tests;
