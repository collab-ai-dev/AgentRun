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
    CtEntry, DumpPlan, IPPROTO_TCP, SockEntry, TableFill, TableShape, ct_delete_request,
    ct_dump_request, ct_stats_request, ipv4_dump_plan, parse_ct_entry, parse_ct_stats,
    parse_sock_entry_of, sock_destroy_request, sock_dump_request_of,
};
use crate::error::{ChannelSnafu, KernelSnafu, ReplySnafu, Result, RtnlSnafu, SystemSnafu};
use crate::joined::{BatchError, BatchSender};
use crate::links::{DeviceRoute, exists, no_device};
use crate::nft::model::{
    DumpedElement, TableRef, Transaction, counters_request, element_request, elements_request,
    parse_counter, parse_elements,
};
use crate::nft::netlink::{
    NFNL_MSG_BATCH_BEGIN, NFNL_MSG_BATCH_END, NLM_F_MULTI, NLMSG_DONE, NLMSG_ERROR,
    batch_delimiter, error_code, set_sequence, split,
};
use crate::plan::{PlannedAddress, PlannedRoute, RouteTarget};
use crate::sweep::{Purge, Purged, Refusal, Remnant, SweepPass};

/// The deletes one datagram carries: each is acknowledged alone, about 2 µs an entry.
pub const DELETES_JOINED: usize = 64;

/// `EPERM`: this process may delete nothing at all.
const EPERM: i32 = 1;

/// `EOPNOTSUPP`: the kernel does not do this to any object; for a socket's destroy, it was built
/// without `CONFIG_INET_DIAG_DESTROY`.
pub const EOPNOTSUPP: i32 = 95;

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
            close_aside(socket);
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

/// Closes `sockets` on a thread of its own. The close of any netfilter socket that was bound, one
/// for questions alone included, takes the namespace's nf_tables lock and waits there until the
/// kernel destroyed what earlier transactions removed: no caller closes one on its own time.
pub fn close_aside<S: Send + 'static>(sockets: S) {
    std::thread::spawn(move || drop(sockets));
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
        let mut out = Vec::new();
        self.dump_each(request, parse, |entry| {
            out.push(entry);
            Ok(())
        })?;
        Ok(out)
    }

    /// As [`NetlinkQuery::dump`], each answer handed to `each` as it comes: a table of millions
    /// is never held whole. Where `each` fails the rest of the answers is not read, and the
    /// socket takes no further dump.
    pub fn dump_each<T>(
        &mut self,
        request: impl FnOnce(u32) -> Vec<u8>,
        parse: impl Fn(&[u8]) -> Option<T>,
        mut each: impl FnMut(T) -> Result<()>,
    ) -> Result<()> {
        let sequence = self.next();
        let message = request(sequence);
        self.socket.send(&message).context(SystemSnafu {
            what: "sending a dump request",
        })?;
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
                    NLMSG_DONE => return Ok(()),
                    NLMSG_ERROR => {
                        let errno = error_code(message.payload).unwrap_or(0);
                        if errno == 0 {
                            return Ok(());
                        }
                        return KernelSnafu {
                            what: "a dump",
                            errno,
                        }
                        .fail();
                    }
                    _ => {
                        if let Some(entry) = parse(message.payload) {
                            each(entry)?;
                        }
                        if message.flags & NLM_F_MULTI == 0 {
                            return Ok(());
                        }
                    }
                }
            }
        }
    }

    /// The element of `set` in `table` whose key is `key`; none where the set holds none, or
    /// where either is not there.
    pub fn element(
        &mut self,
        table: &TableRef,
        set: &str,
        key: &[u8],
    ) -> Result<Option<DumpedElement>> {
        let request = |sequence| element_request(table, set, key, sequence);
        match self.dump(request, parse_elements) {
            Ok(answers) => Ok(answers
                .into_iter()
                .flatten()
                .find(|element| element.key == key)),
            Err(crate::error::NetError::Kernel { errno: ENOENT, .. }) => Ok(None),
            Err(error) => Err(error),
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

    /// How full the namespace's connection tracking table is. The kernel loads connection
    /// tracking for the first such question.
    pub fn conntrack_fill(&mut self) -> Result<TableFill> {
        self.dump(ct_stats_request, parse_ct_stats)?
            .into_iter()
            .next()
            .ok_or_else(|| {
                ReplySnafu {
                    reason: "no answer to how full the connection table is",
                }
                .build()
            })
    }

    /// The named counters of `table`, each with the packets it counted.
    pub fn counters(&mut self, table: &TableRef) -> Result<Vec<(String, u64)>> {
        self.dump(|sequence| counters_request(table, sequence), parse_counter)
    }

    /// The interfaces whose names are in the set `set` of `table`.
    pub fn interfaces_in(&mut self, table: &TableRef, set: &str) -> Result<Vec<String>> {
        let answers = self.dump(
            |sequence| elements_request(table, set, sequence),
            parse_elements,
        )?;
        let name = |key: Vec<u8>| {
            let end = key.iter().position(|b| *b == 0).unwrap_or(key.len());
            String::from_utf8_lossy(&key[..end]).into_owned()
        };
        Ok(answers
            .into_iter()
            .flatten()
            .map(|element| name(element.key))
            .collect())
    }

    /// Dumps the conntrack table of a family, or of both, whole or by one original source.
    pub fn conntrack_dump(
        &mut self,
        family: Option<Family>,
        source: Option<std::net::IpAddr>,
    ) -> Result<Vec<CtEntry>> {
        self.dump(
            |sequence| ct_dump_request(family, source, sequence),
            parse_ct_entry,
        )
    }

    /// The entries of the conntrack table of a family, or of both, whole or by one original
    /// source, that belong to something of the caller's, each with what it belongs to.
    pub fn conntrack_owned<T>(
        &mut self,
        family: Option<Family>,
        source: Option<std::net::IpAddr>,
        owner: impl Fn(&CtEntry) -> Option<T>,
    ) -> Result<Vec<(CtEntry, T)>> {
        let mut owned = Vec::new();
        self.dump_each(
            |sequence| ct_dump_request(family, source, sequence),
            parse_ct_entry,
            |entry| {
                if let Some(owner) = owner(&entry) {
                    owned.push((entry, owner));
                }
                Ok(())
            },
        )?;
        Ok(owned)
    }

    /// Deletes `objects`, [`DELETES_JOINED`] in a datagram: a refused one keeps none of the
    /// others. Answers the refused, each by its index and the kernel's reason; `ENOENT` (the
    /// object is gone already) counts as done. A reason that is the host's and no object's
    /// (`EPERM`, `EOPNOTSUPP`) fails the whole.
    pub fn delete_all<T>(
        &mut self,
        objects: &[T],
        request: impl Fn(&T, u32) -> Vec<u8>,
        what: &'static str,
    ) -> Result<Vec<(usize, i32)>> {
        let mut refused = Vec::new();
        for (chunk, first) in objects
            .chunks(DELETES_JOINED)
            .zip((0..).step_by(DELETES_JOINED))
        {
            let mut datagram = Vec::new();
            let mut waiting = Vec::with_capacity(chunk.len());
            for (index, object) in (first..).zip(chunk) {
                let sequence = self.next();
                datagram.extend_from_slice(&request(object, sequence));
                waiting.push((sequence, index));
            }
            self.socket.send(&datagram).context(SystemSnafu {
                what: "sending deletes",
            })?;
            while !waiting.is_empty() {
                let read = self
                    .socket
                    .receive(&mut self.buffer[..])
                    .context(SystemSnafu {
                        what: "reading the deletes' acknowledgements",
                    })?;
                let messages = split(&self.buffer[..read]).ok_or_else(|| {
                    ReplySnafu {
                        reason: "a malformed acknowledgement",
                    }
                    .build()
                })?;
                for message in messages {
                    let place = waiting
                        .iter()
                        .position(|(sequence, _)| *sequence == message.sequence);
                    let (Some(place), NLMSG_ERROR) = (place, message.kind) else {
                        continue;
                    };
                    let (_, index) = waiting.remove(place);
                    let errno = error_code(message.payload).unwrap_or(0);
                    if errno != 0 && errno != ENOENT {
                        refused.push((index, errno));
                    }
                }
            }
            let host = refused
                .iter()
                .find(|(_, errno)| matches!(*errno, EPERM | EOPNOTSUPP));
            if let Some((_, errno)) = host {
                return KernelSnafu {
                    what,
                    errno: *errno,
                }
                .fail();
            }
        }
        Ok(refused)
    }

    /// Deletes conntrack entries; answers the refused, each by what it belongs to.
    pub(crate) fn conntrack_delete<T: Copy>(
        &mut self,
        entries: &[(CtEntry, T)],
    ) -> Result<Vec<(T, i32)>> {
        // A delete with no tuple would empty the namespace's table.
        if entries.iter().any(|(entry, _)| entry.tuple.is_empty()) {
            return ReplySnafu {
                reason: "a conntrack entry with no tuple",
            }
            .fail();
        }
        let refused = self.delete_all(
            entries,
            |(entry, _), sequence| ct_delete_request(entry, sequence),
            "a conntrack delete",
        )?;
        Ok(refused
            .into_iter()
            .map(|(index, errno)| (entries[index].1, errno))
            .collect())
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

fn refusals<T>(
    refused: Vec<(T, i32)>,
    remnant: impl Fn(T) -> Remnant,
) -> impl Iterator<Item = Refusal> {
    refused.into_iter().map(move |(owner, errno)| Refusal {
        remnant: remnant(owner),
        errno,
    })
}

/// The first half of the hub's part of a sweep pass: the TCP sockets on the pass's listener
/// ports, each family dumped and the pass's destroyed. Answers those the kernel refused to
/// destroy.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn sweep_hub_sockets(diag: &mut NetlinkQuery, pass: &SweepPass) -> Result<Vec<Refusal>> {
    let mut refused = Vec::new();
    for family in [Family::V4, Family::V6] {
        let mut sockets = diag.tcp_sockets(family)?;
        sockets.retain(|socket| pass.owns_socket(socket));
        for (index, errno) in
            diag.delete_all(&sockets, sock_destroy_request, "a socket's destroy")?
        {
            refused.push(Refusal {
                remnant: Remnant::Zone(sockets[index].local_port),
                errno,
            });
        }
    }
    Ok(refused)
}

/// The second half of the hub's part of a sweep pass: the conntrack entries of its zones.
/// Answers those the kernel refused to delete.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn sweep_hub_conntrack(conntrack: &mut NetlinkQuery, pass: &SweepPass) -> Result<Vec<Refusal>> {
    let entries = conntrack.conntrack_owned(None, None, |entry| pass.zone_of(entry))?;
    let refused = conntrack.conntrack_delete(&entries)?;
    Ok(refusals(refused, Remnant::Zone).collect())
}

/// The root's part of a sweep pass: the conntrack entries from its transit addresses. One dump of
/// the whole table finds those of both families; a filtered dump for each IPv4 source is taken
/// where the table's `shape` (read only where IPv4 sources wait) says it is cheaper, with one
/// whole dump for IPv6, which is always checked here. Answers those the kernel refused to delete.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn sweep_root_over(
    conntrack: &mut NetlinkQuery,
    shape: impl FnOnce() -> TableShape,
    pass: &SweepPass,
) -> Result<Vec<Refusal>> {
    let owner = |entry: &CtEntry| pass.owns_root_entry(entry).then_some(entry.source);
    let sources = pass.sources(Family::V4);
    let v6 = !pass.sources(Family::V6).is_empty();
    let mut dumps: Vec<(Option<Family>, Option<std::net::IpAddr>)> = Vec::new();
    if sources.is_empty() {
        dumps.extend(v6.then_some((Some(Family::V6), None)));
    } else {
        match ipv4_dump_plan(sources.len(), shape()) {
            DumpPlan::Whole => dumps.push(((!v6).then_some(Family::V4), None)),
            DumpPlan::PerSource => {
                let filtered = sources.into_iter().map(|s| (Some(Family::V4), Some(s)));
                dumps.extend(filtered);
                dumps.extend(v6.then_some((Some(Family::V6), None)));
            }
        }
    }
    let mut refused = Vec::new();
    for (family, source) in dumps {
        let entries = conntrack.conntrack_owned(family, source, owner)?;
        refused.extend(refusals(
            conntrack.conntrack_delete(&entries)?,
            Remnant::Source,
        ));
    }
    Ok(refused)
}

/// A part of the purge at start, over one family's table or both: the entries `owner` names
/// something of are deleted.
fn purge_owned<T: Copy>(
    conntrack: &mut NetlinkQuery,
    family: Option<Family>,
    owner: impl Fn(&CtEntry) -> Option<T>,
    remnant: impl Fn(T) -> Remnant,
    purged: &mut Purged,
) -> Result<()> {
    let entries = conntrack.conntrack_owned(family, None, owner)?;
    let refused = conntrack.conntrack_delete(&entries)?;
    purged.deleted += entries.len() - refused.len();
    purged.refused.extend(refusals(refused, remnant));
    Ok(())
}

/// The hub's part of the purge at start: the conntrack entries of every zone no held generation
/// accounts for.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn purge_hub_conntrack(conntrack: &mut NetlinkQuery, purge: &Purge) -> Result<Purged> {
    let mut purged = Purged::default();
    let owner = |entry: &CtEntry| purge.stale_zone(entry);
    purge_owned(conntrack, None, owner, Remnant::Zone, &mut purged)?;
    Ok(purged)
}

/// The root's part of the purge at start: the conntrack entries from every pool address no held
/// generation accounts for, `uplink`'s kept. A family with no pool is not read.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn purge_root_conntrack(
    conntrack: &mut NetlinkQuery,
    purge: &Purge,
    uplink: &[std::net::IpAddr],
) -> Result<Purged> {
    let mut purged = Purged::default();
    for family in [Family::V4, Family::V6] {
        if !purge.has_pool(family) {
            continue;
        }
        purge_owned(
            conntrack,
            Some(family),
            |entry| {
                purge
                    .purges_root_entry(entry, uplink)
                    .then_some(entry.source)
            },
            Remnant::Source,
            &mut purged,
        )?;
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
