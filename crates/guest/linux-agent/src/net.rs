//! The network init (`agentrun-agent --net-init`), before the agent starts: the host name,
//! loopback, then the native network a fresh boot names, by rtnetlink requests with no `ip`
//! process. The first step that fails stops the rest and fails the boot.

use std::net::IpAddr;

use agentrun_rtnl::{Ipv6AddrGenMode, LinkRequest};

use agentrun_guest_wire::boot::NetworkArguments;

/// The host name of every Linux guest.
pub const HOST_NAME: &str = "sandbox";
/// The resolver file.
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
    }
    steps.push(NetStep::Link(LINK, LinkChange::Up));
    if let Some(v4) = network.ipv4 {
        steps.push(NetStep::Address(v4.address, v4.prefix, false));
        steps.push(NetStep::Neighbour(v4.gateway, network.gateway_mac));
        steps.push(NetStep::DefaultRoute(v4.gateway));
    }
    if let Some(v6) = network.ipv6 {
        let conf = format!("net/ipv6/conf/{LINK}");
        steps.push(NetStep::Sysctl(format!("{conf}/accept_dad"), "0"));
        steps.push(NetStep::Sysctl(format!("{conf}/accept_ra"), "0"));
        steps.push(NetStep::Address(v6.address, v6.prefix, true));
        steps.push(NetStep::Neighbour(v6.gateway, network.gateway_mac));
        steps.push(NetStep::DefaultRoute(v6.gateway));
    }
    if let Some(dns) = network.dns {
        steps.push(NetStep::Resolver(resolver(dns)));
    }
    steps
}

/// The resolver file's text.
pub fn resolver(dns: IpAddr) -> String {
    format!("nameserver {dns}\noptions attempts:2 timeout:1\n")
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

/// Runs the steps.
#[cfg(target_os = "linux")]
pub fn run(steps: &[NetStep]) -> Result<(), crate::error::Error> {
    use agentrun_rtnl::{AddressRequest, NeighbourRequest, RouteRequest};
    use snafu::ResultExt;

    use crate::error::{NetworkSnafu, errno, system};

    let mut socket = agentrun_rtnl::NetlinkSocket::open().context(NetworkSnafu {
        step: "the netlink socket",
    })?;
    let mut link_index = None;
    for step in steps {
        match step {
            NetStep::HostName(name) => {
                rustix::system::sethostname(name.as_bytes()).map_err(errno("set the host name"))?;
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
                std::fs::write(format!("/proc/sys/{key}"), value)
                    .map_err(system(format!("write {key}")))?;
            }
            NetStep::Address(address, prefix_len, no_dad) => {
                let index = native_index(&mut socket, &mut link_index)?;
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
                let index = native_index(&mut socket, &mut link_index)?;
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
            NetStep::DefaultRoute(gateway) => {
                let index = native_index(&mut socket, &mut link_index)?;
                socket
                    .execute(&RouteRequest {
                        index,
                        gateway: *gateway,
                        destination: None,
                    })
                    .context(NetworkSnafu {
                        step: format!("the default route via {gateway}"),
                    })?;
            }
            NetStep::Resolver(text) => {
                replace_file(RESOLVER_FILE, text.as_bytes())
                    .map_err(system("write the resolver file"))?;
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn native_index(
    socket: &mut agentrun_rtnl::NetlinkSocket,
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
#[cfg(target_os = "linux")]
fn replace_file(path: &str, bytes: &[u8]) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        std::fs::remove_file(path)?;
    }
    std::fs::write(path, bytes)
}

/// Runs the steps: this system has no rtnetlink.
#[cfg(not(target_os = "linux"))]
pub fn run(_steps: &[NetStep]) -> Result<(), crate::error::Error> {
    crate::error::UnsupportedSnafu {
        action: "configure a guest's network",
    }
    .fail()
}

#[cfg(test)]
#[path = "net.test.rs"]
mod tests;
