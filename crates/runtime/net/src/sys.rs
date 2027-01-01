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

/// The most frames one drain of a queue drops: a TAP's queue holds 1,000.
pub const DRAINED_MOST: usize = 4_096;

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

    /// Lists the host's tables: this system has no nf_tables.
    pub fn host_tables() -> Result<Vec<(String, Option<String>)>> {
        UnsupportedSnafu { what: "nf_tables" }.fail()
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

    use agentrun_network_policy::Family;
    use agentrun_rtnl::{Datagrams, NeighbourRequest, NetlinkSocket};
    use rustix::net::netlink::SocketAddrNetlink;
    use rustix::net::sockopt::{set_socket_send_buffer_size, set_socket_send_buffer_size_force};
    use rustix::net::{
        AddressFamily, Protocol, RecvFlags, SendFlags, SocketFlags, SocketType, bind, recv, send,
        socket_with,
    };
    use snafu::{ResultExt, ensure};

    use super::{
        ANSWER_TIMEOUT, DRAINED_MOST, NETFILTER_RECEIVE_BUFFER, NetNamespace, TapQueue,
        VNET_HEADER_BYTES,
    };
    use crate::admission::NamespaceIdentity;
    use crate::conntrack::{IPPROTO_TCP, SockEntry, sock_destroy_request};
    use crate::error::{ChannelSnafu, NetError, Result, RtnlSnafu, SettingSnafu, SystemSnafu};
    use crate::exchange::{
        EOPNOTSUPP, NetlinkQuery, NfSocket, Socket, add_addresses, add_routes, apply_alone,
        ignore_exists, link_made, link_named, purge_hub_conntrack, purge_hub_sockets,
        sweep_hub_conntrack, sweep_hub_sockets,
    };
    use crate::hub::{GATEWAY_MAC, HubTables, UPLINK_HUB_MAC, UPLINK_ROOT_MAC};
    use crate::links::{
        DeleteLink, DeleteMulticastRoute, FwmarkRule, LinkSetup, NewDummy, NewVeth, NoQueue,
        VethPeer, no_address, no_device, no_route,
    };
    use crate::names::{IfName, LOOPBACK, STEER, UPLINK_HUB};
    use crate::namespace::{Found, Step, step};
    use crate::plan::{
        HubPlan, PlannedAddress, PlannedRoute, Sysctl, TPROXY_RULE_PRIORITY, TapSettings,
    };
    use crate::routes::{
        DeleteAddress, DeleteRoute, HostRoute, RoutesBeside, address_dump_request,
        earlier_addresses, earlier_routes, judge_routes, parse_address, parse_route,
        route_dump_request,
    };
    use crate::sweep::{Purge, Purged, SweepPass, SweptHub};
    use crate::tables::{
        DroppingChain, chain_dump_request, parse_dropping_chain, parse_table, rule_dump_request,
        rule_names, table_dump_request,
    };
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

        /// Makes the named namespace `/run/netns/<name>`, whose name is free: a thread of its own
        /// unshares a new network namespace and binds it at the path, so it outlives the thread.
        /// What fails leaves no name.
        pub fn create(name: &str) -> Result<Self> {
            let path = format!("{NAMESPACES}/{name}");
            std::fs::create_dir_all(NAMESPACES).context(SystemSnafu {
                what: "making the namespace directory",
            })?;
            File::create_new(&path).context(SystemSnafu {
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
            })
            .flatten()
            .and_then(|()| NetNamespace::open(Path::new(&path)));
            made.inspect_err(|_| remove_name(&path))
        }

        /// Makes a namespace that no path names: it goes with the last descriptor, thread and
        /// socket of it.
        pub fn scratch() -> Result<Self> {
            std::thread::spawn(|| {
                unshare_network()?;
                NetNamespace::current()
            })
            .join()
            .map_err(|_| {
                ChannelSnafu {
                    reason: "the namespace thread panicked",
                }
                .build()
            })?
        }

        /// Opens the named namespace, making it where it is not there. The directory is locked
        /// meanwhile, as `ip netns` locks it: an unbound file is one whose maker is gone, and not
        /// one that another start is about to bind. A name that cannot be looked at refuses: the
        /// guests that run may be in it, and another under its name would hide it.
        pub fn open_or_create(name: &str) -> Result<Self> {
            std::fs::create_dir_all(NAMESPACES).context(SystemSnafu {
                what: "making the namespace directory",
            })?;
            let directory = File::open(NAMESPACES).context(SystemSnafu {
                what: "opening the namespace directory",
            })?;
            rustix::fs::flock(&directory, rustix::fs::FlockOperation::LockExclusive)
                .map_err(system("locking the namespace directory"))?;
            let path = format!("{NAMESPACES}/{name}");
            match step(found_at(Path::new(&path))?) {
                Step::Open => NetNamespace::open(Path::new(&path)),
                Step::Make { removes } => {
                    if removes {
                        tracing::warn!(
                            path,
                            "a namespace's file is there with none bound over it: its maker ended meanwhile, and it is made again"
                        );
                        std::fs::remove_file(&path).context(SystemSnafu {
                            what: "removing an unbound namespace file",
                        })?;
                    }
                    NetNamespace::create(name)
                }
                Step::Refuse(reason) => ChannelSnafu {
                    reason: format!("{path} does not serve as the node's: {reason}"),
                }
                .fail(),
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

    /// The directory of the named network namespaces.
    const NAMESPACES: &str = "/run/netns";

    /// The type of the file system that every namespace's file is of (`NSFS_MAGIC`).
    const NAMESPACE_FILES: u32 = 0x6e73_6673;

    /// What stands at `path`.
    fn found_at(path: &Path) -> Result<Found> {
        let what = "looking at a namespace's name";
        let about = match std::fs::symlink_metadata(path) {
            Ok(about) => about,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Found::Missing);
            }
            Err(error) => return Err(error).context(SystemSnafu { what }),
        };
        let kind = rustix::fs::statfs(path).map_err(system(what))?.f_type;
        if kind as u32 == NAMESPACE_FILES {
            let is_own = NetNamespace::open(path)?.is(NetNamespace::current()?.identity);
            return Ok(Found::Namespace { is_own });
        }
        let is_empty_file = about.is_file() && about.len() == 0;
        Ok(if is_empty_file {
            Found::Unbound
        } else {
            Found::Other
        })
    }

    /// Takes a namespace's name away: what is bound there first, which its removal would leave.
    fn remove_name(path: &str) {
        let _ = rustix::mount::unmount(path, rustix::mount::UnmountFlags::DETACH);
        if let Err(error) = std::fs::remove_file(path) {
            tracing::warn!(path, %error, "the file of a namespace that was not made stays");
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
    /// sockets on the pass's listener ports, then the conntrack entries of its zones.
    pub fn sweep_hub(
        diag: &mut NetlinkQuery,
        conntrack: &mut NetlinkQuery,
        pass: &SweepPass,
    ) -> Result<SweptHub> {
        let mut refused = sweep_hub_sockets(diag, pass)?;
        let swept = sweep_hub_conntrack(conntrack, pass)?;
        refused.extend(swept.refused);
        Ok(SweptHub { refused, ..swept })
    }

    /// Whether this kernel destroys a socket when asked (`CONFIG_INET_DIAG_DESTROY`): asked for
    /// one that cannot be there, one that does says it is not.
    pub fn destroys_sockets() -> Result<bool> {
        let nobody = SockEntry {
            family: Family::V4,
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

    /// The purge at start, run on a hub thread: the sockets first, whose packets would make the
    /// entries again.
    pub fn purge_hub(purge: &Purge) -> Result<Purged> {
        let mut sockets = purge_hub_sockets(&mut NetlinkQuery::sock_diag()?, purge)?;
        let entries = purge_hub_conntrack(&mut NetlinkQuery::conntrack()?, purge)?;
        sockets.refused.extend(entries.refused);
        Ok(Purged {
            deleted: entries.deleted,
            onward: entries.onward,
            ..sockets
        })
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
    const IFF_TAP: u16 = 0x0002;
    const IFF_NO_PI: u16 = 0x1000;
    const IFF_VNET_HDR: u16 = 0x4000;
    /// The TAP is made by this call: refused with `EBUSY` where one of its name is there.
    const IFF_TUN_EXCL: u16 = 0x8000;
    const TUN_F_CSUM: libc::c_ulong = 0x01;
    const TUN_F_TSO4: libc::c_ulong = 0x02;
    const TUN_F_TSO6: libc::c_ulong = 0x04;
    const TUN_F_UFO: libc::c_ulong = 0x10;

    /// Attaches a TUN descriptor to the TAP `name`, with the virtio header: made by this call
    /// where `is_new`, and made where absent otherwise.
    #[allow(unsafe_code)]
    fn tun_attach(fd: &OwnedFd, name: &IfName, is_new: bool) -> Result<()> {
        use std::os::fd::AsRawFd;
        let mut ifreq = [0u8; 40];
        ifreq[..name.as_str().len()].copy_from_slice(name.as_str().as_bytes());
        let exclusive = if is_new { IFF_TUN_EXCL } else { 0 };
        let flags = IFF_TAP | IFF_NO_PI | IFF_VNET_HDR | exclusive;
        ifreq[16..18].copy_from_slice(&flags.to_ne_bytes());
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
    fn tun_name(fd: &OwnedFd) -> Result<(String, u16)> {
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
        Ok((name, u16::from_ne_bytes([ifreq[16], ifreq[17]])))
    }

    fn tun_failed(what: &'static str) -> NetError {
        snafu::IntoError::into_error(SystemSnafu { what }, std::io::Error::last_os_error())
    }

    /// Makes the TAP survive its descriptor.
    #[allow(unsafe_code)]
    fn tun_persist(fd: &OwnedFd) -> Result<()> {
        use std::os::fd::AsRawFd;
        let keep: libc::c_ulong = 1;
        // SAFETY: `TUNSETPERSIST` takes its argument by value.
        if unsafe { libc::ioctl(fd.as_raw_fd(), TUNSETPERSIST as _, keep) } < 0 {
            return Err(tun_failed("keeping a TAP"));
        }
        Ok(())
    }

    /// Sets the virtio header's size and the offloads a VMM's device offers.
    #[allow(unsafe_code)]
    fn tun_configure(fd: &OwnedFd) -> Result<()> {
        use std::os::fd::AsRawFd;
        let raw = fd.as_raw_fd();
        let size: libc::c_int = VNET_HEADER_BYTES;
        // SAFETY: `TUNSETVNETHDRSZ` reads one int through the pointer, which outlives the call.
        if unsafe { libc::ioctl(raw, TUNSETVNETHDRSZ as _, &size as *const libc::c_int) } < 0 {
            return Err(tun_failed("setting a TAP's virtio header"));
        }
        let offloads = TUN_F_CSUM | TUN_F_TSO4 | TUN_F_TSO6 | TUN_F_UFO;
        // SAFETY: `TUNSETOFFLOAD` takes its argument by value.
        if unsafe { libc::ioctl(raw, TUNSETOFFLOAD as _, offloads) } < 0 {
            return Err(tun_failed("setting a TAP's offloads"));
        }
        Ok(())
    }

    fn open_tun() -> Result<OwnedFd> {
        rustix::fs::open(
            "/dev/net/tun",
            rustix::fs::OFlags::RDWR | rustix::fs::OFlags::CLOEXEC | rustix::fs::OFlags::NONBLOCK,
            rustix::fs::Mode::empty(),
        )
        .map_err(system("opening /dev/net/tun"))
    }

    impl TapQueue {
        /// Builds a slot's TAP, on a hub thread: makes it with the virtio header, refused where a
        /// link has the name, and keeps the descriptor that made it; gives it no queue discipline,
        /// then sets its MTU, the gateway MAC and its up state in one request and takes the
        /// multicast route from it where `settings` says so. It holds no address. Only then is it
        /// made to stay: what fails before leaves no TAP, since the descriptor closes.
        pub fn create(name: &IfName, settings: TapSettings) -> Result<Self> {
            let fd = open_tun()?;
            tun_attach(&fd, name, true)?;
            tun_configure(&fd)?;
            let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
            let index = rtnl.index_of(name.as_str()).context(RtnlSnafu)?;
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
            tun_persist(&fd)?;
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
            tun_attach(&fd, name, false)?;
            tun_configure(&fd)?;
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

        /// Destroys the TAP `name`, on a hub thread; none is there is the same.
        pub fn destroy_named(name: &IfName) -> Result<()> {
            let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
            match rtnl.link_index(name.as_str()) {
                Ok(index) => TapQueue::destroy_index(index),
                Err(error) if no_device(&error) => Ok(()),
                Err(error) => Err(error).context(RtnlSnafu),
            }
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

        /// Drops what waits on the queue, after setting `O_NONBLOCK` again: before a VMM is lent
        /// it, and at a recycle. At most [`DRAINED_MOST`] frames: a queue holds fewer, and one that
        /// fills as fast as it is read is not waited for.
        pub fn drain(&self) -> Result<usize> {
            let flags =
                rustix::fs::fcntl_getfl(&self.fd).map_err(system("reading a queue's flags"))?;
            rustix::fs::fcntl_setfl(&self.fd, flags | rustix::fs::OFlags::NONBLOCK)
                .map_err(system("setting a queue non-blocking"))?;
            let mut frame = vec![0u8; 65_536 + 64];
            for dropped in 0..DRAINED_MOST {
                match rustix::io::read(&self.fd, &mut frame) {
                    Ok(0) => return Ok(dropped),
                    Ok(_) => {}
                    Err(errno) if errno == rustix::io::Errno::AGAIN => return Ok(dropped),
                    Err(errno) => return Err(system("draining a queue")(errno)),
                }
            }
            Ok(DRAINED_MOST)
        }

        /// Sets the header size and offloads again (a recycle).
        pub fn reset(&self) -> Result<()> {
            tun_configure(&self.fd)
        }

        /// Destroys the TAP, on a hub thread: the link goes, then the queue closes.
        pub fn destroy(self) -> Result<()> {
            TapQueue::destroy_index(self.index)
        }
    }

    /// Builds the hub at the control process's first start and ensures it at every later start
    /// over what is there: its settings, the uplink, the steer device, the listener addresses,
    /// the routes and the transparent listeners' rule, then its base tables. Every slot's
    /// elements are kept. What an earlier configuration put on the node's own links goes, but for
    /// its routes in the host's namespace ([`routes_beside`] names those). Answers the hub.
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
        let has_hub_end = hub.run(|| -> Result<bool> {
            let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
            Ok(link_named(&mut rtnl, UPLINK_HUB)?.is_some())
        })??;
        let stands = match link_named(&mut rtnl, root_end.as_str())? {
            // Its other end is in a hub whose name is gone: no guest reaches it, and nothing
            // joins the two again.
            Some(index) if !has_hub_end => {
                tracing::warn!(link = %root_end, "the uplink leads to an earlier hub, which has no name any more: it is made again");
                TapQueue::destroy_index(index)?;
                false
            }
            found => found.is_some(),
        };
        if !stands {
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
            let index = link_made(&mut rtnl, &neighbour.link)?;
            rtnl.execute(&NeighbourRequest {
                index,
                address: neighbour.address,
                link_address: neighbour.mac,
            })
            .context(RtnlSnafu)?;
        }
        let root_index = link_made(&mut rtnl, root_end.as_str())?;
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
            let lo = link_made(&mut rtnl, LOOPBACK)?;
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
                let index = link_made(&mut rtnl, name)?;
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
                let index = link_made(&mut rtnl, &neighbour.link)?;
                rtnl.execute(&NeighbourRequest {
                    index,
                    address: neighbour.address,
                    link_address: neighbour.mac,
                })
                .context(RtnlSnafu)?;
            }
            add_routes(&mut rtnl, &hub_routes, true)?;
            // After the default routes lead to the address of now.
            let own = [UPLINK_HUB, STEER];
            drop_earlier_addresses(&mut rtnl, &own, &hub_addresses, kernel_ipv6)?;
            drop_earlier_routes(&mut rtnl, &own, &hub_routes, kernel_ipv6)?;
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
        // Beside the host's own routes: one of another's to the same pool is kept, and the look at
        // the host's routes that follows names it.
        add_routes(&mut rtnl, &plan.root_routes(), false)?;
        drop_earlier_addresses(
            &mut rtnl,
            &[root_end.as_str()],
            &root_addresses,
            kernel_ipv6,
        )?;
        Ok(hub)
    }

    /// Reads what `request` asks of each family out of the calling thread's namespace.
    fn dump_families<T>(
        ipv6: bool,
        request: impl Fn(Family, u32) -> Vec<u8>,
        parse: impl Fn(&[u8]) -> Option<T>,
    ) -> Result<Vec<T>> {
        let socket = agentrun_rtnl::KernelSocket::open().context(RtnlSnafu)?;
        let mut query = NetlinkQuery::over(Box::new(socket));
        let mut found = Vec::new();
        for family in [Some(Family::V4), ipv6.then_some(Family::V6)]
            .into_iter()
            .flatten()
        {
            found.extend(query.dump(|sequence| request(family, sequence), &parse)?);
        }
        Ok(found)
    }

    /// The index and the name of each of the node's own links `names`.
    fn own_links<'n>(rtnl: &mut NetlinkSocket, names: &[&'n str]) -> Result<Vec<(u32, &'n str)>> {
        names
            .iter()
            .map(|name| Ok((link_made(rtnl, name)?, *name)))
            .collect()
    }

    /// Removes from the node's own links `links` the addresses that are not `planned`.
    fn drop_earlier_addresses(
        rtnl: &mut NetlinkSocket,
        links: &[&str],
        planned: &[PlannedAddress],
        ipv6: bool,
    ) -> Result<()> {
        let own = own_links(rtnl, links)?;
        let found = dump_families(ipv6, address_dump_request, parse_address)?;
        for held in earlier_addresses(&found, &own, planned) {
            match rtnl.execute(&DeleteAddress(held)) {
                Err(error) if !no_address(&error) => return Err(error).context(RtnlSnafu),
                _ => tracing::info!(
                    address = %held.address,
                    prefix = held.prefix,
                    ?links,
                    "an address of an earlier configuration is removed from the node's uplink"
                ),
            }
        }
        Ok(())
    }

    /// Removes the routes over the node's own links `links` that are not `planned`.
    fn drop_earlier_routes(
        rtnl: &mut NetlinkSocket,
        links: &[&str],
        planned: &[PlannedRoute],
        ipv6: bool,
    ) -> Result<()> {
        let own = own_links(rtnl, links)?;
        let found = dump_families(ipv6, route_dump_request, parse_route)?;
        let earlier = earlier_routes(&found, &own, planned);
        for route in &earlier {
            tracing::info!(
                destination = %route.destination,
                "a route of an earlier configuration is removed from the node's hub"
            );
        }
        remove_routes(&earlier)
    }

    /// Every `inet` table of the calling thread's namespace, with its comment.
    pub fn host_tables() -> Result<Vec<(String, Option<String>)>> {
        NetlinkQuery::over(netfilter()?).dump(table_dump_request, parse_table)
    }

    /// The addresses of the calling thread's namespace, of the families its kernel runs.
    pub fn addresses() -> Result<Vec<std::net::IpAddr>> {
        let found = dump_families(kernel_has_ipv6(), address_dump_request, parse_address)?;
        Ok(found.into_iter().map(|held| held.address).collect())
    }

    /// The chains of the calling thread's namespace that drop what is forwarded, each of a table
    /// with no rule that names the link `uplink`: what a guest sends directly ends there, whatever
    /// the node's own chain says.
    pub fn dropping_chains(uplink: &str) -> Result<Vec<DroppingChain>> {
        let mut query = NetlinkQuery::over(netfilter()?);
        let mut chains = query.dump(chain_dump_request, parse_dropping_chain)?;
        let mut kept = Vec::new();
        for chain in chains.drain(..) {
            let named = query.dump(
                |sequence| rule_dump_request(&chain, sequence),
                |rule| rule_names(rule, &chain, uplink).then_some(()),
            )?;
            if named.is_empty() {
                kept.push(chain);
            }
        }
        Ok(kept)
    }

    /// The host's routes beside the pools of `plan`: every table's, of the families the pools
    /// are of.
    pub fn routes_beside(plan: &HubPlan) -> Result<RoutesBeside> {
        let socket = || agentrun_rtnl::KernelSocket::open().context(RtnlSnafu);
        let mut query = NetlinkQuery::over(Box::new(socket()?));
        let mut routes = Vec::new();
        for family in [Family::V4, Family::V6] {
            if plan.pools.iter().any(|pool| pool.family() == family) {
                routes.extend(query.dump(
                    |sequence| route_dump_request(family, sequence),
                    |payload| Some(parse_route(payload)),
                )?);
            }
        }
        let routes: Vec<HostRoute> = routes.into_iter().flatten().collect();
        let uplink = link_named(
            &mut NetlinkSocket::over(socket()?),
            plan.root_end().as_str(),
        )?;
        let names = socket_with(
            AddressFamily::INET,
            SocketType::DGRAM,
            SocketFlags::CLOEXEC,
            None,
        )
        .map_err(system("opening a socket for the links' names"))?;
        let name_of = |link| rustix::net::netdevice::index_to_name(&names, link).ok();
        Ok(judge_routes(&routes, &plan.pools, uplink, name_of))
    }

    /// Removes routes on the node's own uplink that lead to no pool of its any more. One that is
    /// gone already counts as removed.
    pub fn remove_routes(stale: &[HostRoute]) -> Result<()> {
        let mut rtnl = NetlinkSocket::open().context(RtnlSnafu)?;
        for route in stale {
            let Some(index) = route.links.first().copied() else {
                continue;
            };
            match rtnl.execute(&DeleteRoute {
                index,
                destination: route.destination,
                table: route.table,
            }) {
                Err(error) if !no_route(&error) => return Err(error).context(RtnlSnafu),
                _ => {}
            }
        }
        Ok(())
    }
}
