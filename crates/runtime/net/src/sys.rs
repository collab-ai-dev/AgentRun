//! The kernel-facing parts: network namespaces and the kept threads that work in the hub, the
//! netfilter socket that sends joined batches, the netlink dumps and deletes of the sweep, the
//! TAP queue a slot holds, sysctl writes, and the hub's build over what is there.
//!
//! The kernel's sockets, namespaces and TUN calls are Linux only; elsewhere every constructor
//! answers a typed `unsupported`. The exchanges over the sockets and the hub threads' pool are
//! portable (re-exported here), so everything that decides is tested on any system.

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

pub use crate::exchange::{NetlinkQuery, NfSocket, apply_alone};
pub use crate::threads::HubThreads;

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
    use crate::plan::{Sysctl, TapSettings};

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
        pub fn create(_name: &IfName, _settings: TapSettings) -> Result<Self> {
            UnsupportedSnafu {
                what: "TAP devices",
            }
            .fail()
        }

        /// Makes a TAP in a namespace of its own: this system has no TUN driver.
        pub fn scratch(_mtu: u32) -> Result<Self> {
            UnsupportedSnafu {
                what: "TAP devices",
            }
            .fail()
        }

        /// Holds a queue taken back from a VMM: this system has no TUN driver.
        pub fn taken_back(_name: &IfName, _index: u32, _fd: std::os::fd::OwnedFd) -> Result<Self> {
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

    /// Sweeps an epoch's sockets: this system has no sock_diag.
    pub fn sweep_epoch_sockets(_marks: Option<(u32, u32)>) -> Result<crate::epoch::Leftover> {
        UnsupportedSnafu { what: "sock_diag" }.fail()
    }

    /// Dumps a set's elements: this system has no nf_tables.
    pub fn set_elements(
        _table: &crate::nft::model::TableRef,
        _set: &str,
    ) -> Result<Vec<crate::nft::model::DumpedElement>> {
        UnsupportedSnafu { what: "nf_tables" }.fail()
    }

    /// Looks one element of a set up: this system has no nf_tables.
    pub fn set_element(
        _table: &crate::nft::model::TableRef,
        _set: &str,
        _key: &[u8],
    ) -> Result<Option<crate::nft::model::DumpedElement>> {
        UnsupportedSnafu { what: "nf_tables" }.fail()
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::File;
    use std::os::fd::{AsFd, OwnedFd};
    use std::path::Path;
    use std::sync::Arc;

    use agentrun_rtnl::{Datagrams, NeighbourRequest, NetlinkSocket};
    use rustix::net::netlink::SocketAddrNetlink;
    use rustix::net::sockopt::{set_socket_send_buffer_size, set_socket_send_buffer_size_force};
    use rustix::net::{
        AddressFamily, Protocol, RecvFlags, SendFlags, SocketFlags, SocketType, bind, recv, send,
        socket_with,
    };
    use snafu::{ResultExt, ensure};

    use super::{
        ANSWER_TIMEOUT, NETFILTER_RECEIVE_BUFFER, NetNamespace, TapQueue, VNET_HEADER_BYTES,
    };
    use crate::admission::NamespaceIdentity;
    use crate::conntrack::{IPPROTO_TCP, SockEntry, sock_destroy_request};
    use crate::error::{ChannelSnafu, NetError, Result, RtnlSnafu, SettingSnafu, SystemSnafu};
    use crate::exchange::{
        EOPNOTSUPP, NetlinkQuery, NfSocket, Socket, add_addresses, add_routes, apply_alone,
        ignore_exists, link_named, purge_hub_conntrack, sweep_hub_conntrack, sweep_hub_sockets,
    };
    use crate::hub::{GATEWAY_MAC, HubTables, UPLINK_HUB_MAC, UPLINK_ROOT_MAC};
    use crate::links::{
        DeleteLink, DeleteMulticastRoute, FwmarkRule, LinkSetup, NewDummy, NewVeth, NoQueue,
        VethPeer, no_device, no_route,
    };
    use crate::names::{IfName, LOOPBACK, STEER, UPLINK_HUB};
    use crate::plan::{HubPlan, Sysctl, TPROXY_RULE_PRIORITY, TapSettings};
    use crate::sweep::{Purge, Purged, Refusal, SweepPass};
    use crate::threads::HubThreads;

    /// The name of a scratch TAP, alone in its namespace.
    const SCRATCH_TAP: &str = "scratch0";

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

    /// A netlink socket of the kernel as the exchanges' datagrams.
    struct NetlinkFd(OwnedFd);

    impl Datagrams for NetlinkFd {
        /// A message past the socket's send buffer is refused whole, and a batch cannot go in
        /// parts: the buffer grows to the batch, which goes once more.
        fn send(&mut self, message: &[u8]) -> std::io::Result<usize> {
            match send(&self.0, message, SendFlags::empty()) {
                Err(rustix::io::Errno::MSGSIZE) => {
                    // The kernel doubles the size it is given, which covers its own overhead.
                    if set_socket_send_buffer_size_force(&self.0, message.len()).is_err() {
                        set_socket_send_buffer_size(&self.0, message.len())?;
                    }
                    send(&self.0, message, SendFlags::empty())
                }
                sent => sent,
            }
            .map_err(std::io::Error::from)
        }

        fn receive(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            recv(&self.0, buffer, RecvFlags::empty())
                .map(|(read, _)| read)
                .map_err(std::io::Error::from)
        }
    }

    fn netfilter() -> Result<Socket> {
        Ok(Box::new(NetlinkFd(netlink_socket(
            rustix::net::netlink::NETFILTER,
        )?)))
    }

    impl NfSocket {
        /// A socket of the calling thread's namespace (the root's policy and claim tables).
        pub fn root() -> Self {
            NfSocket::with_opener(Box::new(netfilter))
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
                hub.run(netfilter)?
            }))
        }
    }

    impl NetlinkQuery {
        /// A conntrack socket of the calling thread's namespace.
        pub fn conntrack() -> Result<Self> {
            Ok(NetlinkQuery::over(netfilter()?))
        }

        /// A sock_diag socket of the calling thread's namespace.
        pub fn sock_diag() -> Result<Self> {
            Ok(NetlinkQuery::over(Box::new(NetlinkFd(netlink_socket(
                rustix::net::netlink::SOCK_DIAG,
            )?))))
        }
    }

    impl HubThreads {
        /// The threads of `hub`: each enters it before its first job.
        pub fn new(hub: Arc<NetNamespace>) -> Self {
            HubThreads::with_entry(Arc::new(move || enter(&hub)))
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

    /// Has the kernel load connection tracking where it is not loaded: its settings do not exist
    /// before.
    pub fn load_conntrack() -> Result<()> {
        NetlinkQuery::conntrack()?.conntrack_fill().map(drop)
    }

    /// The conntrack entries of the calling thread's namespace.
    pub fn conntrack_entries() -> Option<u64> {
        std::fs::read_to_string("/proc/sys/net/netfilter/nf_conntrack_count")
            .ok()
            .and_then(|text| text.trim().parse().ok())
    }

    /// A sweep pass, over the hub's sockets `diag` and `conntrack`: the TCP
    /// sockets on the pass's listener ports, then the conntrack entries of its zones. Answers
    /// what the kernel refused.
    pub fn sweep_hub(
        diag: &mut NetlinkQuery,
        conntrack: &mut NetlinkQuery,
        pass: &SweepPass,
    ) -> Result<Vec<Refusal>> {
        let mut refused = sweep_hub_sockets(diag, pass)?;
        refused.extend(sweep_hub_conntrack(conntrack, pass)?);
        Ok(refused)
    }

    /// Whether this kernel destroys a socket when asked (`CONFIG_INET_DIAG_DESTROY`): asked for
    /// one that cannot be there, one that does says it is not.
    pub fn destroys_sockets() -> Result<bool> {
        let nobody = SockEntry {
            family: agentrun_network_policy::Family::V4,
            protocol: IPPROTO_TCP,
            state: 0,
            local: std::net::Ipv4Addr::UNSPECIFIED.into(),
            local_port: 0,
            remote: std::net::Ipv4Addr::UNSPECIFIED.into(),
            remote_port: 0,
            id: [0; 48],
        };
        let asked = NetlinkQuery::sock_diag()?.delete_all(
            &[nobody],
            sock_destroy_request,
            "a socket's destroy",
        );
        match asked {
            Ok(_) => Ok(true),
            Err(NetError::Kernel {
                errno: EOPNOTSUPP, ..
            }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// The calling thread's namespace's part of an epoch's proof: its TCP connections of
    /// `marks` destroyed, then what of them is left.
    pub fn sweep_epoch_sockets(marks: Option<(u32, u32)>) -> Result<crate::epoch::Leftover> {
        let mut query = NetlinkQuery::sock_diag()?;
        crate::epoch::sweep_epoch(&mut crate::epoch::DiagSockets {
            query: &mut query,
            marks,
        })
    }

    /// The elements of `set` in `table` of the calling thread's namespace, with their
    /// comments: one netlink dump.
    pub fn set_elements(
        table: &crate::nft::model::TableRef,
        set: &str,
    ) -> Result<Vec<crate::nft::model::DumpedElement>> {
        let mut query = NetlinkQuery::over(netfilter()?);
        let answers = query.dump(
            |sequence| crate::nft::model::elements_request(table, set, sequence),
            crate::nft::model::parse_elements,
        )?;
        Ok(answers.into_iter().flatten().collect())
    }

    /// The element of `set` in `table` of the calling thread's namespace whose key is `key`,
    /// with its comment: the kernel looks it up, however many the set holds.
    pub fn set_element(
        table: &crate::nft::model::TableRef,
        set: &str,
        key: &[u8],
    ) -> Result<Option<crate::nft::model::DumpedElement>> {
        NetlinkQuery::over(netfilter()?).element(table, set, key)
    }

    /// The purge at start, run on a hub thread.
    pub fn purge_hub(purge: &Purge) -> Result<Purged> {
        purge_hub_conntrack(&mut NetlinkQuery::conntrack()?, purge)
    }

    /// Writes one sysctl under `/proc/sys` of the calling thread's namespace.
    pub fn write_sysctl(sysctl: &Sysctl) -> Result<()> {
        std::fs::write(
            format!("/proc/sys/{}", sysctl.path),
            sysctl.value.as_bytes(),
        )
        .context(SettingSnafu {
            path: &sysctl.path,
            value: &sysctl.value,
        })
    }

    /// Whether this kernel runs IPv6: one booted with `ipv6.disable=1` has none of its settings.
    pub fn kernel_has_ipv6() -> bool {
        std::path::Path::new("/proc/sys/net/ipv6").exists()
    }

    const TUNSETIFF: u64 = 0x4004_54ca;
    const TUNSETPERSIST: u64 = 0x4004_54cb;
    const TUNSETOFFLOAD: u64 = 0x4004_54d0;
    const TUNSETVNETHDRSZ: u64 = 0x4004_54d8;
    const TUNGETIFF: u64 = 0x8004_54d2;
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

    /// The name and flags of the TAP a TUN descriptor is attached to, read back from the kernel.
    #[allow(unsafe_code)]
    fn tun_name(fd: &OwnedFd) -> Result<(String, i16)> {
        use std::os::fd::AsRawFd;
        let mut ifreq = [0u8; 40];
        // SAFETY: `ifreq` is a live 40-byte buffer laid out as `struct ifreq`, which `TUNGETIFF`
        // fills with the name and the flags and does not keep.
        let result = unsafe { libc::ioctl(fd.as_raw_fd(), TUNGETIFF as _, ifreq.as_mut_ptr()) };
        if result < 0 {
            return Err(snafu::IntoError::into_error(
                SystemSnafu {
                    what: "reading a TUN descriptor's TAP",
                },
                std::io::Error::last_os_error(),
            ));
        }
        let end = ifreq[..16].iter().position(|byte| *byte == 0).unwrap_or(16);
        let name = String::from_utf8_lossy(&ifreq[..end]).into_owned();
        Ok((name, i16::from_ne_bytes([ifreq[16], ifreq[17]])))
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
        /// makes the TAP with the virtio header and keeps the descriptor that made it, gives it no
        /// queue discipline, then sets its MTU, the gateway MAC and its up state in one request and
        /// takes the multicast route from it where `settings` says so. It holds no address.
        pub fn create(name: &IfName, settings: TapSettings) -> Result<Self> {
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
            rtnl.execute(&NoQueue { index }).context(RtnlSnafu)?;
            rtnl.execute(&LinkSetup {
                index,
                mac: Some(GATEWAY_MAC),
                mtu: Some(settings.mtu),
                up: true,
            })
            .context(RtnlSnafu)?;
            if settings.without_multicast_route {
                match rtnl.execute(&DeleteMulticastRoute { index }) {
                    Err(error) if !no_route(&error) => return Err(error).context(RtnlSnafu),
                    _ => {}
                }
            }
            Ok(TapQueue {
                fd,
                name: name.clone(),
                index,
            })
        }

        /// Makes a TAP, as [`TapQueue::create`] does, in a network namespace of its own that no
        /// path names: a thread unshares it and makes the TAP there. The queue holds the
        /// namespace, so the TAP and its namespace go when the last copy of the queue closes. For
        /// a proof that needs a queue and must touch no namespace of the node.
        pub fn scratch(mtu: u32) -> Result<Self> {
            let name = IfName::new(SCRATCH_TAP)?;
            std::thread::spawn(move || -> Result<Self> {
                unshare_network()?;
                TapQueue::create(&name, TapSettings::alone(mtu))
            })
            .join()
            .map_err(|_| {
                ChannelSnafu {
                    reason: "the scratch TAP's thread panicked",
                }
                .build()
            })?
        }

        /// Attaches to an adopted slot's TAP again, on a hub thread: the stopping process's exit
        /// closed its queue.
        pub fn attach(name: &IfName) -> Result<Self> {
            let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
            let index = rtnl.link_index(name.as_str()).context(RtnlSnafu)?;
            let fd = open_tun()?;
            tun_attach(&fd, name)?;
            tun_configure(&fd, false)?;
            // The link has its carrier again once the kernel's link watch came to it, which beside
            // many new links takes seconds, and passes nothing before. The question about one link
            // by its name has the kernel come to it first.
            let attached = rtnl.link_index(name.as_str()).context(RtnlSnafu)?;
            ensure!(
                attached == index,
                ChannelSnafu {
                    reason: format!("the TAP {name} was replaced while its queue was attached"),
                }
            );
            Ok(TapQueue {
                fd,
                name: name.clone(),
                index,
            })
        }

        /// Holds a copy of the queue of the TAP `name` (of `index`) taken back from the VMM it
        /// was lent to: no attach, since the VMM's copy keeps the queue attached. The kernel reads
        /// the copy's TAP back from the descriptor; a copy of another TAP is refused.
        pub fn taken_back(name: &IfName, index: u32, fd: OwnedFd) -> Result<Self> {
            let (attached, flags) = tun_name(&fd)?;
            ensure!(
                attached == name.as_str() && flags & IFF_TAP != 0,
                ChannelSnafu {
                    reason: format!(
                        "the queue taken back is of `{attached}`, not of the TAP {name}"
                    ),
                }
            );
            Ok(TapQueue {
                fd,
                name: name.clone(),
                index,
            })
        }

        /// The index of a held slot's TAP, found by its name with nothing attached, on a hub
        /// thread: a TAP has one queue, attached to one open file at a time, and a VMM that
        /// outlived the restart may still hold it.
        pub fn find(name: &IfName) -> Result<u32> {
            let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
            rtnl.link_index(name.as_str()).context(RtnlSnafu)
        }

        /// Destroys the TAP of `index` with no queue attached, on a hub thread.
        pub fn destroy_index(index: u32) -> Result<()> {
            let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
            match rtnl.execute(&DeleteLink { index }) {
                Ok(()) => Ok(()),
                Err(error) if no_device(&error) => Ok(()),
                Err(error) => Err(error).context(RtnlSnafu),
            }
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
            TapQueue::destroy_index(self.index)
        }
    }

    /// Builds the hub at the control process's first start and ensures it at every later start
    /// over what is there: its settings, the uplink, the steer device, the listener addresses,
    /// the routes and the transparent listeners' rule, then its base tables. Every slot's
    /// elements are kept. Answers the hub.
    pub fn ensure_hub(plan: &HubPlan, tables: &HubTables) -> Result<NetNamespace> {
        let kernel_ipv6 = kernel_has_ipv6();
        plan.check_kernel(kernel_ipv6)?;
        let hub = NetNamespace::open_or_create(&plan.names.hub())?;
        hub.run(|| {
            plan.hub_sysctls(kernel_ipv6)
                .iter()
                .try_for_each(write_sysctl)
        })??;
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
        for sysctl in plan.root_end_sysctls(kernel_ipv6) {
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
        let conntrack = plan.conntrack_sysctls();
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
            let mut nf = NfSocket::with_opener(Box::new(netfilter));
            apply_alone(&mut nf, &install, "the hub's tables")?;
            conntrack.iter().try_for_each(write_sysctl)
        })??;
        // The root end came up while its peer was down, and the kernel keeps its queue shut until
        // its link watch comes to it: a second or more beside many new links. Both ends are up
        // now, and a queue discipline set on it opens the queue at once.
        rtnl.execute(&NoQueue { index: root_index })
            .context(RtnlSnafu)?;
        add_routes(&mut rtnl, &plan.root_routes())?;
        Ok(hub)
    }
}
