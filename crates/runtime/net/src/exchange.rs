//! The host network's netlink exchanges over [`Datagrams`]: the netfilter socket that sends
//! joined batches and attributes a refusal to its transaction, the dumps and deletes of the
//! sweep, and the rtnetlink steps of the hub's build. The kernel's sockets stand under them on
//! Linux ([`crate::sys`]), where the sweeps and the hub's steps run; a fake stands under them in
//! tests on any system.

use std::collections::HashMap;
use std::sync::Arc;

use agentrun_network_policy::Family;
use agentrun_rtnl::{AddressRequest, Datagrams, NetlinkSocket, RouteRequest};
use snafu::ResultExt;

use crate::conntrack::{
    CtEntry, DumpPlan, IPPROTO_TCP, SockEntry, ct_delete_request, ct_dump_request, ipv4_dump_plan,
    parse_ct_entry, parse_sock_entry_of, sock_destroy_request, sock_dump_request_of,
};
use crate::error::{ChannelSnafu, KernelSnafu, ReplySnafu, Result, RtnlSnafu, SystemSnafu};
use crate::joined::{BatchError, BatchSender};
use crate::links::{DeviceRoute, exists, no_device};
use crate::nft::model::Transaction;
use crate::nft::netlink::{
    NFNL_MSG_BATCH_BEGIN, NFNL_MSG_BATCH_END, NLM_F_MULTI, NLMSG_DONE, NLMSG_ERROR,
    batch_delimiter, error_code, set_sequence, split,
};
use crate::plan::{PlannedAddress, PlannedRoute, RouteTarget};
use crate::sweep::{Purge, SweepPass};

/// `ENOBUFS`: the socket's queue overflowed and acknowledgements were dropped.
pub const ENOBUFS: i32 = 105;
/// `ENOENT`: the object is gone already.
pub const ENOENT: i32 = 2;
/// `EAGAIN`: a receive timed out.
pub const EAGAIN: i32 = 11;

/// The bytes of one datagram a socket reads.
pub const RECEIVE_BYTES: usize = 64 * 1024;

/// A netlink socket's datagrams.
pub type Socket = Box<dyn Datagrams + Send>;

/// Opens a netfilter socket.
pub type Opener = Box<dyn Fn() -> Result<Socket> + Send>;

/// Closes a socket the kernel answered with an error on a thread of its own: the close waits
/// for the namespace's nf_tables lock.
fn reap(socket: Socket) {
    std::thread::spawn(move || drop(socket));
}

/// A netfilter socket that sends joined batches. A socket the kernel answered with an error is
/// closed on a reaper thread and a new one made at the next send.
pub struct NfSocket {
    socket: Option<Socket>,
    open: Opener,
    sequence: u32,
    buffer: Vec<u8>,
}

impl std::fmt::Debug for NfSocket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NfSocket")
            .field("open", &self.socket.is_some())
            .finish()
    }
}

impl NfSocket {
    /// A socket that `open` makes at its first send and after each failed one.
    pub fn with_opener(open: Opener) -> Self {
        NfSocket {
            socket: None,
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
        if self.socket.is_none() {
            self.socket = Some((self.open)().map_err(|e| BatchError::Socket(e.to_string()))?);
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
        let NfSocket { socket, buffer, .. } = self;
        let Some(socket) = socket.as_mut() else {
            return Err(BatchError::Socket("no socket".into()));
        };
        match socket.send(&batch) {
            Ok(sent) if sent == batch.len() => {}
            Ok(_) => return Err(BatchError::Socket("the kernel took part of a batch".into())),
            Err(error) => return Err(BatchError::Socket(error.to_string())),
        }
        let mut pending: HashMap<u32, usize> = owners.into_iter().collect();
        let mut refused: Option<(usize, i32)> = None;
        while !pending.is_empty() {
            let read = match socket.receive(&mut buffer[..]) {
                Ok(read) => read,
                Err(error) if error.raw_os_error() == Some(ENOBUFS) => {
                    return Err(BatchError::AcknowledgementsLost);
                }
                Err(error) if error.raw_os_error() == Some(EAGAIN) => {
                    return Err(BatchError::Unanswered);
                }
                Err(error) => return Err(BatchError::Socket(error.to_string())),
            };
            let Some(messages) = split(&buffer[..read]) else {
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
    fn send(&mut self, transactions: &[Arc<Vec<Vec<u8>>>]) -> std::result::Result<(), BatchError> {
        let outcome = self.exchange(transactions);
        if outcome.is_err()
            && let Some(socket) = self.socket.take()
        {
            reap(socket);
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
            BatchError::Socket(reason) => {
                snafu::IntoError::into_error(SystemSnafu { what }, std::io::Error::other(reason))
            }
        })
}

/// A netlink socket for dumps and single requests (ctnetlink, sock_diag).
pub struct NetlinkQuery {
    socket: Socket,
    sequence: u32,
    buffer: Vec<u8>,
}

impl std::fmt::Debug for NetlinkQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetlinkQuery").finish()
    }
}

impl NetlinkQuery {
    /// A query over `socket`.
    pub fn over(socket: Socket) -> Self {
        NetlinkQuery {
            socket,
            sequence: 0,
            buffer: vec![0; RECEIVE_BYTES],
        }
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
        self.socket.send(&message).context(SystemSnafu {
            what: "sending a dump request",
        })?;
        let mut out = Vec::new();
        loop {
            let read = self
                .socket
                .receive(&mut self.buffer[..])
                .context(SystemSnafu {
                    what: "reading a dump",
                })?;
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
        self.socket.send(&message).context(SystemSnafu {
            what: "sending a request",
        })?;
        loop {
            let read = self
                .socket
                .receive(&mut self.buffer[..])
                .context(SystemSnafu {
                    what: "reading an acknowledgement",
                })?;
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
        source: Option<std::net::IpAddr>,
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
        self.sockets(family, IPPROTO_TCP, None)
    }

    /// The `protocol` sockets of a family: every one, or with `marks` `(value, mask)` those
    /// whose mark matches.
    pub fn sockets(
        &mut self,
        family: Family,
        protocol: u8,
        marks: Option<(u32, u32)>,
    ) -> Result<Vec<SockEntry>> {
        self.dump(
            |sequence| sock_dump_request_of(family, protocol, marks, sequence),
            |payload| parse_sock_entry_of(protocol, payload),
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

/// The first half of the hub's part of a sweep pass: the TCP sockets on the pass's listener
/// ports, each family dumped and the pass's destroyed.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn sweep_hub_sockets(diag: &mut NetlinkQuery, pass: &SweepPass) -> Result<()> {
    for family in [Family::V4, Family::V6] {
        for socket in diag.tcp_sockets(family)? {
            if pass.owns_socket(&socket) {
                diag.destroy_socket(&socket)?;
            }
        }
    }
    Ok(())
}

/// The second half of the hub's part of a sweep pass: the conntrack entries of its zones.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn sweep_hub_conntrack(conntrack: &mut NetlinkQuery, pass: &SweepPass) -> Result<()> {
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

/// The root's part of a sweep pass: the conntrack entries from its transit addresses, one whole
/// dump or a filtered dump per source for IPv4 as the table's shape (`entries`, `buckets`, read
/// only where IPv4 sources wait) says, and one whole dump for IPv6 checked here.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn sweep_root_over(
    conntrack: &mut NetlinkQuery,
    shape: impl FnOnce() -> (Option<u64>, Option<u64>),
    pass: &SweepPass,
) -> Result<()> {
    let sources = pass.sources(Family::V4);
    if !sources.is_empty() {
        let (entries, buckets) = shape();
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

/// The hub's part of the purge at start: the conntrack entries of every zone no held generation
/// accounts for.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn purge_hub_conntrack(conntrack: &mut NetlinkQuery, purge: &Purge) -> Result<usize> {
    let mut purged = 0;
    for family in [Family::V4, Family::V6] {
        let mut entries = conntrack.conntrack_dump(family, None)?;
        entries.retain(|entry| purge.purges_hub_entry(entry));
        purged += conntrack.conntrack_delete(&entries)?;
    }
    Ok(purged)
}

/// The root's part of the purge at start: the conntrack entries from every pool address no held
/// generation accounts for, `uplink`'s kept. A family with no pool is not read.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn purge_root_conntrack(
    conntrack: &mut NetlinkQuery,
    purge: &Purge,
    uplink: &[std::net::IpAddr],
) -> Result<usize> {
    let mut purged = 0;
    for family in [Family::V4, Family::V6] {
        if !purge.has_pool(family) {
            continue;
        }
        let mut entries = conntrack.conntrack_dump(family, None)?;
        entries.retain(|entry| purge.purges_root_entry(entry, uplink));
        purged += conntrack.conntrack_delete(&entries)?;
    }
    Ok(purged)
}

/// An rtnetlink step whose object is there already counts as done.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn ignore_exists(result: std::result::Result<(), agentrun_rtnl::Error>) -> Result<()> {
    match result {
        Err(error) if exists(&error) => Ok(()),
        other => other.context(RtnlSnafu),
    }
}

/// The index of the link named `name`; none where no link has it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn link_named<T: Datagrams>(rtnl: &mut NetlinkSocket<T>, name: &str) -> Result<Option<u32>> {
    match rtnl.link_index(name) {
        Ok(index) => Ok(Some(index)),
        Err(error) if no_device(&error) => Ok(None),
        Err(error) => Err(error).context(RtnlSnafu),
    }
}

/// Adds each planned address to its link; an address there already is kept, a missing link
/// refused.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn add_addresses<T: Datagrams>(
    rtnl: &mut NetlinkSocket<T>,
    addresses: &[PlannedAddress],
) -> Result<()> {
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

/// Adds each planned route on its link: through a gateway, to the device, or a local route in
/// a table; a route there already is kept, a missing link refused.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn add_routes<T: Datagrams>(
    rtnl: &mut NetlinkSocket<T>,
    routes: &[PlannedRoute],
) -> Result<()> {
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

#[cfg(test)]
#[path = "exchange.test.rs"]
mod tests;
