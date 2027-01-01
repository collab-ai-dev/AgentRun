//! The hub's plan: the settings written before anything in the hub is addressed or up, the
//! uplink's addresses and neighbours, and the routes of both namespaces. Pure: the executor
//! carries it out with netlink requests and sysctl writes, starting no program.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use agentrun_network_policy::{Cidr, Family};

use crate::error::{InvalidSettingSnafu, Result};
use crate::hub::{GUEST_MAC, GuestLink, LISTENER4, LISTENER6, UPLINK_HUB_MAC, UPLINK_ROOT_MAC};
use crate::ipam::UplinkAddresses;
use crate::marks::LOCAL_DELIVERY;
use crate::names::{HostNames, IfName, LOOPBACK, STEER, UPLINK_HUB};

/// The table of the transparent listeners' local routes.
pub const TPROXY_TABLE: u32 = 100;

/// The priority of the transparent listeners' rule.
pub const TPROXY_RULE_PRIORITY: u32 = 100;

/// One sysctl: its path under `/proc/sys` and its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sysctl {
    /// The path under `/proc/sys`.
    pub path: String,
    /// The value.
    pub value: String,
}

fn sysctl(path: impl Into<String>, value: impl ToString) -> Sysctl {
    Sysctl {
        path: path.into(),
        value: value.to_string(),
    }
}

/// The backlog each TCP listener in the hub asks for: a guest that opens many connections at once
/// must not outrun a worker that is slow for a moment. A handshake past the backlog loses its end,
/// and its conntrack entry stays for days.
pub const LISTEN_BACKLOG: u32 = 4_096;

/// The marks of a fragment queue, as the kernel takes them over any marks it holds: it refuses a
/// high mark below the low one and a low mark above the high one, so the low mark leaves the way
/// first.
fn marks(queue: &str, high: u64) -> [Sysctl; 3] {
    [
        sysctl(format!("{queue}_low_thresh"), 0),
        sysctl(format!("{queue}_high_thresh"), high),
        sysctl(format!("{queue}_low_thresh"), high / 4 * 3),
    ]
}

/// Where a route goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteTarget {
    /// Via a gateway on a link.
    Gateway(IpAddr),
    /// To a device, with no gateway.
    Device,
    /// A local route in a table.
    Local(u32),
}

/// One planned route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedRoute {
    /// The output link.
    pub link: String,
    /// The destination; `None` is the default route.
    pub destination: Option<(IpAddr, u8)>,
    /// How it goes.
    pub target: RouteTarget,
}

/// One planned address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedAddress {
    /// The link.
    pub link: String,
    /// The address.
    pub address: IpAddr,
    /// Its prefix length.
    pub prefix: u8,
    /// `nodad`.
    pub no_dad: bool,
}

/// One planned permanent neighbour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedNeighbour {
    /// The link.
    pub link: String,
    /// The neighbour's address.
    pub address: IpAddr,
    /// Its MAC.
    pub mac: [u8; 6],
}

/// The hub's fragment limits, which the hub's own reassembly settings take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FragmentLimits {
    /// How long a fragment queue waits, in seconds.
    pub seconds: u32,
    /// The memory all fragment queues hold, in MiB.
    pub memory_mib: u64,
}

impl Default for FragmentLimits {
    fn default() -> Self {
        FragmentLimits {
            seconds: 2,
            memory_mib: 256,
        }
    }
}

/// How long the hub tracks a TCP connection that is not open yet, or closed, in seconds.
const UNOPENED_SECONDS: u32 = 30;

/// What a slot's TAP is made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TapSettings {
    /// Its MTU.
    pub mtu: u32,
    /// Whether the TAP loses the route of every IPv6 multicast address that the kernel gives it as
    /// it comes up. The kernel inserts each beside those of all other TAPs, so every build costs
    /// more with each TAP that keeps its own, and nothing but a router's solicitation and the
    /// answer to it goes by one.
    pub without_multicast_route: bool,
}

impl TapSettings {
    /// A TAP of no hub, which keeps what the kernel gives it.
    pub const fn alone(mtu: u32) -> TapSettings {
        TapSettings {
            mtu,
            without_multicast_route: false,
        }
    }
}

/// What the hub is built from.
#[derive(Clone, Debug)]
pub struct HubPlan {
    /// The node's names.
    pub names: HostNames,
    /// The MTU of every link.
    pub mtu: u32,
    /// The uplink's addresses.
    pub uplink: UplinkAddresses,
    /// The IPv4 guest link.
    pub ipv4: Option<GuestLink>,
    /// The IPv6 guest link.
    pub ipv6: Option<GuestLink>,
    /// The transit pools.
    pub pools: Vec<Cidr>,
    /// The fragment limits.
    pub fragments: FragmentLimits,
    /// Whether the guests solicit a router: Android's on IPv6 alone.
    pub solicited: bool,
}

impl HubPlan {
    /// What each slot's TAP is made with.
    pub fn tap(&self) -> TapSettings {
        TapSettings {
            mtu: self.mtu,
            without_multicast_route: self.has_v6() && !self.solicited,
        }
    }

    fn has_v6(&self) -> bool {
        self.ipv6.is_some()
    }

    /// The memory of one fragment queue, in bytes.
    fn fragment_bytes(&self) -> u64 {
        self.fragments.memory_mib.saturating_mul(1 << 20)
    }

    /// Refuses a plan that carries IPv6 on a kernel without it (`kernel_ipv6`).
    pub fn check_kernel(&self, kernel_ipv6: bool) -> Result<()> {
        if self.has_v6() && !kernel_ipv6 {
            return InvalidSettingSnafu {
                reason: "the guest profile carries IPv6 and this kernel runs without it: start the \
                         kernel without ipv6.disable=1, or choose an IPv4-only guest profile",
            }
            .fail();
        }
        Ok(())
    }

    /// The hub's settings, written before any link is made: every link takes them from
    /// `default`. A kernel without IPv6 (`kernel_ipv6`) has no IPv6 setting to write.
    pub fn hub_sysctls(&self, kernel_ipv6: bool) -> Vec<Sysctl> {
        let mut out = vec![
            sysctl("net/core/somaxconn", LISTEN_BACKLOG),
            sysctl("net/ipv4/ip_forward", 1),
            sysctl("net/ipv4/icmp_ratelimit", 0),
            sysctl("net/ipv4/icmp_ratemask", 0),
            sysctl("net/ipv4/fwmark_reflect", 1),
            sysctl("net/ipv4/ip_unprivileged_port_start", 0),
            sysctl("net/ipv4/ipfrag_time", self.fragments.seconds),
        ];
        out.extend(marks("net/ipv4/ipfrag", self.fragment_bytes()));
        for scope in ["all", "default"] {
            for (key, value) in [
                ("forwarding", 1),
                ("arp_ignore", 2),
                ("arp_accept", 0),
                ("accept_redirects", 0),
                ("send_redirects", 0),
                ("accept_source_route", 0),
                ("rp_filter", 0),
            ] {
                out.push(sysctl(format!("net/ipv4/conf/{scope}/{key}"), value));
            }
        }
        if self.has_v6() {
            out.extend([
                sysctl("net/ipv6/icmp/ratelimit", 0),
                sysctl("net/ipv6/icmp/ratemask", 0),
                sysctl("net/ipv6/fwmark_reflect", 1),
                sysctl("net/ipv6/ip6frag_time", self.fragments.seconds),
            ]);
            out.extend(marks("net/ipv6/ip6frag", self.fragment_bytes()));
            for scope in ["all", "default"] {
                for (key, value) in [
                    ("disable_ipv6", 0),
                    ("forwarding", 1),
                    ("accept_ra", 0),
                    ("accept_redirects", 0),
                    ("accept_source_route", 0),
                    ("accept_dad", 0),
                    ("router_solicitations", 0),
                    ("addr_gen_mode", 1),
                ] {
                    out.push(sysctl(format!("net/ipv6/conf/{scope}/{key}"), value));
                }
            }
        } else if kernel_ipv6 {
            for scope in ["all", "default"] {
                out.push(sysctl(format!("net/ipv6/conf/{scope}/disable_ipv6"), 1));
            }
        }
        out
    }

    /// The hub's settings that exist only once its tables have loaded connection tracking, written
    /// after them. A TCP segment of a connection the table does not know opens an entry
    /// (`tcp_loose`): so the first segment a resumed guest sends on a connection of before is
    /// reset, where it would go into silence without. The kernel's own default, written because
    /// every resume depends on it.
    /// A TCP connection that is not open yet or is closed leaves the table after 30 s
    /// (no other timeout is cut: a connection one end closed still carries the other's answer).
    /// Connection tracking reassembles IPv6 in a queue of its own before the stack sees a
    /// fragment: that queue takes the limits of the stack's. IPv4 has one queue for both.
    pub fn conntrack_sysctls(&self) -> Vec<Sysctl> {
        let mut out: Vec<Sysctl> = ["syn_sent", "syn_recv", "time_wait"]
            .iter()
            .map(|state| {
                sysctl(
                    format!("net/netfilter/nf_conntrack_tcp_timeout_{state}"),
                    UNOPENED_SECONDS,
                )
            })
            .collect();
        out.push(sysctl("net/netfilter/nf_conntrack_tcp_loose", 1));
        if self.has_v6() {
            out.push(sysctl(
                "net/netfilter/nf_conntrack_frag6_timeout",
                self.fragments.seconds,
            ));
            out.extend(marks(
                "net/netfilter/nf_conntrack_frag6",
                self.fragment_bytes(),
            ));
        }
        out
    }

    /// The uplink root end's settings, written in the root namespace before it comes up: it
    /// announces no link-local address and takes no router's advertisement. A kernel without IPv6
    /// (`kernel_ipv6`) has none of them.
    pub fn root_end_sysctls(&self, kernel_ipv6: bool) -> Vec<Sysctl> {
        let root = self.names.uplink_root();
        if self.has_v6() {
            [
                "addr_gen_mode=1",
                "accept_dad=0",
                "router_solicitations=0",
                "accept_ra=0",
            ]
            .iter()
            .filter_map(|pair| pair.split_once('='))
            .map(|(key, value)| sysctl(format!("net/ipv6/conf/{root}/{key}"), value))
            .collect()
        } else if kernel_ipv6 {
            vec![sysctl(format!("net/ipv6/conf/{root}/disable_ipv6"), 1)]
        } else {
            Vec::new()
        }
    }

    /// The uplink's addresses: in the first transit subnet the root end holds the first and the
    /// hub end the second (`nodad` for IPv6).
    pub fn uplink_addresses(&self) -> (Vec<PlannedAddress>, Vec<PlannedAddress>) {
        let root = self.names.uplink_root().to_string();
        let mut root_side = Vec::new();
        let mut hub_side = Vec::new();
        if let Some((r, h)) = self.uplink.v4 {
            root_side.push(PlannedAddress {
                link: root.clone(),
                address: IpAddr::V4(r),
                prefix: 31,
                no_dad: false,
            });
            hub_side.push(PlannedAddress {
                link: UPLINK_HUB.into(),
                address: IpAddr::V4(h),
                prefix: 31,
                no_dad: false,
            });
        }
        if let Some((r, h)) = self.uplink.v6.filter(|_| self.has_v6()) {
            root_side.push(PlannedAddress {
                link: root,
                address: IpAddr::V6(r),
                prefix: 126,
                no_dad: true,
            });
            hub_side.push(PlannedAddress {
                link: UPLINK_HUB.into(),
                address: IpAddr::V6(h),
                prefix: 126,
                no_dad: true,
            });
        }
        (root_side, hub_side)
    }

    /// The listener addresses on the hub's loopback.
    pub fn listener_addresses(&self) -> Vec<PlannedAddress> {
        let mut out = vec![PlannedAddress {
            link: LOOPBACK.into(),
            address: IpAddr::V4(LISTENER4),
            prefix: 32,
            no_dad: false,
        }];
        if self.has_v6() {
            out.push(PlannedAddress {
                link: LOOPBACK.into(),
                address: IpAddr::V6(LISTENER6),
                prefix: 128,
                no_dad: true,
            });
        }
        out
    }

    /// The uplink's permanent neighbours: each end holds the other; and the steer device's one
    /// entry per guest address, shared by every slot.
    pub fn neighbours(&self) -> (Vec<PlannedNeighbour>, Vec<PlannedNeighbour>) {
        let root = self.names.uplink_root().to_string();
        let mut root_side = Vec::new();
        let mut hub_side = Vec::new();
        let mut pairs: Vec<(IpAddr, IpAddr)> = Vec::new();
        if let Some((r, h)) = self.uplink.v4 {
            pairs.push((IpAddr::V4(r), IpAddr::V4(h)));
        }
        if let Some((r, h)) = self.uplink.v6.filter(|_| self.has_v6()) {
            pairs.push((IpAddr::V6(r), IpAddr::V6(h)));
        }
        for (r, h) in pairs {
            root_side.push(PlannedNeighbour {
                link: root.clone(),
                address: h,
                mac: UPLINK_HUB_MAC,
            });
            hub_side.push(PlannedNeighbour {
                link: UPLINK_HUB.into(),
                address: r,
                mac: UPLINK_ROOT_MAC,
            });
        }
        for link in self.ipv4.iter().chain(self.ipv6.iter()) {
            hub_side.push(PlannedNeighbour {
                link: STEER.into(),
                address: link.guest,
                mac: GUEST_MAC,
            });
        }
        (root_side, hub_side)
    }

    /// The hub's routes: the default route via the root end; each guest address and each
    /// transit pool to the steer device; the transparent listeners' local routes.
    pub fn hub_routes(&self) -> Vec<PlannedRoute> {
        let mut out = Vec::new();
        if let Some((root, _)) = self.uplink.v4 {
            out.push(PlannedRoute {
                link: UPLINK_HUB.into(),
                destination: None,
                target: RouteTarget::Gateway(IpAddr::V4(root)),
            });
        }
        if let Some((root, _)) = self.uplink.v6.filter(|_| self.has_v6()) {
            out.push(PlannedRoute {
                link: UPLINK_HUB.into(),
                destination: None,
                target: RouteTarget::Gateway(IpAddr::V6(root)),
            });
        }
        for link in self.ipv4.iter().chain(self.ipv6.iter()) {
            let width = if link.guest.is_ipv4() { 32 } else { 128 };
            out.push(PlannedRoute {
                link: STEER.into(),
                destination: Some((link.guest, width)),
                target: RouteTarget::Device,
            });
        }
        for pool in self.pools.iter().filter(|pool| self.carries(pool.family())) {
            out.push(PlannedRoute {
                link: STEER.into(),
                destination: Some((pool.network(), pool.prefix())),
                target: RouteTarget::Device,
            });
        }
        out.push(PlannedRoute {
            link: LOOPBACK.into(),
            destination: Some((IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)),
            target: RouteTarget::Local(TPROXY_TABLE),
        });
        if self.has_v6() {
            out.push(PlannedRoute {
                link: LOOPBACK.into(),
                destination: Some((IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0)),
                target: RouteTarget::Local(TPROXY_TABLE),
            });
        }
        out
    }

    /// The root namespace's routes: each transit pool via the hub end's address.
    pub fn root_routes(&self) -> Vec<PlannedRoute> {
        let root = self.names.uplink_root().to_string();
        let mut out = Vec::new();
        for pool in &self.pools {
            let via = match pool.family() {
                Family::V4 => self.uplink.v4.map(|(_, hub)| IpAddr::V4(hub)),
                Family::V6 => self
                    .uplink
                    .v6
                    .filter(|_| self.has_v6())
                    .map(|(_, hub)| IpAddr::V6(hub)),
            };
            if let Some(via) = via {
                out.push(PlannedRoute {
                    link: root.clone(),
                    destination: Some((pool.network(), pool.prefix())),
                    target: RouteTarget::Gateway(via),
                });
            }
        }
        out
    }

    /// The transparent listeners' rule: a packet the hub marked for its listener is delivered
    /// locally; one for each family the profile carries, as `(v6, mark, table)`.
    pub fn tproxy_rules(&self) -> Vec<(bool, u32, u32)> {
        let mut out = vec![(false, LOCAL_DELIVERY, TPROXY_TABLE)];
        if self.has_v6() {
            out.push((true, LOCAL_DELIVERY, TPROXY_TABLE));
        }
        out
    }

    fn carries(&self, family: Family) -> bool {
        match family {
            Family::V4 => self.ipv4.is_some(),
            Family::V6 => self.ipv6.is_some(),
        }
    }

    /// The uplink's root end.
    pub fn root_end(&self) -> IfName {
        self.names.uplink_root()
    }
}

#[cfg(test)]
#[path = "plan.test.rs"]
mod tests;
