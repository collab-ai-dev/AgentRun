//! The rtnetlink requests the hub needs beyond those `agentrun-rtnl` defines: a veth pair whose
//! peer is made in another namespace, a dummy device, a link's MAC, MTU and state in one
//! request, a link with no queue discipline, a link's deletion, a route to a device or a local
//! route in a table, the deletion of a link's multicast route, and a fwmark rule. Each is an `agentrun_rtnl::Request`, so the same socket sends it.

use std::net::{IpAddr, Ipv6Addr};

use agentrun_rtnl::Request;

use crate::names::IfName;

const NLM_F_REQUEST: u16 = 0x1;
const NLM_F_ACK: u16 = 0x4;
const NLM_F_EXCL: u16 = 0x200;
const NLM_F_CREATE: u16 = 0x400;
const NLM_F_REPLACE: u16 = 0x100;
const NLA_F_NESTED: u16 = 0x8000;

const RTM_NEWLINK: u16 = 16;
const RTM_DELLINK: u16 = 17;
const RTM_NEWROUTE: u16 = 24;
const RTM_DELROUTE: u16 = 25;
const RTM_NEWRULE: u16 = 32;
const RTM_NEWQDISC: u16 = 36;

const IFLA_ADDRESS: u16 = 1;
const IFLA_IFNAME: u16 = 3;
const IFLA_MTU: u16 = 4;
const IFLA_LINKINFO: u16 = 18;
const IFLA_NET_NS_FD: u16 = 28;
const IFLA_NUM_TX_QUEUES: u16 = 31;
const IFLA_NUM_RX_QUEUES: u16 = 32;
const IFLA_INFO_KIND: u16 = 1;
const IFLA_INFO_DATA: u16 = 2;
const VETH_INFO_PEER: u16 = 1;

const IFF_UP: u32 = 0x1;
const IFF_NOARP: u32 = 0x80;

const RTA_DST: u16 = 1;
const RTA_OIF: u16 = 4;
const RTA_TABLE: u16 = 15;
const RTPROT_BOOT: u8 = 3;
const RT_SCOPE_HOST: u8 = 254;
const RT_SCOPE_LINK: u8 = 253;
const RTN_UNICAST: u8 = 1;
const RTN_LOCAL: u8 = 2;
const RT_TABLE_MAIN: u32 = 254;
const RT_TABLE_LOCAL: u8 = 255;

const FRA_PRIORITY: u16 = 6;
const FRA_FWMARK: u16 = 10;
const FRA_TABLE: u16 = 15;
const FRA_FWMASK: u16 = 16;
const FR_ACT_TO_TBL: u8 = 1;

const TCA_KIND: u16 = 1;
const TC_H_ROOT: u32 = 0xffff_ffff;

const AF_INET: u8 = 2;
const AF_INET6: u8 = 10;

/// A netlink message under construction: header, family header, attributes.
struct Builder {
    buf: Vec<u8>,
    nests: Vec<usize>,
}

impl Builder {
    fn new(kind: u16, flags: u16, sequence: u32, header: &[u8]) -> Self {
        let mut buf = Vec::with_capacity(128);
        buf.extend_from_slice(&0u32.to_ne_bytes());
        buf.extend_from_slice(&kind.to_ne_bytes());
        buf.extend_from_slice(&(flags | NLM_F_REQUEST | NLM_F_ACK).to_ne_bytes());
        buf.extend_from_slice(&sequence.to_ne_bytes());
        buf.extend_from_slice(&0u32.to_ne_bytes());
        buf.extend_from_slice(header);
        Builder {
            buf,
            nests: Vec::new(),
        }
    }

    fn attr(&mut self, kind: u16, value: &[u8]) -> &mut Self {
        // An attribute's length fits 16 bits: these requests are a few hundred bytes.
        self.buf
            .extend_from_slice(&((4 + value.len()) as u16).to_ne_bytes());
        self.buf.extend_from_slice(&kind.to_ne_bytes());
        self.buf.extend_from_slice(value);
        while !self.buf.len().is_multiple_of(4) {
            self.buf.push(0);
        }
        self
    }

    fn strz(&mut self, kind: u16, value: &str) -> &mut Self {
        let mut bytes = value.as_bytes().to_vec();
        bytes.push(0);
        self.attr(kind, &bytes)
    }

    fn u32(&mut self, kind: u16, value: u32) -> &mut Self {
        self.attr(kind, &value.to_ne_bytes())
    }

    fn raw(&mut self, bytes: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(bytes);
        self
    }

    fn begin(&mut self, kind: u16) -> &mut Self {
        self.nests.push(self.buf.len());
        self.buf.extend_from_slice(&[0, 0]);
        self.buf
            .extend_from_slice(&(kind | NLA_F_NESTED).to_ne_bytes());
        self
    }

    fn end(&mut self) -> &mut Self {
        if let Some(start) = self.nests.pop() {
            // A nest's length fits 16 bits.
            let length = (self.buf.len() - start) as u16;
            self.buf[start..start + 2].copy_from_slice(&length.to_ne_bytes());
        }
        self
    }

    fn finish(mut self) -> Vec<u8> {
        // A message's length fits 32 bits.
        let length = self.buf.len() as u32;
        self.buf[0..4].copy_from_slice(&length.to_ne_bytes());
        self.buf
    }
}

/// An `ifinfomsg`: family, type, index, flags and the flags' change mask.
fn ifinfo(index: u32, flags: u32, change: u32) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[4..8].copy_from_slice(&index.to_ne_bytes());
    out[8..12].copy_from_slice(&flags.to_ne_bytes());
    out[12..16].copy_from_slice(&change.to_ne_bytes());
    out
}

/// The second end of a veth pair: its name, MAC and MTU, and the namespace it is made in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VethPeer<'a> {
    /// Its name.
    pub name: &'a IfName,
    /// Its MAC.
    pub mac: [u8; 6],
    /// The namespace's descriptor number, where it is made elsewhere.
    pub namespace_fd: Option<i32>,
}

/// Makes a veth pair with one queue each (`RTM_NEWLINK`, kind `veth`), both ends down: a kernel
/// that is not told makes one for each possible CPU. A veth takes no lock to send, so one serves
/// every CPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewVeth<'a> {
    /// The first end's name.
    pub name: &'a IfName,
    /// Its MAC.
    pub mac: [u8; 6],
    /// Both ends' MTU.
    pub mtu: u32,
    /// The second end.
    pub peer: VethPeer<'a>,
}

impl Request for NewVeth<'_> {
    const NAME: &'static str = "a veth pair";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, agentrun_rtnl::Error> {
        let mut m = Builder::new(
            RTM_NEWLINK,
            NLM_F_CREATE | NLM_F_EXCL,
            sequence,
            &ifinfo(0, 0, 0),
        );
        m.strz(IFLA_IFNAME, self.name.as_str())
            .attr(IFLA_ADDRESS, &self.mac)
            .u32(IFLA_MTU, self.mtu)
            .u32(IFLA_NUM_TX_QUEUES, 1)
            .u32(IFLA_NUM_RX_QUEUES, 1)
            .begin(IFLA_LINKINFO)
            .strz(IFLA_INFO_KIND, "veth")
            .begin(IFLA_INFO_DATA)
            .begin(VETH_INFO_PEER)
            .raw(&ifinfo(0, 0, 0))
            .strz(IFLA_IFNAME, self.peer.name.as_str())
            .attr(IFLA_ADDRESS, &self.peer.mac)
            .u32(IFLA_MTU, self.mtu)
            .u32(IFLA_NUM_TX_QUEUES, 1)
            .u32(IFLA_NUM_RX_QUEUES, 1);
        if let Some(fd) = self.peer.namespace_fd {
            // A descriptor number is not negative.
            m.u32(IFLA_NET_NS_FD, fd as u32);
        }
        m.end().end().end();
        Ok(m.finish())
    }
}

/// Makes a dummy device with no ARP (`RTM_NEWLINK`, kind `dummy`), down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewDummy<'a> {
    /// Its name.
    pub name: &'a IfName,
    /// Its MTU.
    pub mtu: u32,
}

impl Request for NewDummy<'_> {
    const NAME: &'static str = "a dummy device";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, agentrun_rtnl::Error> {
        let mut m = Builder::new(
            RTM_NEWLINK,
            NLM_F_CREATE | NLM_F_EXCL,
            sequence,
            &ifinfo(0, IFF_NOARP, IFF_NOARP),
        );
        m.strz(IFLA_IFNAME, self.name.as_str())
            .u32(IFLA_MTU, self.mtu)
            .begin(IFLA_LINKINFO)
            .strz(IFLA_INFO_KIND, "dummy")
            .end();
        Ok(m.finish())
    }
}

/// Sets a link's MAC, MTU and state in one request (`RTM_NEWLINK` on an index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkSetup {
    /// The link's index.
    pub index: u32,
    /// The MAC to set.
    pub mac: Option<[u8; 6]>,
    /// The MTU to set.
    pub mtu: Option<u32>,
    /// Bring it up.
    pub up: bool,
}

impl Request for LinkSetup {
    const NAME: &'static str = "a link's setup";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, agentrun_rtnl::Error> {
        let (flags, change) = if self.up { (IFF_UP, IFF_UP) } else { (0, 0) };
        let mut m = Builder::new(RTM_NEWLINK, 0, sequence, &ifinfo(self.index, flags, change));
        if let Some(mac) = self.mac {
            m.attr(IFLA_ADDRESS, &mac);
        }
        if let Some(mtu) = self.mtu {
            m.u32(IFLA_MTU, mtu);
        }
        Ok(m.finish())
    }
}

/// Gives a link no queue discipline (`RTM_NEWQDISC` of kind `noqueue` at the root).
/// Asked before a TAP comes up, so the kernel's default one is never made: a TAP drops a frame
/// its ring has no room for and never pushes back, so that one would hold its tables and no frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoQueue {
    /// The link's index.
    pub index: u32,
}

impl Request for NoQueue {
    const NAME: &'static str = "a link with no queue discipline";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, agentrun_rtnl::Error> {
        // struct tcmsg: the family and its padding, the link, the handle, the parent, the info.
        let mut header = [0u8; 20];
        header[4..8].copy_from_slice(&self.index.to_ne_bytes());
        header[12..16].copy_from_slice(&TC_H_ROOT.to_ne_bytes());
        let flags = NLM_F_CREATE | NLM_F_REPLACE;
        let mut m = Builder::new(RTM_NEWQDISC, flags, sequence, &header);
        m.attr(TCA_KIND, b"noqueue\0");
        Ok(m.finish())
    }
}

/// Deletes a link (`RTM_DELLINK`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteLink {
    /// The link's index.
    pub index: u32,
}

impl Request for DeleteLink {
    const NAME: &'static str = "a link's deletion";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, agentrun_rtnl::Error> {
        Ok(Builder::new(RTM_DELLINK, 0, sequence, &ifinfo(self.index, 0, 0)).finish())
    }
}

/// A route of a destination to a device with no gateway, or a local route, in a table
/// (`RTM_NEWROUTE`, replacing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceRoute {
    /// The output device's index.
    pub index: u32,
    /// The destination network.
    pub destination: (IpAddr, u8),
    /// The table; the main table where `None`.
    pub table: Option<u32>,
    /// A local route (`local … dev lo`) rather than a unicast one.
    pub local: bool,
}

impl Request for DeviceRoute {
    const NAME: &'static str = "a device route";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, agentrun_rtnl::Error> {
        let (address, prefix) = self.destination;
        let (family, bytes) = match address {
            IpAddr::V4(v4) => (AF_INET, v4.octets().to_vec()),
            IpAddr::V6(v6) => (AF_INET6, v6.octets().to_vec()),
        };
        let table = self.table.unwrap_or(RT_TABLE_MAIN);
        let header = [
            family,
            prefix,
            0,
            0,
            // The header's table is a byte; a larger table goes in `RTA_TABLE`.
            u8::try_from(table).unwrap_or(0),
            RTPROT_BOOT,
            if self.local {
                RT_SCOPE_HOST
            } else {
                RT_SCOPE_LINK
            },
            if self.local { RTN_LOCAL } else { RTN_UNICAST },
            0,
            0,
            0,
            0,
        ];
        let mut m = Builder::new(
            RTM_NEWROUTE,
            NLM_F_CREATE | NLM_F_REPLACE,
            sequence,
            &header,
        );
        if prefix > 0 || !self.local {
            m.attr(RTA_DST, &bytes);
        }
        m.u32(RTA_OIF, self.index).u32(RTA_TABLE, table);
        Ok(m.finish())
    }
}

/// Deletes the route of every IPv6 multicast address (`ff00::/8`, table `local`) that the kernel
/// gave a link as it came up (`RTM_DELROUTE`); a link without one answers `ESRCH`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteMulticastRoute {
    /// The link's index.
    pub index: u32,
}

impl Request for DeleteMulticastRoute {
    const NAME: &'static str = "the deletion of a link's multicast route";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, agentrun_rtnl::Error> {
        // struct rtmsg: the family, the prefix, the table; who made the route, its scope and its
        // type are not asked about.
        let header = [AF_INET6, 8, 0, 0, RT_TABLE_LOCAL, 0, 0, 0, 0, 0, 0, 0];
        let mut m = Builder::new(RTM_DELROUTE, 0, sequence, &header);
        let every = Ipv6Addr::new(0xff00, 0, 0, 0, 0, 0, 0, 0);
        m.attr(RTA_DST, &every.octets()).u32(RTA_OIF, self.index);
        Ok(m.finish())
    }
}

/// A rule that sends packets of a firewall mark to a table (`RTM_NEWRULE`); an existing one
/// answers `EEXIST`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FwmarkRule {
    /// IPv6 rather than IPv4.
    pub v6: bool,
    /// The rule's priority.
    pub priority: u32,
    /// The mark.
    pub mark: u32,
    /// Its mask.
    pub mask: u32,
    /// The table.
    pub table: u32,
}

impl Request for FwmarkRule {
    const NAME: &'static str = "a fwmark rule";

    fn encode(&self, sequence: u32) -> Result<Vec<u8>, agentrun_rtnl::Error> {
        let family = if self.v6 { AF_INET6 } else { AF_INET };
        let header = [
            family,
            0,
            0,
            0,
            u8::try_from(self.table).unwrap_or(0),
            0,
            0,
            FR_ACT_TO_TBL,
            0,
            0,
            0,
            0,
        ];
        let mut m = Builder::new(RTM_NEWRULE, NLM_F_CREATE | NLM_F_EXCL, sequence, &header);
        m.u32(FRA_PRIORITY, self.priority)
            .u32(FRA_FWMARK, self.mark)
            .u32(FRA_FWMASK, self.mask)
            .u32(FRA_TABLE, self.table);
        Ok(m.finish())
    }
}

/// Whether an rtnetlink error is the kernel's `EEXIST`: the object stands already.
pub fn exists(error: &agentrun_rtnl::Error) -> bool {
    matches!(error, agentrun_rtnl::Error::Kernel { errno: 17, .. })
}

/// Whether an rtnetlink error is the kernel's `ESRCH`: no such route.
pub fn no_route(error: &agentrun_rtnl::Error) -> bool {
    matches!(error, agentrun_rtnl::Error::Kernel { errno: 3, .. })
}

/// Whether an rtnetlink error is the kernel's `EADDRNOTAVAIL`: no such address to delete.
pub fn no_address(error: &agentrun_rtnl::Error) -> bool {
    matches!(error, agentrun_rtnl::Error::Kernel { errno: 99, .. })
}

/// Whether an rtnetlink error is the kernel's `ENODEV`: no link of that name or index.
pub fn no_device(error: &agentrun_rtnl::Error) -> bool {
    matches!(error, agentrun_rtnl::Error::Kernel { errno: 19, .. })
}

#[cfg(test)]
#[path = "links.test.rs"]
mod tests;
