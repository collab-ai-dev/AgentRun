//! The network init (`agentrun-agent --net-init`), before the agent starts: the host name,
//! loopback, then the native network a fresh boot names, by rtnetlink requests with no `ip`
//! process. The first step that fails stops the rest and fails the boot.

use std::net::IpAddr;

use agentrun_rtnl::{Ipv6AddrGenMode, LinkRequest};

use agentrun_guest_wire::BootArguments;
use agentrun_guest_wire::boot::NetworkArguments;

use crate::tenant::{RANGE_FIRST, TENANT_TREE, passes_link};

/// The host name of every Linux guest.
pub const HOST_NAME: &str = "sandbox";
/// The resolver file, in the root that the workload sees.
pub const RESOLVER_FILE: &str = "/etc/resolv.conf";
/// The native link.
pub const LINK: &str = "eth0";
/// Loopback.
pub const LOOPBACK: &str = "lo";

/// One step of the network init, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetStep {
    /// Set the kernel's host name.
    HostName(&'static str),
    /// A change of the link named first; its index is looked up at the step.
    Link(&'static str, LinkChange),
    /// Write a sysctl under `/proc/sys`.
    Sysctl(String, &'static str),
    /// Add an address to the native link.
    Address(IpAddr, u8, bool),
    /// Hold a permanent neighbour on the native link.
    Neighbour(IpAddr, [u8; 6]),
    /// Add the default route via a gateway on the native link.
    DefaultRoute(IpAddr),
    /// The same as a router's advertisement gives it.
    AdvertisedDefaultRoute(IpAddr),
    /// Write the resolver file.
    Resolver(String),
}

/// A link change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkChange {
    /// Bring the link up.
    Up,
    /// Set its MTU.
    Mtu(u32),
    /// Generate its IPv6 link-local address from its MAC.
    Eui64,
}

/// The steps of the network init: loopback only when the boot names no native network.
pub fn plan(network: Option<&NetworkArguments>) -> Vec<NetStep> {
    let mut steps = vec![
        NetStep::HostName(HOST_NAME),
        NetStep::Link(LOOPBACK, LinkChange::Up),
    ];
    let Some(network) = network else {
        return steps;
    };
    steps.push(NetStep::Link(LINK, LinkChange::Mtu(network.mtu)));
    if network.ipv6.is_some() {
        steps.push(NetStep::Link(LINK, LinkChange::Eui64));
        // Both are read as the link comes up: written after it, the link-local address may wait
        // for a duplicate that no one can hold, and the kernel may ask for a router.
        let conf = format!("net/ipv6/conf/{LINK}");
        steps.push(NetStep::Sysctl(format!("{conf}/accept_dad"), "0"));
        steps.push(NetStep::Sysctl(format!("{conf}/accept_ra"), "0"));
    }
    steps.push(NetStep::Link(LINK, LinkChange::Up));
    if let Some(v4) = network.ipv4 {
        steps.push(NetStep::Address(v4.address, v4.prefix, false));
        steps.push(NetStep::Neighbour(v4.gateway, network.gateway_mac));
        steps.push(NetStep::DefaultRoute(v4.gateway));
    }
    if let Some(v6) = network.ipv6 {
        steps.push(NetStep::Address(v6.address, v6.prefix, true));
        steps.push(NetStep::Neighbour(v6.gateway, network.gateway_mac));
        steps.push(NetStep::DefaultRoute(v6.gateway));
    }
    if let Some(dns) = network.dns {
        steps.push(NetStep::Resolver(resolver(dns)));
    }
    steps
}

/// The steps of a guest that booted with `boot`: [`plan`] of its network, and where a sentry runs
/// its tenant in a user namespace, the rights that go with the tenant's root on Linux. The guest's
/// network namespace belongs to the guest's first user namespace, where the sentry's capabilities
/// do not count: without these it binds no port below 1024 and opens no ping socket.
pub fn plan_of(boot: &BootArguments) -> Vec<NetStep> {
    let mut steps = plan(boot.network.as_ref());
    if boot.sentry.is_some_and(|sentry| sentry.user_namespace) {
        for (key, value) in [
            ("net/ipv4/ip_unprivileged_port_start", "0"),
            ("net/ipv4/ping_group_range", "0 2147483647"),
        ] {
            steps.push(NetStep::Sysctl(key.to_owned(), value));
        }
    }
    steps
}

/// The steps of [`plan`] that give an Android guest back what Android's own network setup took. That
/// setup clears the link's addresses and turns IPv6 off and on again, and with them go the gateway's
/// neighbours, which nobody answers for, and all of IPv6. Its IPv4 address and route Android sets
/// itself, so neither is here. An IPv6 route it takes only from a router, so the route says that it
/// comes from one.
pub fn restoration(network: &NetworkArguments) -> Vec<NetStep> {
    plan(Some(network))
        .into_iter()
        .filter_map(|step| match step {
            NetStep::Neighbour(..) | NetStep::Address(IpAddr::V6(_), ..) => Some(step),
            NetStep::DefaultRoute(gateway @ IpAddr::V6(_)) => {
                Some(NetStep::AdvertisedDefaultRoute(gateway))
            }
            _ => None,
        })
        .collect()
}

/// The resolver file's text. glibc waits `timeout` for each of `attempts` tries; musl waits it for
/// the whole lookup, so it holds the 1.4 s a network's first two DNS servers may take to be given up.
pub fn resolver(dns: IpAddr) -> String {
    format!("nameserver {dns}\noptions attempts:2 timeout:2\n")
}

/// The netlink request of a link change.
pub fn link_request(index: u32, change: LinkChange) -> LinkRequest {
    let mut request = LinkRequest {
        index,
        up: None,
        mtu: None,
        ipv6_addr_gen_mode: None,
    };
    match change {
        LinkChange::Up => request.up = Some(true),
        LinkChange::Mtu(mtu) => request.mtu = Some(mtu),
        LinkChange::Eui64 => request.ipv6_addr_gen_mode = Some(Ipv6AddrGenMode::Eui64),
    }
    request
}

/// What the network init changes beside its rtnetlink requests: the host name, sysctls and the
/// resolver file.
pub trait NetSystem {
    /// Sets the kernel's host name.
    fn set_host_name(&mut self, name: &str) -> std::io::Result<()>;
    /// Writes `value` to the sysctl `key` (a path under `/proc/sys`).
    fn write_sysctl(&mut self, key: &str, value: &str) -> std::io::Result<()>;
    /// Writes the resolver file whole.
    fn write_resolver(&mut self, text: &str) -> std::io::Result<()>;
}

/// Where the resolver file of a guest is. The workload of a sentry guest sees the tenant's tree,
/// and that guest's own root is read-only and has no `/etc`. The default is the guest's own root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolverFile {
    /// The root that the workload sees; empty for the guest's own.
    root: String,
    /// Who a file made here belongs to, for users and for groups alike; the guest's root if none.
    owner: Option<u32>,
}

impl ResolverFile {
    /// The file of a guest that booted with `boot`.
    pub fn of(boot: &BootArguments) -> Self {
        match boot.sentry {
            None => ResolverFile::default(),
            Some(sentry) => ResolverFile {
                root: TENANT_TREE.to_owned(),
                owner: sentry.user_namespace.then_some(RANGE_FIRST),
            },
        }
    }

    /// Writes the file whole, in place of a link at it. A tenant's tree is an image's: where its
    /// `/etc` is a link, which could name a place of the guest's own, it keeps what it has.
    pub fn write(&self, text: &str) -> std::io::Result<()> {
        let path = format!("{}{RESOLVER_FILE}", self.root);
        let path = std::path::Path::new(&path);
        if !self.root.is_empty() {
            let is_link = |path: &str| {
                std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
            };
            let etc = format!("{}/etc", self.root);
            if passes_link(&self.root, &etc, is_link) {
                return Ok(());
            }
            match std::fs::create_dir(&etc) {
                Ok(()) => self.give(std::path::Path::new(&etc))?,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        let is_new = !std::fs::symlink_metadata(path).is_ok_and(|found| found.is_file());
        replace_file(path, text.as_bytes())?;
        match is_new {
            true => self.give(path),
            false => Ok(()),
        }
    }

    /// Gives what was made at `path` to the tenant's root, which may then change it as in a guest
    /// of its own.
    fn give(&self, path: &std::path::Path) -> std::io::Result<()> {
        match self.owner {
            Some(owner) => std::os::unix::fs::lchown(path, Some(owner), Some(owner)),
            None => Ok(()),
        }
    }
}

/// The guest kernel and its files.
#[cfg(target_os = "linux")]
#[derive(Clone, Debug)]
pub struct KernelSystem {
    resolver: ResolverFile,
}

#[cfg(target_os = "linux")]
impl NetSystem for KernelSystem {
    fn set_host_name(&mut self, name: &str) -> std::io::Result<()> {
        rustix::system::sethostname(name.as_bytes()).map_err(std::io::Error::from)
    }

    fn write_sysctl(&mut self, key: &str, value: &str) -> std::io::Result<()> {
        std::fs::write(format!("/proc/sys/{key}"), value)
    }

    fn write_resolver(&mut self, text: &str) -> std::io::Result<()> {
        self.resolver.write(text)
    }
}

/// Runs the steps in a guest whose resolver file is `resolver`.
#[cfg(target_os = "linux")]
pub fn run(steps: &[NetStep], resolver: ResolverFile) -> Result<(), crate::error::Error> {
    use snafu::ResultExt;

    let mut socket = agentrun_rtnl::NetlinkSocket::open().context(crate::error::NetworkSnafu {
        step: "the netlink socket",
    })?;
    run_over(&mut socket, &mut KernelSystem { resolver }, steps)
}

/// Runs the steps over `socket` and `system`, in order; the first that fails stops the rest.
/// The native link's index is looked up once, at the first step that needs it.
pub fn run_over<T: agentrun_rtnl::Datagrams>(
    socket: &mut agentrun_rtnl::NetlinkSocket<T>,
    system: &mut dyn NetSystem,
    steps: &[NetStep],
) -> Result<(), crate::error::Error> {
    use agentrun_rtnl::{AddressRequest, NeighbourRequest, RouteOrigin, RouteRequest};
    use snafu::ResultExt;

    use crate::error::{NetworkSnafu, system as failed};

    let mut link_index = None;
    for step in steps {
        match step {
            NetStep::HostName(name) => {
                system
                    .set_host_name(name)
                    .map_err(failed("set the host name"))?;
            }
            NetStep::Link(name, change) => {
                let index = socket.link_index(name).context(NetworkSnafu {
                    step: format!("the index of {name}"),
                })?;
                if *name == LINK {
                    link_index = Some(index);
                }
                socket
                    .execute(&link_request(index, *change))
                    .context(NetworkSnafu {
                        step: format!("{change:?} of {name}"),
                    })?;
            }
            NetStep::Sysctl(key, value) => {
                system
                    .write_sysctl(key, value)
                    .map_err(failed(format!("write {key}")))?;
            }
            NetStep::Address(address, prefix_len, no_dad) => {
                let index = native_index(socket, &mut link_index)?;
                socket
                    .execute(&AddressRequest {
                        index,
                        address: *address,
                        prefix_len: *prefix_len,
                        no_dad: *no_dad,
                    })
                    .context(NetworkSnafu {
                        step: format!("the address {address}/{prefix_len}"),
                    })?;
            }
            NetStep::Neighbour(address, mac) => {
                let index = native_index(socket, &mut link_index)?;
                socket
                    .execute(&NeighbourRequest {
                        index,
                        address: *address,
                        link_address: *mac,
                    })
                    .context(NetworkSnafu {
                        step: format!("the gateway {address} as a neighbour"),
                    })?;
            }
            NetStep::DefaultRoute(gateway) | NetStep::AdvertisedDefaultRoute(gateway) => {
                let index = native_index(socket, &mut link_index)?;
                socket
                    .execute(&RouteRequest {
                        index,
                        gateway: *gateway,
                        destination: None,
                        origin: match step {
                            NetStep::AdvertisedDefaultRoute(_) => RouteOrigin::RouterAdvertisement,
                            _ => RouteOrigin::Boot,
                        },
                        replaces: true,
                    })
                    .context(NetworkSnafu {
                        step: format!("the default route via {gateway}"),
                    })?;
            }
            NetStep::Resolver(text) => {
                system
                    .write_resolver(text)
                    .map_err(failed("write the resolver file"))?;
            }
        }
    }
    Ok(())
}

fn native_index<T: agentrun_rtnl::Datagrams>(
    socket: &mut agentrun_rtnl::NetlinkSocket<T>,
    cached: &mut Option<u32>,
) -> Result<u32, crate::error::Error> {
    use snafu::ResultExt;

    if let Some(index) = cached {
        return Ok(*index);
    }
    let index = socket
        .link_index(LINK)
        .context(crate::error::NetworkSnafu {
            step: format!("the index of {LINK}"),
        })?;
    *cached = Some(index);
    Ok(index)
}

/// Writes `path` whole, replacing a link at it with a file.
pub fn replace_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        std::fs::remove_file(path)?;
    }
    std::fs::write(path, bytes)
}

/// Runs the steps: this system has no rtnetlink.
#[cfg(not(target_os = "linux"))]
pub fn run(_steps: &[NetStep], _resolver: ResolverFile) -> Result<(), crate::error::Error> {
    crate::error::UnsupportedSnafu {
        action: "configure a guest's network",
    }
    .fail()
}

#[cfg(test)]
#[path = "net.test.rs"]
mod tests;
