//! The kernel-facing parts: network namespaces and the kept threads that work in the hub, the
//! netfilter socket that sends joined batches, the netlink dumps and deletes of the sweep, the
//! TAP queue a slot holds, sysctl writes, and the hub's build over what is there.
//!
//! Linux only; elsewhere every constructor answers a typed `unsupported`, so the crate builds and
//! everything that decides is tested on any system.

use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use crate::admission::NamespaceIdentity;
use crate::error::Result;
use crate::names::IfName;

/// The netfilter socket's receive buffer: the kernel queues every acknowledgement of a batch
/// before the process reads one.
pub const NETFILTER_RECEIVE_BUFFER: usize = 4 << 20;

/// How long a send waits for its answer.
pub const ANSWER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

/// The most kept hub threads.
pub const MAX_HUB_THREADS: usize = 32;

/// The hub threads kept however idle.
pub const KEPT_HUB_THREADS: usize = 2;

/// How long a hub thread past the kept ones waits idle before it ends.
pub const HUB_THREAD_IDLE: std::time::Duration = std::time::Duration::from_secs(10);

/// The virtio-net header a VMM's device uses (`virtio_net_hdr_v1`).
pub const VNET_HEADER_BYTES: i32 = 12;

/// A network namespace held open by a descriptor, and its identity.
#[derive(Debug)]
pub struct NetNamespace {
    fd: OwnedFd,
    identity: NamespaceIdentity,
}

impl NetNamespace {
    /// The namespace's identity: its device and inode.
    pub fn identity(&self) -> NamespaceIdentity {
        self.identity
    }

    /// The descriptor, as an `Admit` carries it.
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    /// Whether a received descriptor is this namespace.
    pub fn is(&self, identity: NamespaceIdentity) -> bool {
        self.identity == identity
    }
}

/// A slot's TAP queue: the descriptor that made the TAP, held for the slot's whole life. A VMM
/// inherits a copy outside the hub; no VMM opens the TAP by name.
#[derive(Debug)]
pub struct TapQueue {
    fd: OwnedFd,
    name: IfName,
    index: u32,
}

impl TapQueue {
    /// The TAP's name.
    pub fn name(&self) -> &IfName {
        &self.name
    }

    /// The TAP's index in the hub.
    pub fn index(&self) -> u32 {
        self.index
    }

    /// A copy of the queue to lend one VMM (close-on-exec; the spawn places it at descriptor 3).
    pub fn lend(&self) -> Result<OwnedFd> {
        use snafu::ResultExt;
        rustix::io::fcntl_dupfd_cloexec(&self.fd, 0)
            .map_err(std::io::Error::from)
            .context(crate::error::SystemSnafu {
                what: "copying a TAP queue",
            })
    }

    /// The queue's descriptor.
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(target_os = "linux"))]
pub use portable::*;

#[cfg(not(target_os = "linux"))]
mod portable {
    use std::path::Path;

    use super::{NetNamespace, TapQueue};
    use crate::error::{Result, UnsupportedSnafu};
    use crate::names::IfName;
    use crate::plan::Sysctl;

    impl NetNamespace {
        /// Opens a namespace by path: this system has no network namespaces.
        pub fn open(_path: &Path) -> Result<Self> {
            UnsupportedSnafu {
                what: "network namespaces",
            }
            .fail()
        }

        /// Makes a named namespace: this system has none.
        pub fn create(_name: &str) -> Result<Self> {
            UnsupportedSnafu {
                what: "network namespaces",
            }
            .fail()
        }
    }

    impl TapQueue {
        /// Makes a TAP: this system has no TUN driver.
        pub fn create(_name: &IfName, _mtu: u32) -> Result<Self> {
            UnsupportedSnafu {
                what: "TAP devices",
            }
            .fail()
        }
    }

    /// Writes a sysctl: this system has no `/proc/sys`.
    pub fn write_sysctl(_sysctl: &Sysctl) -> Result<()> {
        UnsupportedSnafu { what: "sysctls" }.fail()
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::VecDeque;
    use std::fs::File;
    use std::net::IpAddr;
    use std::os::fd::{AsFd, OwnedFd};
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Instant;

    use agentrun_network_policy::Family;
    use agentrun_rtnl::{AddressRequest, NeighbourRequest, NetlinkSocket, RouteRequest};
    use parking_lot::{Condvar, Mutex};
    use rustix::net::netlink::SocketAddrNetlink;
    use rustix::net::{
        AddressFamily, Protocol, RecvFlags, SendFlags, SocketFlags, SocketType, bind, recv, send,
        socket_with,
    };
    use snafu::{ResultExt, ensure};

    use super::{
        ANSWER_TIMEOUT, HUB_THREAD_IDLE, KEPT_HUB_THREADS, MAX_HUB_THREADS,
        NETFILTER_RECEIVE_BUFFER, NetNamespace, TapQueue, VNET_HEADER_BYTES,
    };
    use crate::admission::NamespaceIdentity;
    use crate::conntrack::{
        CtEntry, DumpPlan, SockEntry, ct_delete_request, ct_dump_request, ipv4_dump_plan,
        parse_ct_entry, parse_sock_entry, sock_destroy_request, sock_dump_request,
    };
    use crate::error::{
        ChannelSnafu, KernelSnafu, NetError, ReplySnafu, Result, RtnlSnafu, SystemSnafu,
    };
    use crate::hub::{GATEWAY_MAC, HubTables, UPLINK_HUB_MAC, UPLINK_ROOT_MAC};
    use crate::joined::{BatchError, BatchSender};
    use crate::links::{
        DeleteLink, DeviceRoute, FwmarkRule, LinkSetup, NewDummy, NewVeth, VethPeer, exists,
        no_device,
    };
    use crate::names::{IfName, LOOPBACK, STEER, UPLINK_HUB};
    use crate::nft::model::Transaction;
    use crate::nft::netlink::{
        NFNL_MSG_BATCH_BEGIN, NFNL_MSG_BATCH_END, NLM_F_MULTI, NLMSG_DONE, NLMSG_ERROR,
        batch_delimiter, error_code, set_sequence, split,
    };
    use crate::plan::{
        HubPlan, PlannedAddress, PlannedRoute, RouteTarget, Sysctl, TPROXY_RULE_PRIORITY,
    };
    use crate::sweep::SweepPass;

    const ENOBUFS: i32 = 105;
    const ENOENT: i32 = 2;
    const EAGAIN: i32 = 11;
    const RECEIVE_BYTES: usize = 64 * 1024;

    fn system(what: &'static str) -> impl FnOnce(rustix::io::Errno) -> NetError {
        move |errno| snafu::IntoError::into_error(SystemSnafu { what }, std::io::Error::from(errno))
    }

    fn identity_of(fd: &OwnedFd) -> Result<NamespaceIdentity> {
        let stat = rustix::fs::fstat(fd).map_err(system("reading a namespace's identity"))?;
        Ok(NamespaceIdentity {
            // The device number's width differs between targets.
            device: stat.st_dev as u64,
            inode: stat.st_ino as u64,
        })
    }

    impl NetNamespace {
        /// Opens a namespace by path (`/run/netns/<name>`, `/proc/thread-self/ns/net`).
        pub fn open(path: &Path) -> Result<Self> {
            let fd: OwnedFd = File::open(path)
                .context(SystemSnafu {
                    what: "opening a network namespace",
                })?
                .into();
            let identity = identity_of(&fd)?;
            Ok(NetNamespace { fd, identity })
        }

        /// The namespace of the calling thread.
        pub fn current() -> Result<Self> {
            NetNamespace::open(Path::new("/proc/thread-self/ns/net"))
        }

        /// Makes the named namespace `/run/netns/<name>`: a thread of its own unshares a new
        /// network namespace and binds it at the path, so it outlives the thread.
        pub fn create(name: &str) -> Result<Self> {
            let path = format!("/run/netns/{name}");
            std::fs::create_dir_all("/run/netns").context(SystemSnafu {
                what: "making the namespace directory",
            })?;
            File::create(&path).context(SystemSnafu {
                what: "making a namespace's mount point",
            })?;
            let target = path.clone();
            let made = std::thread::spawn(move || -> Result<()> {
                unshare_network()?;
                rustix::mount::mount_bind("/proc/thread-self/ns/net", target.as_str())
                    .map_err(system("binding a network namespace"))
            })
            .join()
            .map_err(|_| {
                ChannelSnafu {
                    reason: "the namespace thread panicked",
                }
                .build()
            })?;
            made?;
            NetNamespace::open(Path::new(&path))
        }

        /// Opens the named namespace, making it where it is not there.
        pub fn open_or_create(name: &str) -> Result<Self> {
            let path = format!("/run/netns/{name}");
            match NetNamespace::open(Path::new(&path)) {
                Ok(ns) if ns.identity != NetNamespace::current()?.identity => Ok(ns),
                _ => NetNamespace::create(name),
            }
        }

        /// Runs `job` on a thread that enters this namespace, and answers what it answers.
        pub fn run<T: Send>(&self, job: impl FnOnce() -> T + Send) -> Result<T> {
            std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        enter(self)?;
                        Ok(job())
                    })
                    .join()
                    .map_err(|_| {
                        ChannelSnafu {
                            reason: "a namespace thread panicked",
                        }
                        .build()
                    })?
            })
        }
    }

    fn enter(namespace: &NetNamespace) -> Result<()> {
        rustix::thread::move_into_link_name_space(
            namespace.fd.as_fd(),
            Some(rustix::thread::LinkNameSpaceType::Network),
        )
        .map_err(system("entering a network namespace"))
    }

    #[allow(unsafe_code)]
    fn unshare_network() -> Result<()> {
        // SAFETY: only the network namespace is unshared, never the descriptor table, so no
        // thread can observe a descriptor of another table.
        unsafe { rustix::thread::unshare_unsafe(rustix::thread::UnshareFlags::NEWNET) }
            .map_err(system("unsharing a network namespace"))
    }

    type Job = Box<dyn FnOnce() + Send>;

    #[derive(Default)]
    struct Pool {
        jobs: VecDeque<Job>,
        threads: usize,
        idle: usize,
    }

    /// The kept threads that work in the hub: each enters the hub once, runs jobs, and returns
    /// nothing to the process's namespace. Up to [`MAX_HUB_THREADS`]; past
    /// [`KEPT_HUB_THREADS`], a thread ends after [`HUB_THREAD_IDLE`] idle.
    pub struct HubThreads {
        hub: Arc<NetNamespace>,
        pool: Arc<(Mutex<Pool>, Condvar)>,
    }

    impl std::fmt::Debug for HubThreads {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("HubThreads")
                .field("hub", &self.hub.identity)
                .finish()
        }
    }

    impl HubThreads {
        /// The threads of `hub`.
        pub fn new(hub: Arc<NetNamespace>) -> Self {
            HubThreads {
                hub,
                pool: Arc::new((Mutex::new(Pool::default()), Condvar::new())),
            }
        }

        /// Runs `job` in the hub and waits for its answer.
        pub fn run<T: Send + 'static>(
            &self,
            job: impl FnOnce() -> T + Send + 'static,
        ) -> Result<T> {
            let (sender, receiver) = std::sync::mpsc::sync_channel(1);
            let job: Job = Box::new(move || {
                let _ = sender.send(job());
            });
            {
                let (lock, wake) = &*self.pool;
                let mut pool = lock.lock();
                pool.jobs.push_back(job);
                if pool.idle == 0 && pool.threads < MAX_HUB_THREADS {
                    pool.threads += 1;
                    self.spawn();
                } else {
                    wake.notify_one();
                }
            }
            receiver.recv().map_err(|_| {
                ChannelSnafu {
                    reason: "a hub thread ended before its answer",
                }
                .build()
            })
        }

        fn spawn(&self) {
            let hub = Arc::clone(&self.hub);
            let pool = Arc::clone(&self.pool);
            std::thread::spawn(move || {
                let (lock, wake) = &*pool;
                if enter(&hub).is_err() {
                    let mut pool = lock.lock();
                    pool.threads -= 1;
                    // The jobs this thread would have run fail when their senders drop.
                    pool.jobs.clear();
                    return;
                }
                let mut pool = lock.lock();
                loop {
                    if let Some(job) = pool.jobs.pop_front() {
                        drop(pool);
                        job();
                        pool = lock.lock();
                        continue;
                    }
                    pool.idle += 1;
                    let started = Instant::now();
                    let timed_out = wake.wait_for(&mut pool, HUB_THREAD_IDLE).timed_out();
                    pool.idle -= 1;
                    if timed_out
                        && pool.jobs.is_empty()
                        && pool.threads > KEPT_HUB_THREADS
                        && started.elapsed() >= HUB_THREAD_IDLE
                    {
                        pool.threads -= 1;
                        return;
                    }
                }
            });
        }
    }

    /// Opens a netlink socket of `protocol` in the calling thread's namespace, with the
    /// receive buffer and the answer timeout of a netfilter socket.
    pub fn netlink_socket(protocol: Protocol) -> Result<OwnedFd> {
        let fd = socket_with(
            AddressFamily::NETLINK,
            SocketType::RAW,
            SocketFlags::CLOEXEC,
            Some(protocol),
        )
        .map_err(system("opening a netlink socket"))?;
        bind(&fd, &SocketAddrNetlink::new(0, 0)).map_err(system("binding a netlink socket"))?;
        if rustix::net::sockopt::set_socket_recv_buffer_size_force(&fd, NETFILTER_RECEIVE_BUFFER)
            .is_err()
        {
            rustix::net::sockopt::set_socket_recv_buffer_size(&fd, NETFILTER_RECEIVE_BUFFER)
                .map_err(system("sizing a netlink socket's buffer"))?;
        }
        rustix::net::sockopt::set_socket_timeout(
            &fd,
            rustix::net::sockopt::Timeout::Recv,
            Some(ANSWER_TIMEOUT),
        )
        .map_err(system("bounding a netlink socket's answers"))?;
        Ok(fd)
    }

    /// Closes a socket the kernel answered with an error on a thread of its own: the close
    /// waits for the namespace's nf_tables lock.
    fn reap(fd: OwnedFd) {
        std::thread::spawn(move || drop(fd));
    }

    type Opener = Box<dyn Fn() -> Result<OwnedFd> + Send>;

    /// A netfilter socket that sends joined batches. A socket the kernel answered with an
    /// error is closed on a reaper thread and a new one made at the next send.
    pub struct NfSocket {
        fd: Option<OwnedFd>,
        open: Opener,
        sequence: u32,
        buffer: Vec<u8>,
    }

    impl std::fmt::Debug for NfSocket {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("NfSocket")
                .field("open", &self.fd.is_some())
                .finish()
        }
    }

    impl NfSocket {
        /// A socket of the calling thread's namespace (the root's policy and claim tables).
        pub fn root() -> Self {
            NfSocket::with_opener(Box::new(|| netlink_socket(rustix::net::netlink::NETFILTER)))
        }

        /// A socket of the hub, opened by path and checked against its identity each time.
        pub fn hub(path: String, identity: NamespaceIdentity) -> Self {
            NfSocket::with_opener(Box::new(move || {
                let hub = NetNamespace::open(Path::new(&path))?;
                ensure!(
                    hub.is(identity),
                    ChannelSnafu {
                        reason: "the hub at its path is another namespace"
                    }
                );
                hub.run(|| netlink_socket(rustix::net::netlink::NETFILTER))?
            }))
        }

        fn with_opener(open: Opener) -> Self {
            NfSocket {
                fd: None,
                open,
                sequence: 0,
                buffer: vec![0; RECEIVE_BYTES],
            }
        }

        fn next(&mut self) -> u32 {
            self.sequence = self.sequence.wrapping_add(1).max(1);
            self.sequence
        }

        fn exchange(
            &mut self,
            transactions: &[Arc<Vec<Vec<u8>>>],
        ) -> std::result::Result<(), BatchError> {
            if self.fd.is_none() {
                self.fd = Some((self.open)().map_err(|e| BatchError::Socket(e.to_string()))?);
            }
            let begin = self.next();
            let mut batch = batch_delimiter(NFNL_MSG_BATCH_BEGIN, begin);
            // Each message's sequence number and the transaction it belongs to.
            let mut owners: Vec<(u32, usize)> = Vec::new();
            for (index, messages) in transactions.iter().enumerate() {
                for message in messages.iter() {
                    let sequence = self.next();
                    let mut message = message.clone();
                    set_sequence(&mut message, sequence);
                    batch.extend_from_slice(&message);
                    owners.push((sequence, index));
                }
            }
            let end = self.next();
            batch.extend_from_slice(&batch_delimiter(NFNL_MSG_BATCH_END, end));
            let Some(fd) = self.fd.as_ref() else {
                return Err(BatchError::Socket("no socket".into()));
            };
            match send(fd, &batch, SendFlags::empty()) {
                Ok(sent) if sent == batch.len() => {}
                Ok(_) => return Err(BatchError::Socket("the kernel took part of a batch".into())),
                Err(errno) => return Err(BatchError::Socket(errno.to_string())),
            }
            let mut pending: std::collections::HashMap<u32, usize> = owners.into_iter().collect();
            let mut refused: Option<(usize, i32)> = None;
            while !pending.is_empty() {
                let read = match recv(fd, &mut self.buffer[..], RecvFlags::empty()) {
                    Ok((read, _)) => read,
                    Err(errno) if errno.raw_os_error() == ENOBUFS => {
                        return Err(BatchError::AcknowledgementsLost);
                    }
                    Err(errno) if errno.raw_os_error() == EAGAIN => {
                        return Err(BatchError::Unanswered);
                    }
                    Err(errno) => return Err(BatchError::Socket(errno.to_string())),
                };
                let Some(messages) = split(&self.buffer[..read]) else {
                    return Err(BatchError::Socket("a malformed answer".into()));
                };
                for message in messages {
                    if message.kind != NLMSG_ERROR {
                        continue;
                    }
                    let Some(owner) = pending.remove(&message.sequence) else {
                        continue;
                    };
                    let errno = error_code(message.payload).unwrap_or(0);
                    if errno != 0 && refused.is_none() {
                        refused = Some((owner, errno));
                    }
                }
                if refused.is_some() {
                    // The kernel aborted the batch; the rest of its answers are not awaited.
                    break;
                }
            }
            match refused {
                None => Ok(()),
                Some((transaction, errno)) => Err(BatchError::Refused {
                    transaction: Some(transaction),
                    errno,
                }),
            }
        }
    }

    impl BatchSender for NfSocket {
        fn send(
            &mut self,
            transactions: &[Arc<Vec<Vec<u8>>>],
        ) -> std::result::Result<(), BatchError> {
            let outcome = self.exchange(transactions);
            if outcome.is_err()
                && let Some(fd) = self.fd.take()
            {
                reap(fd);
            }
            outcome
        }
    }

    /// Sends one transaction alone and waits for it.
    pub fn apply_alone(
        socket: &mut NfSocket,
        transaction: &Transaction,
        what: &'static str,
    ) -> Result<()> {
        let messages = transaction.encode();
        if messages.is_empty() {
            return Ok(());
        }
        socket
            .send(&[Arc::new(messages)])
            .map_err(|error| match error {
                BatchError::Refused { errno, .. } => KernelSnafu { what, errno }.build(),
                BatchError::AcknowledgementsLost => KernelSnafu {
                    what,
                    errno: ENOBUFS,
                }
                .build(),
                BatchError::Unanswered => crate::error::UnansweredSnafu { what }.build(),
                BatchError::Socket(reason) => snafu::IntoError::into_error(
                    SystemSnafu { what },
                    std::io::Error::other(reason),
                ),
            })
    }

    /// A netlink socket for dumps and single requests (ctnetlink, sock_diag).
    pub struct NetlinkQuery {
        fd: OwnedFd,
        sequence: u32,
        buffer: Vec<u8>,
    }

    impl std::fmt::Debug for NetlinkQuery {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("NetlinkQuery").finish()
        }
    }

    impl NetlinkQuery {
        /// A conntrack socket of the calling thread's namespace.
        pub fn conntrack() -> Result<Self> {
            NetlinkQuery::open(rustix::net::netlink::NETFILTER)
        }

        /// A sock_diag socket of the calling thread's namespace.
        pub fn sock_diag() -> Result<Self> {
            NetlinkQuery::open(rustix::net::netlink::SOCK_DIAG)
        }

        fn open(protocol: Protocol) -> Result<Self> {
            Ok(NetlinkQuery {
                fd: netlink_socket(protocol)?,
                sequence: 0,
                buffer: vec![0; RECEIVE_BYTES],
            })
        }

        fn next(&mut self) -> u32 {
            self.sequence = self.sequence.wrapping_add(1).max(1);
            self.sequence
        }

        /// Sends a dump request built for its sequence number and parses each answer.
        pub fn dump<T>(
            &mut self,
            request: impl FnOnce(u32) -> Vec<u8>,
            parse: impl Fn(&[u8]) -> Option<T>,
        ) -> Result<Vec<T>> {
            let sequence = self.next();
            let message = request(sequence);
            send(&self.fd, &message, SendFlags::empty())
                .map_err(system("sending a dump request"))?;
            let mut out = Vec::new();
            loop {
                let (read, _) = recv(&self.fd, &mut self.buffer[..], RecvFlags::empty())
                    .map_err(system("reading a dump"))?;
                let messages = split(&self.buffer[..read]).ok_or_else(|| {
                    ReplySnafu {
                        reason: "a malformed dump",
                    }
                    .build()
                })?;
                for message in messages {
                    if message.sequence != sequence {
                        continue;
                    }
                    match message.kind {
                        NLMSG_DONE => return Ok(out),
                        NLMSG_ERROR => {
                            let errno = error_code(message.payload).unwrap_or(0);
                            if errno == 0 {
                                return Ok(out);
                            }
                            return KernelSnafu {
                                what: "a dump",
                                errno,
                            }
                            .fail();
                        }
                        _ => {
                            if let Some(entry) = parse(message.payload) {
                                out.push(entry);
                            }
                            if message.flags & NLM_F_MULTI == 0 {
                                return Ok(out);
                            }
                        }
                    }
                }
            }
        }

        /// Sends one request built for its sequence number and waits for its acknowledgement;
        /// `ENOENT` (the object is gone already) counts as done.
        pub fn request(
            &mut self,
            request: impl FnOnce(u32) -> Vec<u8>,
            what: &'static str,
        ) -> Result<()> {
            let sequence = self.next();
            let message = request(sequence);
            send(&self.fd, &message, SendFlags::empty()).map_err(system("sending a request"))?;
            loop {
                let (read, _) = recv(&self.fd, &mut self.buffer[..], RecvFlags::empty())
                    .map_err(system("reading an acknowledgement"))?;
                let messages = split(&self.buffer[..read]).ok_or_else(|| {
                    ReplySnafu {
                        reason: "a malformed acknowledgement",
                    }
                    .build()
                })?;
                for message in messages {
                    if message.sequence == sequence && message.kind == NLMSG_ERROR {
                        let errno = error_code(message.payload).unwrap_or(0);
                        if errno == 0 || errno == ENOENT {
                            return Ok(());
                        }
                        return KernelSnafu { what, errno }.fail();
                    }
                }
            }
        }

        /// Dumps a family's conntrack table, whole or by one original source.
        pub fn conntrack_dump(
            &mut self,
            family: Family,
            source: Option<IpAddr>,
        ) -> Result<Vec<CtEntry>> {
            self.dump(
                |sequence| ct_dump_request(family, source, sequence),
                parse_ct_entry,
            )
        }

        /// Deletes conntrack entries; answers how many it deleted.
        pub fn conntrack_delete(&mut self, entries: &[CtEntry]) -> Result<usize> {
            for entry in entries {
                self.request(
                    |sequence| ct_delete_request(entry, sequence),
                    "a conntrack delete",
                )?;
            }
            Ok(entries.len())
        }

        /// Dumps a family's TCP sockets in any state.
        pub fn tcp_sockets(&mut self, family: Family) -> Result<Vec<SockEntry>> {
            self.dump(
                |sequence| sock_dump_request(family, sequence),
                parse_sock_entry,
            )
        }

        /// Destroys a socket (`SOCK_DESTROY`).
        pub fn destroy_socket(&mut self, entry: &SockEntry) -> Result<()> {
            self.request(
                |sequence| sock_destroy_request(entry, sequence),
                "a socket's destroy",
            )
        }
    }

    /// Reads the conntrack table's entries and buckets; `None` where either cannot be read.
    pub fn conntrack_shape() -> (Option<u64>, Option<u64>) {
        let read = |path: &str| {
            std::fs::read_to_string(path)
                .ok()
                .and_then(|text| text.trim().parse::<u64>().ok())
        };
        (
            read("/proc/sys/net/netfilter/nf_conntrack_count"),
            read("/proc/sys/net/netfilter/nf_conntrack_buckets"),
        )
    }

    /// The hub's part of a sweep pass, run on a hub thread: the TCP sockets on the pass's
    /// listener ports, then the conntrack entries of its zones.
    pub fn sweep_hub(pass: &SweepPass) -> Result<()> {
        let mut diag = NetlinkQuery::sock_diag()?;
        for family in [Family::V4, Family::V6] {
            for socket in diag.tcp_sockets(family)? {
                if pass.owns_socket(&socket) {
                    diag.destroy_socket(&socket)?;
                }
            }
        }
        let mut conntrack = NetlinkQuery::conntrack()?;
        for family in [Family::V4, Family::V6] {
            let entries: Vec<CtEntry> = conntrack
                .conntrack_dump(family, None)?
                .into_iter()
                .filter(|entry| pass.owns_hub_entry(entry))
                .collect();
            conntrack.conntrack_delete(&entries)?;
        }
        Ok(())
    }

    /// The root's part of a sweep pass: the conntrack entries from its transit addresses, one
    /// whole dump or a filtered dump per source for IPv4 as the table's shape says, and one
    /// whole dump for IPv6 checked here.
    pub fn sweep_root(pass: &SweepPass) -> Result<()> {
        let mut conntrack = NetlinkQuery::conntrack()?;
        let sources = pass.sources(Family::V4);
        if !sources.is_empty() {
            let (entries, buckets) = conntrack_shape();
            let found = match ipv4_dump_plan(sources.len(), entries, buckets) {
                DumpPlan::Whole => conntrack.conntrack_dump(Family::V4, None)?,
                DumpPlan::PerSource => {
                    let mut all = Vec::new();
                    for source in sources {
                        all.extend(conntrack.conntrack_dump(Family::V4, Some(source))?);
                    }
                    all
                }
            };
            let owned: Vec<CtEntry> = found
                .into_iter()
                .filter(|e| pass.owns_root_entry(e))
                .collect();
            conntrack.conntrack_delete(&owned)?;
        }
        if !pass.sources(Family::V6).is_empty() {
            let owned: Vec<CtEntry> = conntrack
                .conntrack_dump(Family::V6, None)?
                .into_iter()
                .filter(|e| pass.owns_root_entry(e))
                .collect();
            conntrack.conntrack_delete(&owned)?;
        }
        Ok(())
    }

    /// Writes one sysctl under `/proc/sys` of the calling thread's namespace.
    pub fn write_sysctl(sysctl: &Sysctl) -> Result<()> {
        std::fs::write(
            format!("/proc/sys/{}", sysctl.path),
            sysctl.value.as_bytes(),
        )
        .context(SystemSnafu {
            what: "writing a sysctl",
        })
    }

    const TUNSETIFF: u64 = 0x4004_54ca;
    const TUNSETPERSIST: u64 = 0x4004_54cb;
    const TUNSETOFFLOAD: u64 = 0x4004_54d0;
    const TUNSETVNETHDRSZ: u64 = 0x4004_54d8;
    const IFF_TAP: i16 = 0x0002;
    const IFF_NO_PI: i16 = 0x1000;
    const IFF_VNET_HDR: i16 = 0x4000;
    const TUN_F_CSUM: libc::c_ulong = 0x01;
    const TUN_F_TSO4: libc::c_ulong = 0x02;
    const TUN_F_TSO6: libc::c_ulong = 0x04;
    const TUN_F_UFO: libc::c_ulong = 0x10;

    /// Attaches a TUN descriptor to the TAP `name` (made where absent), with the virtio header.
    #[allow(unsafe_code)]
    fn tun_attach(fd: &OwnedFd, name: &IfName) -> Result<()> {
        use std::os::fd::AsRawFd;
        let mut ifreq = [0u8; 40];
        ifreq[..name.as_str().len()].copy_from_slice(name.as_str().as_bytes());
        ifreq[16..18].copy_from_slice(&(IFF_TAP | IFF_NO_PI | IFF_VNET_HDR).to_ne_bytes());
        // SAFETY: `ifreq` is a live 40-byte buffer laid out as `struct ifreq` (the name, then the
        // flags), which `TUNSETIFF` reads and writes and does not keep.
        let result = unsafe { libc::ioctl(fd.as_raw_fd(), TUNSETIFF as _, ifreq.as_mut_ptr()) };
        if result < 0 {
            return Err(snafu::IntoError::into_error(
                SystemSnafu {
                    what: "attaching a TAP",
                },
                std::io::Error::last_os_error(),
            ));
        }
        Ok(())
    }

    /// Makes the TAP survive its descriptor, sets the virtio header's size and the offloads a
    /// VMM's device offers.
    #[allow(unsafe_code)]
    fn tun_configure(fd: &OwnedFd, persist: bool) -> Result<()> {
        use std::os::fd::AsRawFd;
        let raw = fd.as_raw_fd();
        let fail = |what: &'static str| {
            snafu::IntoError::into_error(SystemSnafu { what }, std::io::Error::last_os_error())
        };
        if persist {
            // SAFETY: `TUNSETPERSIST` takes its argument by value.
            let keep: libc::c_ulong = 1;
            // SAFETY: as above, by value.
            if unsafe { libc::ioctl(raw, TUNSETPERSIST as _, keep) } < 0 {
                return Err(fail("keeping a TAP"));
            }
        }
        let size: libc::c_int = VNET_HEADER_BYTES;
        // SAFETY: `TUNSETVNETHDRSZ` reads one int through the pointer, which outlives the call.
        if unsafe { libc::ioctl(raw, TUNSETVNETHDRSZ as _, &size as *const libc::c_int) } < 0 {
            return Err(fail("setting a TAP's virtio header"));
        }
        let offloads = TUN_F_CSUM | TUN_F_TSO4 | TUN_F_TSO6 | TUN_F_UFO;
        // SAFETY: `TUNSETOFFLOAD` takes its argument by value.
        if unsafe { libc::ioctl(raw, TUNSETOFFLOAD as _, offloads) } < 0 {
            return Err(fail("setting a TAP's offloads"));
        }
        Ok(())
    }

    fn open_tun() -> Result<OwnedFd> {
        rustix::fs::open(
            "/dev/net/tun",
            rustix::fs::OFlags::RDWR | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(system("opening /dev/net/tun"))
    }

    impl TapQueue {
        /// Builds a slot's TAP, on a hub thread: asks over rtnetlink that no link has the name
        /// (a missing name resolved through the socket interface would start a module load),
        /// makes the TAP with the virtio header and keeps the descriptor that made it, then sets
        /// its MTU, the gateway MAC and its up state in one request. It holds no address.
        pub fn create(name: &IfName, mtu: u32) -> Result<Self> {
            let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
            match rtnl.link_index(name.as_str()) {
                Err(error) if no_device(&error) => {}
                Ok(_) => {
                    return ChannelSnafu {
                        reason: format!("a link already has the TAP's name {name}"),
                    }
                    .fail();
                }
                Err(error) => return Err(error).context(RtnlSnafu),
            }
            let fd = open_tun()?;
            tun_attach(&fd, name)?;
            tun_configure(&fd, true)?;
            let index = rtnl.link_index(name.as_str()).context(RtnlSnafu)?;
            rtnl.execute(&LinkSetup {
                index,
                mac: Some(GATEWAY_MAC),
                mtu: Some(mtu),
                up: true,
            })
            .context(RtnlSnafu)?;
            Ok(TapQueue {
                fd,
                name: name.clone(),
                index,
            })
        }

        /// Attaches to an adopted slot's TAP again, on a hub thread: the stopping process's exit
        /// closed its queue.
        pub fn attach(name: &IfName) -> Result<Self> {
            let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
            let index = rtnl.link_index(name.as_str()).context(RtnlSnafu)?;
            let fd = open_tun()?;
            tun_attach(&fd, name)?;
            tun_configure(&fd, false)?;
            Ok(TapQueue {
                fd,
                name: name.clone(),
                index,
            })
        }

        /// Drops what waits on the queue, after setting `O_NONBLOCK` again (a recycle).
        pub fn drain(&self) -> Result<usize> {
            let flags =
                rustix::fs::fcntl_getfl(&self.fd).map_err(system("reading a queue's flags"))?;
            rustix::fs::fcntl_setfl(&self.fd, flags | rustix::fs::OFlags::NONBLOCK)
                .map_err(system("setting a queue non-blocking"))?;
            let mut frame = vec![0u8; 65_536 + 64];
            let mut dropped = 0;
            loop {
                match rustix::io::read(&self.fd, &mut frame) {
                    Ok(0) => return Ok(dropped),
                    Ok(_) => dropped += 1,
                    Err(errno) if errno == rustix::io::Errno::AGAIN => return Ok(dropped),
                    Err(errno) => return Err(system("draining a queue")(errno)),
                }
            }
        }

        /// Sets the header size and offloads again (a recycle).
        pub fn reset(&self) -> Result<()> {
            tun_configure(&self.fd, false)
        }

        /// Destroys the TAP, on a hub thread: the link goes, then the queue closes.
        pub fn destroy(self) -> Result<()> {
            let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
            match rtnl.execute(&DeleteLink { index: self.index }) {
                Ok(()) => Ok(()),
                Err(error) if no_device(&error) => Ok(()),
                Err(error) => Err(error).context(RtnlSnafu),
            }
        }
    }

    fn ignore_exists(result: std::result::Result<(), agentrun_rtnl::Error>) -> Result<()> {
        match result {
            Err(error) if exists(&error) => Ok(()),
            other => other.context(RtnlSnafu),
        }
    }

    fn link_named(rtnl: &mut NetlinkSocket, name: &str) -> Result<Option<u32>> {
        match rtnl.link_index(name) {
            Ok(index) => Ok(Some(index)),
            Err(error) if no_device(&error) => Ok(None),
            Err(error) => Err(error).context(RtnlSnafu),
        }
    }

    fn add_addresses(rtnl: &mut NetlinkSocket, addresses: &[PlannedAddress]) -> Result<()> {
        for planned in addresses {
            let Some(index) = link_named(rtnl, &planned.link)? else {
                return ChannelSnafu {
                    reason: format!("the link {} is missing", planned.link),
                }
                .fail();
            };
            ignore_exists(rtnl.execute(&AddressRequest {
                index,
                address: planned.address,
                prefix_len: planned.prefix,
                no_dad: planned.no_dad,
            }))?;
        }
        Ok(())
    }

    fn add_routes(rtnl: &mut NetlinkSocket, routes: &[PlannedRoute]) -> Result<()> {
        for route in routes {
            let Some(index) = link_named(rtnl, &route.link)? else {
                return ChannelSnafu {
                    reason: format!("the link {} is missing", route.link),
                }
                .fail();
            };
            let result = match route.target {
                RouteTarget::Gateway(gateway) => rtnl.execute(&RouteRequest {
                    index,
                    gateway,
                    destination: route.destination,
                }),
                RouteTarget::Device => match route.destination {
                    Some(destination) => rtnl.execute(&DeviceRoute {
                        index,
                        destination,
                        table: None,
                        local: false,
                    }),
                    None => Ok(()),
                },
                RouteTarget::Local(table) => match route.destination {
                    Some(destination) => rtnl.execute(&DeviceRoute {
                        index,
                        destination,
                        table: Some(table),
                        local: true,
                    }),
                    None => Ok(()),
                },
            };
            ignore_exists(result)?;
        }
        Ok(())
    }

    /// Builds the hub at the control process's first start and ensures it at every later start
    /// over what is there: its settings, the uplink, the steer device, the listener addresses,
    /// the routes and the transparent listeners' rule, then its base tables. Every slot's
    /// elements are kept. Answers the hub.
    pub fn ensure_hub(plan: &HubPlan, tables: &HubTables) -> Result<NetNamespace> {
        let hub = NetNamespace::open_or_create(&plan.names.hub())?;
        hub.run(|| plan.hub_sysctls().iter().try_for_each(write_sysctl))??;
        let root_end = plan.root_end();
        let hub_end = IfName::new(UPLINK_HUB)?;
        let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
        if link_named(&mut rtnl, root_end.as_str())?.is_none() {
            use std::os::fd::AsRawFd;
            rtnl.execute(&NewVeth {
                name: &root_end,
                mac: UPLINK_ROOT_MAC,
                mtu: plan.mtu,
                peer: VethPeer {
                    name: &hub_end,
                    mac: UPLINK_HUB_MAC,
                    namespace_fd: Some(hub.fd.as_raw_fd()),
                },
            })
            .context(RtnlSnafu)?;
        }
        for sysctl in plan.root_end_sysctls() {
            write_sysctl(&sysctl)?;
        }
        let (root_addresses, hub_addresses) = plan.uplink_addresses();
        add_addresses(&mut rtnl, &root_addresses)?;
        let (root_neighbours, hub_neighbours) = plan.neighbours();
        for neighbour in &root_neighbours {
            let index = link_named(&mut rtnl, &neighbour.link)?.unwrap_or(0);
            rtnl.execute(&NeighbourRequest {
                index,
                address: neighbour.address,
                link_address: neighbour.mac,
            })
            .context(RtnlSnafu)?;
        }
        let root_index = link_named(&mut rtnl, root_end.as_str())?.unwrap_or(0);
        rtnl.execute(&LinkSetup {
            index: root_index,
            mac: None,
            mtu: Some(plan.mtu),
            up: true,
        })
        .context(RtnlSnafu)?;
        let mtu = plan.mtu;
        let listener_addresses = plan.listener_addresses();
        let hub_routes = plan.hub_routes();
        let rules = plan.tproxy_rules();
        let install = tables.install();
        hub.run(move || -> Result<()> {
            let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
            let lo = link_named(&mut rtnl, LOOPBACK)?.unwrap_or(1);
            rtnl.execute(&LinkSetup {
                index: lo,
                mac: None,
                mtu: None,
                up: true,
            })
            .context(RtnlSnafu)?;
            add_addresses(&mut rtnl, &listener_addresses)?;
            let steer = IfName::new(STEER)?;
            if link_named(&mut rtnl, STEER)?.is_none() {
                rtnl.execute(&NewDummy { name: &steer, mtu })
                    .context(RtnlSnafu)?;
            }
            for name in [UPLINK_HUB, STEER] {
                let index = link_named(&mut rtnl, name)?.unwrap_or(0);
                rtnl.execute(&LinkSetup {
                    index,
                    mac: None,
                    mtu: Some(mtu),
                    up: true,
                })
                .context(RtnlSnafu)?;
            }
            add_addresses(&mut rtnl, &hub_addresses)?;
            for neighbour in &hub_neighbours {
                let index = link_named(&mut rtnl, &neighbour.link)?.unwrap_or(0);
                rtnl.execute(&NeighbourRequest {
                    index,
                    address: neighbour.address,
                    link_address: neighbour.mac,
                })
                .context(RtnlSnafu)?;
            }
            add_routes(&mut rtnl, &hub_routes)?;
            for (v6, mark, table) in rules {
                ignore_exists(rtnl.execute(&FwmarkRule {
                    v6,
                    priority: TPROXY_RULE_PRIORITY,
                    mark,
                    mask: u32::MAX,
                    table,
                }))?;
            }
            let mut nf =
                NfSocket::with_opener(Box::new(|| netlink_socket(rustix::net::netlink::NETFILTER)));
            apply_alone(&mut nf, &install, "the hub's tables")
        })??;
        add_routes(&mut rtnl, &plan.root_routes())?;
        Ok(hub)
    }
}
