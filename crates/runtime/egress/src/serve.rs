//! Serving an admission: its listeners bound in the hub it was handed, each accepted TCP flow
//! served from its pre-NAT destination, every socket upstream marked with the admission's mark.

use std::io;
use std::net::SocketAddr;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_kept_threads::KeptThreads;
use agentrun_node_channel::net::v1 as wire;
use tokio::io::{AsyncReadExt, AsyncWriteExt, Interest};

use crate::admission::Admission;
use crate::audit::AuditLog;
use crate::cache::{DnsTransport, Resolver};
use crate::dns::{self, Query};
use crate::flow::{Course, FlowContext, Upstream};
use crate::hub::{self, Hub};
use crate::live::{Dial, Marked};
use crate::ports::{HostSockets, MAX_PORTS, PortPool};
use crate::settings::WorkerSettings;
use crate::sys::{self, MarkedUpstream};
use crate::worker::{Binder, Binds, Bound};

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
        let parsed = dns::parse_query(query).map_err(|_| io::ErrorKind::InvalidInput)?;
        let socket = marked_udp(server, self.0.mark())?;
        socket.connect(server).await?;
        exchange(&socket, &parsed, query).await
    }

    async fn tcp(&self, server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
        let mut stream = MarkedUpstream
            .connect(server, Dial::alone(self.0.mark()))
            .await?;
        // An exchange that is given up leaves nothing in the kernel.
        stream.set_zero_linger()?;
        let length = u16::try_from(query.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        stream
            .write_all(&[&length.to_be_bytes(), query].concat())
            .await?;
        let length = stream.read_u16().await?;
        let mut answer = vec![0u8; usize::from(length)];
        stream.read_exact(&mut answer).await?;
        rustix::net::sockopt::set_socket_linger(&stream, None)?;
        Ok(answer)
    }
}

/// Sends the message `message` of `query` on the connected `socket` and waits for its answer, or
/// for the error that the server's host sent back. A datagram that is no answer to it is passed over.
async fn exchange(
    socket: &tokio::net::UdpSocket,
    query: &Query,
    message: &[u8],
) -> io::Result<Vec<u8>> {
    socket.send(message).await?;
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
            // The room for an answer is taken once there is one: a server may let many wait. One
            // byte more tells an answer that is larger than the query offers.
            let mut answer = vec![0u8; query.udp_bound() + 1];
            match socket.try_recv(&mut answer) {
                Ok(length) if query.is_answered_by(message, &answer[..length]) => {
                    answer.truncate(length);
                    return Ok(answer);
                }
                Ok(_) => {}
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
    socket.set_recv_buffer_size(sys::DNS_QUEUE_BYTES)?;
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
    /// What makes the sockets of the hub.
    threads: Arc<KeptThreads>,
}

impl HubBinder {
    /// A binder serving on the runtime it is made on, its UDP sessions on ports of `sockets`,
    /// auditing to `audit` where the worker has a file.
    pub fn new(
        settings: Arc<WorkerSettings>,
        resolver: Arc<Resolver>,
        audit: Option<Arc<AuditLog>>,
        sockets: HostSockets,
    ) -> Self {
        let cooldown = std::time::Duration::from_secs(settings.udp_reuse_delay_secs);
        let ports = PortPool::new(sockets, MAX_PORTS, cooldown);
        tokio::spawn(crate::ports::keep(Arc::downgrade(&ports)));
        HubBinder {
            settings,
            resolver,
            audit,
            flows: Arc::new(AtomicU64::new(1)),
            ports,
            scratch: Arc::new(crate::udp::Scratch::default()),
            threads: hub::threads(),
        }
    }
}

/// What every flow of an admission's listeners shares.
#[derive(Clone)]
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
    ) -> Binds {
        let hub = hub.ok_or_else(|| "the admission came without its hub".to_owned());
        let hub = hub.and_then(|hub| check_jail(&hub, jail).map(|()| hub));
        let shared = Shared {
            admission: Arc::clone(admission),
            settings: Arc::clone(&self.settings),
            resolver: Arc::clone(&self.resolver),
            audit: self.audit.clone(),
            flows: Arc::clone(&self.flows),
        };
        let (ports, scratch) = (Arc::clone(&self.ports), Arc::clone(&self.scratch));
        let threads = Arc::clone(&self.threads);
        Box::pin(async move {
            let hub = Hub::new(hub?, threads);
            serve_in(hub, shared, ports, scratch)
                .await
                .map_err(|error| format!("cannot bind the listeners: {error}"))
        })
    }
}

/// Binds the listeners of an admission in `hub` and serves them until it is cut. The answer keeps
/// them among its live sockets.
async fn serve_in(
    hub: Hub,
    shared: Shared,
    ports: Arc<PortPool>,
    scratch: Arc<crate::udp::Scratch>,
) -> io::Result<Bound> {
    let admission = Arc::clone(&shared.admission);
    let mark = admission.mark();
    let addresses = admission.listeners.clone();
    let interface = admission.interface.clone();
    let settings = &shared.settings;
    let solicited = settings.guests_solicit && settings.dns_resolver.is_ipv6();
    let make = move || sys::listeners(&addresses, &interface, mark, solicited);
    let made = hub.make(&admission.tasks, make);
    let listeners = made.await?;
    // Each listener joins the admission's live sockets: a live update's prepare gives it the new
    // mark with the flows, and one that is given up restores it. A listener left on another mark
    // than the gates pass would answer no guest's SYN.
    let tcp = listeners.tcp.iter().map(AsFd::as_fd);
    let udp = listeners.udp.iter().map(AsFd::as_fd);
    let mut guards = Vec::with_capacity(listeners.tcp.len() + listeners.udp.len());
    for listener in tcp.chain(udp) {
        let listener = Marked::new(listener.try_clone_to_owned()?, mark);
        let cut = admission.cut.child_token();
        guards.push(admission.sockets.register_listener(listener, cut));
    }
    let tcp = listeners.tcp.into_iter();
    let tcp: Vec<_> = tcp
        .map(tokio::net::TcpListener::from_std)
        .collect::<io::Result<_>>()?;
    let udp = listeners.udp.into_iter();
    let udp: Vec<_> = udp
        .map(tokio::net::UdpSocket::from_std)
        .collect::<io::Result<_>>()?;
    // What takes a guest's echo requests sends nothing, so it has no mark to keep.
    let echo = listeners.echo.into_iter();
    let echo: Vec<_> = echo
        .map(tokio::net::UdpSocket::from_std)
        .collect::<io::Result<_>>()?;
    for listener in tcp {
        admission.tasks.spawn(accept_loop(listener, shared.clone()));
    }
    let shared = Arc::new(crate::udp::Shared {
        admission: Arc::clone(&admission),
        hub,
        settings: shared.settings,
        resolver: shared.resolver,
        audit: shared.audit,
        flows: shared.flows,
        ports,
        scratch,
    });
    for listener in udp {
        let serve = crate::udp::serve(listener, Arc::clone(&shared));
        admission.tasks.spawn(serve);
    }
    for listener in echo {
        let serve = crate::echo::serve(listener, Arc::clone(&shared));
        admission.tasks.spawn(serve);
    }
    Ok(Box::new(guards))
}

async fn accept_loop(listener: tokio::net::TcpListener, shared: Shared) {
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
            // The kernel says so of a listener that was destroyed: it accepts nothing again, and
            // its port is another admission's from here.
            Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
                tracing::warn!(
                    "a listener was destroyed under its admission, whose new flows end here"
                );
                return;
            }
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
