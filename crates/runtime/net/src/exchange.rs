//! The host network's netlink exchanges over [`Datagrams`]: the netfilter socket that sends
//! joined batches and attributes a refusal to its transaction, the dumps and deletes of the
//! sweep, and the rtnetlink steps of the hub's build. The kernel's sockets stand under them on
//! Linux ([`crate::sys`]), where the sweeps and the hub's steps run; a fake stands under them in
//! tests on any system.

use std::sync::Arc;

use agentrun_network_policy::Family;
use agentrun_rtnl::{AddressRequest, Datagrams, NetlinkSocket, RouteOrigin, RouteRequest};
use snafu::ResultExt;

use crate::conntrack::{
    CtEntry, IPPROTO_TCP, OnwardFlow, SockEntry, TableFill, ct_delete_onward, ct_delete_request,
    ct_dump_request, ct_stats_request, parse_ct_entry, parse_ct_stats, parse_sock_entry_of,
    sock_destroy_request, sock_dump_request_of,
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
    batch_delimiter, error_code, set_acknowledged, set_sequence, split,
};
use crate::plan::{PlannedAddress, PlannedRoute, RouteTarget};
use crate::sweep::{Purge, Purged, Refusal, SweepPass, SweptHub};

/// The deletes one datagram carries: each is acknowledged alone, about 2 µs an entry.
pub const DELETES_JOINED: usize = 64;

/// `EPERM`: this process may delete nothing at all.
const EPERM: i32 = 1;

/// `EOPNOTSUPP`: the kernel does not do this to any object; for a socket's destroy, it was built
/// without `CONFIG_INET_DIAG_DESTROY`.
pub const EOPNOTSUPP: i32 = 95;

/// The kernel's mark on an answer of a dump whose table changed meanwhile: what it said before may
/// miss an object, or have it twice.
const NLM_F_DUMP_INTR: u16 = 0x10;

/// Why a dump is no answer whose table never stood still.
const CHANGED: ReplySnafu<&str> = ReplySnafu {
    reason: "the kernel's table changed each time it was read out",
};

/// How often a dump is begun again that the kernel says is not consistent.
const DUMPS_AGAIN: usize = 5;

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
        // The last message alone asks for an acknowledgement, one datagram to read for them all:
        // the kernel answers once it has committed or given up the batch, in the messages' order,
        // and tells of a refusal unasked.
        let count: usize = transactions.iter().map(|messages| messages.len()).sum();
        // Each message's sequence number and the transaction it belongs to.
        let mut owners: Vec<(u32, usize)> = Vec::with_capacity(count);
        for (index, messages) in transactions.iter().enumerate() {
            for message in messages.iter() {
                let sequence = self.next();
                let mut message = message.clone();
                set_sequence(&mut message, sequence);
                set_acknowledged(&mut message, owners.len() + 1 == count);
                batch.extend_from_slice(&message);
                owners.push((sequence, index));
            }
        }
        let Some(&(last, _)) = owners.last() else {
            return Ok(());
        };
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
        loop {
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
                let errno = error_code(message.payload).unwrap_or(0);
                if errno == 0 {
                    if message.sequence == last {
                        return Ok(());
                    }
                    continue;
                }
                let owner = owners
                    .iter()
                    .find(|(sequence, _)| *sequence == message.sequence);
                let transaction = owner.map(|(_, transaction)| *transaction);
                if transaction.is_none() && ![begin, end].contains(&message.sequence) {
                    let reason = format!("errno {errno} for a message nobody sent");
                    return Err(BatchError::Socket(reason));
                }
                // What is wrong before the kernel reads the first message (a right this process
                // has not, a kernel with no such tables) and what fails the commit is said of
                // the batch's begin. The batch did not apply; the rest is not awaited.
                return Err(BatchError::Refused { transaction, errno });
            }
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

    fn reset(&mut self) {
        if let Some(socket) = self.socket.take() {
            close_aside(socket);
        }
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

    /// Sends a dump request built for its sequence number and parses each answer. A table that
    /// changed while the kernel read it out is read again.
    pub fn dump<T>(
        &mut self,
        request: impl Fn(u32) -> Vec<u8>,
        parse: impl Fn(&[u8]) -> Option<T>,
    ) -> Result<Vec<T>> {
        for _ in 0..=DUMPS_AGAIN {
            let mut out = Vec::new();
            let whole = self.dump_once(&request, &parse, |entry| {
                out.push(entry);
                Ok(())
            })?;
            if whole {
                return Ok(out);
            }
        }
        CHANGED.fail()
    }

    /// As [`NetlinkQuery::dump`], each answer handed to `each` as it comes: a table of millions
    /// is never held whole. Where `each` fails the rest of the answers is not read, and the
    /// socket takes no further dump.
    pub fn dump_each<T>(
        &mut self,
        request: impl FnOnce(u32) -> Vec<u8>,
        parse: impl Fn(&[u8]) -> Option<T>,
        each: impl FnMut(T) -> Result<()>,
    ) -> Result<()> {
        if self.dump_once(request, parse, each)? {
            Ok(())
        } else {
            CHANGED.fail()
        }
    }

    /// One dump; whether the table stood still while the kernel read it out. A dump that the
    /// kernel ends with an error is no answer: what it did not say would be taken for absent.
    fn dump_once<T>(
        &mut self,
        request: impl FnOnce(u32) -> Vec<u8>,
        parse: impl Fn(&[u8]) -> Option<T>,
        mut each: impl FnMut(T) -> Result<()>,
    ) -> Result<bool> {
        let mut stood = true;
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
                stood &= message.flags & NLM_F_DUMP_INTR == 0;
                match message.kind {
                    NLMSG_DONE | NLMSG_ERROR => {
                        let errno = error_code(message.payload).unwrap_or(0);
                        if errno == 0 {
                            return Ok(stood);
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
                            return Ok(stood);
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

    /// Dumps the conntrack table of a family, or of both.
    pub fn conntrack_dump(&mut self, family: Option<Family>) -> Result<Vec<CtEntry>> {
        self.dump(|sequence| ct_dump_request(family, sequence), parse_ct_entry)
    }

    /// The entries of the conntrack table, of both families, that belong to something of the
    /// caller's, each with what it belongs to.
    pub fn conntrack_owned<T>(
        &mut self,
        owner: impl Fn(&CtEntry) -> Option<T>,
    ) -> Result<Vec<(CtEntry, T)>> {
        let mut owned = Vec::new();
        self.dump_each(
            |sequence| ct_dump_request(None, sequence),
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

    /// Deletes the entries that this namespace has of `flows`, and answers how many the kernel
    /// refused. One that is gone counts as deleted.
    pub fn delete_onward(&mut self, flows: &[OnwardFlow]) -> Result<usize> {
        let refused = self.delete_all(flows, ct_delete_onward, "a direct flow's delete")?;
        Ok(refused.len())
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

fn refusals(refused: Vec<(u16, i32)>) -> impl Iterator<Item = Refusal> {
    let refused = refused.into_iter();
    refused.map(|(zone, errno)| Refusal { zone, errno })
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
                zone: sockets[index].local_port,
                errno,
            });
        }
    }
    Ok(refused)
}

/// The second half of the hub's part of a sweep pass: the conntrack entries of its zones.
/// Answers those the kernel refused to delete, and the flows the host has entries of.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn sweep_hub_conntrack(conntrack: &mut NetlinkQuery, pass: &SweepPass) -> Result<SweptHub> {
    let entries = conntrack.conntrack_owned(|entry| pass.zone_of(entry))?;
    let refused = conntrack.conntrack_delete(&entries)?;
    Ok(SweptHub {
        refused: refusals(refused).collect(),
        onward: onward_of(entries),
    })
}

fn onward_of(entries: Vec<(CtEntry, u16)>) -> Vec<OnwardFlow> {
    let entries = entries.into_iter();
    entries.filter_map(|(entry, _)| entry.onward).collect()
}

/// The first half of the purge at start: the hub's TCP sockets on the listeners' addresses at the
/// port of no held generation, which a worker that outlived the control process serves still.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn purge_hub_sockets(diag: &mut NetlinkQuery, purge: &Purge) -> Result<Purged> {
    let mut purged = Purged::default();
    for family in [Family::V4, Family::V6] {
        let mut sockets = diag.tcp_sockets(family)?;
        sockets.retain(|socket| purge.is_stale_socket(socket));
        let refused = diag.delete_all(&sockets, sock_destroy_request, "a socket's destroy")?;
        purged.sockets += sockets.len() - refused.len();
        let refusals = refused.into_iter().map(|(index, errno)| Refusal {
            zone: sockets[index].local_port,
            errno,
        });
        purged.refused.extend(refusals);
    }
    Ok(purged)
}

/// The second half of the purge at start: the hub's conntrack entries of every zone no held
/// generation accounts for.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn purge_hub_conntrack(conntrack: &mut NetlinkQuery, purge: &Purge) -> Result<Purged> {
    let entries = conntrack.conntrack_owned(|entry| purge.stale_zone(entry))?;
    let refused = conntrack.conntrack_delete(&entries)?;
    Ok(Purged {
        deleted: entries.len() - refused.len(),
        sockets: 0,
        refused: refusals(refused).collect(),
        onward: onward_of(entries),
    })
}

/// An rtnetlink step whose object is there already counts as done.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn ignore_exists(result: std::result::Result<(), agentrun_rtnl::Error>) -> Result<()> {
    match result {
        Err(error) if exists(&error) => Ok(()),
        other => other.context(RtnlSnafu),
    }
}

/// The index of the link named `name`, which the step before made or found.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn link_made<T: Datagrams>(rtnl: &mut NetlinkSocket<T>, name: &str) -> Result<u32> {
    link_named(rtnl, name)?.ok_or_else(|| {
        ChannelSnafu {
            reason: format!("the link {name} is missing"),
        }
        .build()
    })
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
        let index = link_made(rtnl, &planned.link)?;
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
/// a table. A route there already is replaced where `replaces` says so and kept otherwise; a
/// missing link is refused.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn add_routes<T: Datagrams>(
    rtnl: &mut NetlinkSocket<T>,
    routes: &[PlannedRoute],
    replaces: bool,
) -> Result<()> {
    for route in routes {
        let index = link_made(rtnl, &route.link)?;
        let result = match route.target {
            RouteTarget::Gateway(gateway) => rtnl.execute(&RouteRequest {
                index,
                gateway,
                destination: route.destination,
                origin: RouteOrigin::Boot,
                replaces,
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
