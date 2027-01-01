use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use agentrun_network_policy::Cidr;
use parking_lot::Mutex;

use super::*;
use crate::error::NetError;
use crate::ipam::{Ipam, IpamSettings, SlotGeneration};
use crate::nft::model::{Command, TableRef};
use crate::nft::netlink::{Attrs, NLM_F_ACK, raw_message};

type Script = Box<dyn FnMut(&[u8]) -> Vec<io::Result<Vec<u8>>> + Send>;
type BatchCheck = fn(&BatchError) -> bool;
type NetCheck = fn(&NetError) -> bool;

/// The kernel's side of fake netlink sockets: every message sent, the datagrams waiting to be
/// read, and the script that answers each message.
struct Wire {
    sent: Vec<Vec<u8>>,
    waiting: VecDeque<io::Result<Vec<u8>>>,
    script: Script,
    /// A send takes only part of a message.
    take_part: bool,
    opened: usize,
}

#[derive(Clone)]
struct Kernel(Arc<Mutex<Wire>>);

impl Kernel {
    fn new(script: impl FnMut(&[u8]) -> Vec<io::Result<Vec<u8>>> + Send + 'static) -> Self {
        Kernel(Arc::new(Mutex::new(Wire {
            sent: Vec::new(),
            waiting: VecDeque::new(),
            script: Box::new(script),
            take_part: false,
            opened: 0,
        })))
    }

    fn socket(&self) -> Socket {
        Box::new(FakeSocket(self.clone()))
    }

    fn opener(&self) -> Opener {
        let kernel = self.clone();
        Box::new(move || {
            kernel.0.lock().opened += 1;
            Ok(kernel.socket())
        })
    }

    fn sent(&self) -> Vec<Vec<u8>> {
        self.0.lock().sent.clone()
    }

    fn opened(&self) -> usize {
        self.0.lock().opened
    }
}

struct FakeSocket(Kernel);

impl Datagrams for FakeSocket {
    fn send(&mut self, message: &[u8]) -> io::Result<usize> {
        let mut wire = self.0.0.lock();
        wire.sent.push(message.to_vec());
        let answers = (wire.script)(message);
        wire.waiting.extend(answers);
        Ok(if wire.take_part { 1 } else { message.len() })
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let datagram = self
            .0
            .0
            .lock()
            .waiting
            .pop_front()
            .unwrap_or_else(|| Err(io::Error::from_raw_os_error(EAGAIN)))?;
        buffer[..datagram.len()].copy_from_slice(&datagram);
        Ok(datagram.len())
    }
}

/// The messages of a sent datagram (or batch): kind, sequence, payload.
fn messages(bytes: &[u8]) -> Vec<(u16, u32, Vec<u8>)> {
    split(bytes)
        .unwrap()
        .into_iter()
        .map(|m| (m.kind, m.sequence, m.payload.to_vec()))
        .collect()
}

/// The kernel's acknowledgement (0) or refusal (a positive errno) of message `sequence`.
fn answer(sequence: u32, errno: i32) -> Vec<u8> {
    let mut payload = (-errno).to_ne_bytes().to_vec();
    payload.extend_from_slice(&[0u8; 16]);
    raw_message(NLMSG_ERROR, 0, sequence, &payload)
}

/// A message whose length runs past its datagram: malformed. (Bytes short of a header are no
/// message at all, and are skipped.)
fn overlong() -> Vec<u8> {
    let mut bytes = raw_message(NLMSG_ERROR, 0, 1, &[0u8; 4]);
    bytes[0..4].copy_from_slice(&100u32.to_ne_bytes());
    bytes
}

fn done(sequence: u32) -> Vec<u8> {
    raw_message(NLMSG_DONE, NLM_F_MULTI, sequence, &0i32.to_ne_bytes())
}

/// Answers a batch as the kernel does, a datagram each: the messages that ask for an
/// acknowledgement, and the one at `refuse` (counted from the first after the batch's begin)
/// with `errno`, asked or not.
fn acknowledge_batch(refuse: Option<(usize, i32)>) -> Script {
    Box::new(move |batch| {
        let parsed = split(batch).unwrap();
        let mut answers = Vec::new();
        for (index, message) in parsed[1..parsed.len() - 1].iter().enumerate() {
            let errno = refuse
                .filter(|(at, _)| *at == index)
                .map(|(_, errno)| errno);
            if errno.is_some() || message.flags & NLM_F_ACK != 0 {
                answers.push(Ok(answer(message.sequence, errno.unwrap_or(0))));
            }
        }
        answers
    })
}

/// A transaction of messages with these payloads (each a multiple of 4 bytes, as the kernel
/// aligns them).
fn transaction(messages: &[&[u8]]) -> Arc<Vec<Vec<u8>>> {
    Arc::new(
        messages
            .iter()
            .map(|payload| raw_message(0x0a00, 0x1, 0, payload))
            .collect(),
    )
}

#[test]
fn a_batch_is_framed_numbered_and_acknowledged_once() {
    let kernel = Kernel::new(|_| Vec::new());
    kernel.0.lock().script = acknowledge_batch(None);
    let mut socket = NfSocket::with_opener(kernel.opener());
    let first = transaction(&[b"one!", b"two!"]);
    let second = transaction(&[b"thre"]);
    socket.send(&[first, second]).unwrap();
    let sent = kernel.sent();
    assert_eq!(sent.len(), 1);
    let parsed = messages(&sent[0]);
    let kinds: Vec<u16> = parsed.iter().map(|m| m.0).collect();
    assert_eq!(
        kinds,
        [
            NFNL_MSG_BATCH_BEGIN,
            0x0a00,
            0x0a00,
            0x0a00,
            NFNL_MSG_BATCH_END
        ]
    );
    // Each message is renumbered in order, between the delimiters' numbers.
    let sequences: Vec<u32> = parsed.iter().map(|m| m.1).collect();
    assert_eq!(sequences, [1, 2, 3, 4, 5]);
    // The last asks for all of them: one answer to read, and none is left for the next batch.
    let asks = split(&sent[0]).unwrap();
    let asks: Vec<bool> = asks.iter().map(|m| m.flags & NLM_F_ACK != 0).collect();
    assert_eq!(asks, [false, false, false, true, false]);
    assert!(kernel.0.lock().waiting.is_empty());
    assert_eq!(parsed[1].2, b"one!");
    assert_eq!(parsed[3].2, b"thre");
    // The next batch reuses the socket and goes on counting.
    socket.send(&[transaction(&[b"four"])]).unwrap();
    assert_eq!(messages(&kernel.sent()[1])[0].1, 6);
    assert_eq!(kernel.opened(), 1);
}

#[test]
fn a_refusal_names_its_transaction_and_the_socket_is_made_again() {
    let kernel = Kernel::new(|_| Vec::new());
    kernel.0.lock().script = acknowledge_batch(Some((2, 22)));
    let mut socket = NfSocket::with_opener(kernel.opener());
    let outcome = socket.send(&[transaction(&[b"aaaa", b"bbbb"]), transaction(&[b"cccc"])]);
    match outcome {
        Err(BatchError::Refused { transaction, errno }) => {
            assert_eq!(transaction, Some(1));
            assert_eq!(errno, 22);
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    kernel.0.lock().script = acknowledge_batch(None);
    socket.send(&[transaction(&[b"dddd"])]).unwrap();
    assert_eq!(kernel.opened(), 2);
}

/// Without the right to change the tables, or without the tables, the kernel answers the batch's
/// begin and says nothing more: a wait for the rest would end as "unanswered" and hide why.
#[test]
fn a_batch_refused_before_its_first_message_is_refused_at_once() {
    let kernel = Kernel::new(|batch| vec![Ok(answer(messages(batch)[0].1, EPERM))]);
    let mut socket = NfSocket::with_opener(kernel.opener());
    let outcome = socket.send(&[transaction(&[b"aaaa"]), transaction(&[b"bbbb"])]);
    assert_eq!(
        outcome,
        Err(BatchError::Refused {
            transaction: None,
            errno: EPERM
        })
    );
    // An error for a message that was never sent is no answer to this batch.
    let kernel = Kernel::new(|_| vec![Ok(answer(999, EPERM))]);
    let mut socket = NfSocket::with_opener(kernel.opener());
    let outcome = socket.send(&[transaction(&[b"aaaa"])]);
    assert!(
        matches!(&outcome, Err(BatchError::Socket(reason)) if reason.contains("nobody sent")),
        "{outcome:?}"
    );
}

/// A commit that fails after every message was taken is told of the batch's begin, before the
/// acknowledgement of the last message.
#[test]
fn a_batch_whose_commit_fails_is_refused_though_its_last_message_is_acknowledged() {
    let kernel = Kernel::new(|batch| {
        let parsed = messages(batch);
        vec![Ok(answer(parsed[0].1, 28)), Ok(answer(parsed[2].1, 0))]
    });
    let mut socket = NfSocket::with_opener(kernel.opener());
    let outcome = socket.send(&[transaction(&[b"aaaa", b"bbbb"])]);
    let expected = BatchError::Refused {
        transaction: None,
        errno: 28,
    };
    assert_eq!(outcome, Err(expected));
}

/// What a send left half read answers no later one.
#[test]
fn a_socket_reset_is_made_again() {
    let kernel = Kernel::new(|_| Vec::new());
    kernel.0.lock().script = acknowledge_batch(None);
    let mut socket = NfSocket::with_opener(kernel.opener());
    socket.send(&[transaction(&[b"aaaa"])]).unwrap();
    socket.reset();
    socket.send(&[transaction(&[b"bbbb"])]).unwrap();
    assert_eq!(kernel.opened(), 2);
}

#[test]
fn acknowledgements_may_come_in_pieces_among_other_messages() {
    let kernel = Kernel::new(|batch| {
        let parsed = messages(batch);
        let mut first = answer(999, 0);
        first.extend(raw_message(0x0a01, 0, parsed[1].1, b"note"));
        first.extend(answer(parsed[1].1, 0));
        vec![Ok(first), Ok(answer(parsed[2].1, 0))]
    });
    let mut socket = NfSocket::with_opener(kernel.opener());
    socket.send(&[transaction(&[b"xxxx", b"yyyy"])]).unwrap();
}

#[test]
fn a_lost_or_missing_answer_and_a_broken_socket_are_told_apart() {
    let cases: Vec<(Script, bool, BatchCheck)> = vec![
        (
            Box::new(|_| vec![Err(io::Error::from_raw_os_error(ENOBUFS))]),
            false,
            |e| matches!(e, BatchError::AcknowledgementsLost),
        ),
        (Box::new(|_| Vec::new()), false, |e| {
            matches!(e, BatchError::Unanswered)
        }),
        (
            Box::new(|_| vec![Err(io::Error::from_raw_os_error(9))]),
            false,
            |e| matches!(e, BatchError::Socket(_)),
        ),
        (
            Box::new(|_| vec![Ok(overlong())]),
            false,
            |e| matches!(e, BatchError::Socket(reason) if reason == "a malformed answer"),
        ),
        (
            Box::new(|_| Vec::new()),
            true,
            |e| matches!(e, BatchError::Socket(reason) if reason.contains("part of a batch")),
        ),
    ];
    for (script, take_part, expected) in cases {
        let kernel = Kernel::new(|_| Vec::new());
        {
            let mut wire = kernel.0.lock();
            wire.script = script;
            wire.take_part = take_part;
        }
        let mut socket = NfSocket::with_opener(kernel.opener());
        let error = socket.send(&[transaction(&[b"mmmm"])]).unwrap_err();
        assert!(expected(&error), "{error:?}");
        assert!(socket.socket.is_none(), "a failed socket is reaped");
    }
    // A socket that cannot be opened fails the send, and the next send tries again.
    let mut socket = NfSocket::with_opener(Box::new(|| {
        crate::error::UnansweredSnafu { what: "an open" }.fail()
    }));
    assert!(matches!(
        socket.send(&[transaction(&[b"mmmm"])]),
        Err(BatchError::Socket(_))
    ));
}

fn one_table() -> Transaction {
    let mut transaction = Transaction::new();
    transaction.push(Command::AddTable {
        table: TableRef::inet("ar_test"),
        comment: None,
    });
    transaction
}

#[test]
fn a_transaction_alone_maps_each_failure_to_its_error() {
    let refuse: Script = Box::new(|batch| {
        let parsed = messages(batch);
        vec![Ok(answer(parsed[1].1, 1))]
    });
    let cases: Vec<(Script, NetCheck)> = vec![
        (
            refuse,
            |e| matches!(e, NetError::Kernel { errno: 1, what, .. } if *what == "the test table"),
        ),
        (
            Box::new(|_| vec![Err(io::Error::from_raw_os_error(ENOBUFS))]),
            |e| matches!(e, NetError::Kernel { errno: ENOBUFS, .. }),
        ),
        (Box::new(|_| Vec::new()), |e| {
            matches!(e, NetError::Unanswered { .. })
        }),
        (
            Box::new(|_| vec![Err(io::Error::from_raw_os_error(9))]),
            |e| matches!(e, NetError::System { .. }),
        ),
    ];
    for (script, expected) in cases {
        let kernel = Kernel::new(|_| Vec::new());
        kernel.0.lock().script = script;
        let mut socket = NfSocket::with_opener(kernel.opener());
        let error = apply_alone(&mut socket, &one_table(), "the test table").unwrap_err();
        assert!(expected(&error), "{error:?}");
    }
    // The transaction's messages are what goes between the delimiters.
    let kernel = Kernel::new(|_| Vec::new());
    kernel.0.lock().script = acknowledge_batch(None);
    let mut socket = NfSocket::with_opener(kernel.opener());
    apply_alone(&mut socket, &one_table(), "the test table").unwrap();
    let parsed = messages(&kernel.sent()[0]);
    let mut encoded = one_table().encode();
    set_sequence(&mut encoded[0], 2);
    assert_eq!(raw_parts(&encoded[0]), parsed[1]);
    // Nothing to apply sends nothing.
    apply_alone(&mut socket, &Transaction::new(), "nothing").unwrap();
    assert_eq!(kernel.sent().len(), 1);
}

fn raw_parts(message: &[u8]) -> (u16, u32, Vec<u8>) {
    messages(message).remove(0)
}

/// A dump's answer: each payload a message of the dump, `NLM_F_MULTI` set.
fn dumped(sequence: u32, payloads: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for payload in payloads {
        out.extend(raw_message(0x0100, NLM_F_MULTI, sequence, payload));
    }
    out
}

#[test]
fn a_dump_reads_its_own_messages_until_done() {
    let kernel = Kernel::new(|request| {
        let sequence = messages(request)[0].1;
        vec![
            Ok(dumped(sequence, &[b"aaaa", b"skip", b"bbbb"])),
            Ok(dumped(sequence + 7, &[b"strn"])),
            Ok([dumped(sequence, &[b"cccc"]), done(sequence)].concat()),
        ]
    });
    let mut query = NetlinkQuery::over(kernel.socket());
    let found = query
        .dump(
            |sequence| raw_message(0x0101, 0x301, sequence, b"qqqq"),
            |payload| (payload != b"skip").then(|| payload.to_vec()),
        )
        .unwrap();
    assert_eq!(
        found,
        [b"aaaa".to_vec(), b"bbbb".to_vec(), b"cccc".to_vec()]
    );
    assert_eq!(
        messages(&kernel.sent()[0])[0],
        (0x0101, 1, b"qqqq".to_vec())
    );
}

#[test]
fn a_dump_ends_at_a_single_message_an_acknowledgement_or_a_refusal() {
    let single = Kernel::new(|request| {
        let sequence = messages(request)[0].1;
        vec![Ok(raw_message(0x0100, 0, sequence, b"only"))]
    });
    let mut query = NetlinkQuery::over(single.socket());
    let found = query
        .dump(|s| raw_message(1, 0, s, b""), |p| Some(p.to_vec()))
        .unwrap();
    assert_eq!(found, [b"only".to_vec()]);

    let acknowledged = Kernel::new(|request| vec![Ok(answer(messages(request)[0].1, 0))]);
    let mut query = NetlinkQuery::over(acknowledged.socket());
    let found = query
        .dump(|s| raw_message(1, 0, s, b""), |p| Some(p.to_vec()))
        .unwrap();
    assert!(found.is_empty());

    let refused = Kernel::new(|request| vec![Ok(answer(messages(request)[0].1, 95))]);
    let mut query = NetlinkQuery::over(refused.socket());
    let error = query
        .dump(|s| raw_message(1, 0, s, b""), |p| Some(p.to_vec()))
        .unwrap_err();
    assert!(
        matches!(error, NetError::Kernel { errno: 95, .. }),
        "{error:?}"
    );

    let malformed = Kernel::new(|_| vec![Ok(overlong())]);
    let mut query = NetlinkQuery::over(malformed.socket());
    let error = query
        .dump(|s| raw_message(1, 0, s, b""), |p| Some(p.to_vec()))
        .unwrap_err();
    assert!(matches!(error, NetError::Reply { .. }), "{error:?}");

    let silent = Kernel::new(|_| Vec::new());
    let mut query = NetlinkQuery::over(silent.socket());
    let error = query
        .dump(|s| raw_message(1, 0, s, b""), |p| Some(p.to_vec()))
        .unwrap_err();
    assert!(matches!(error, NetError::System { .. }), "{error:?}");
}

#[test]
fn a_dump_that_ends_with_an_error_or_is_never_whole_is_no_answer() {
    let ask = |kernel: &Kernel| {
        NetlinkQuery::over(kernel.socket())
            .dump(|s| raw_message(1, 0, s, b""), |p| Some(p.to_vec()))
    };
    // As sock_diag ends one of a protocol whose module is not there.
    let ended = Kernel::new(|request| {
        let sequence = messages(request)[0].1;
        let end = raw_message(NLMSG_DONE, NLM_F_MULTI, sequence, &(-2i32).to_ne_bytes());
        vec![Ok([dumped(sequence, &[b"aaaa"]), end].concat())]
    });
    let error = ask(&ended).unwrap_err();
    assert!(
        matches!(error, NetError::Kernel { errno: ENOENT, .. }),
        "{error:?}"
    );

    // One whose table changed is read again, and nothing of the first is kept.
    let changing = |times: usize| {
        let mut asked = 0;
        Kernel::new(move |request| {
            let sequence = messages(request)[0].1;
            asked += 1;
            let changed = if asked <= times { NLM_F_DUMP_INTR } else { 0 };
            let row = raw_message(0x0100, NLM_F_MULTI | changed, sequence, b"aaaa");
            vec![Ok([row, done(sequence)].concat())]
        })
    };
    let once = changing(1);
    assert_eq!(ask(&once).unwrap(), [b"aaaa".to_vec()]);
    assert_eq!(once.sent().len(), 2);
    let always = changing(usize::MAX);
    assert!(matches!(ask(&always), Err(NetError::Reply { .. })));
    assert_eq!(always.sent().len(), 1 + DUMPS_AGAIN);
}

#[test]
fn an_element_that_is_not_there_is_none_and_no_failure() {
    let table = TableRef::inet("ar_policy_node-a");
    for (errno, found) in [(ENOENT, Some(None)), (16, None)] {
        let kernel = Kernel::new(move |request| vec![Ok(answer(messages(request)[0].1, errno))]);
        let mut query = NetlinkQuery::over(kernel.socket());
        let element = query.element(&table, "binding_states", &[1, 2, 3, 4]);
        assert_eq!(element.ok(), found, "{errno}");
    }
    // The kernel's answer names the element as a listing does.
    let kernel = Kernel::new(|request| {
        let asked = messages(request).remove(0);
        vec![Ok(raw_message(0x0a0c, 0, asked.1, &asked.2))]
    });
    let mut query = NetlinkQuery::over(kernel.socket());
    let element = query.element(&table, "binding_states", &[1, 2, 3, 4]);
    let element = element.unwrap().unwrap();
    assert_eq!((element.key, element.comment), (vec![1, 2, 3, 4], None));
}

#[test]
fn a_request_counts_an_object_gone_already_as_done() {
    for (errno, ok) in [(0, true), (ENOENT, true), (16, false)] {
        let kernel = Kernel::new(move |request| {
            let sequence = messages(request)[0].1;
            vec![Ok(
                [answer(sequence + 1, 0), answer(sequence, errno)].concat()
            )]
        });
        let mut query = NetlinkQuery::over(kernel.socket());
        let outcome = query.request(|s| raw_message(2, 0x5, s, b""), "a delete");
        assert_eq!(outcome.is_ok(), ok, "errno {errno}: {outcome:?}");
        if let Err(error) = outcome {
            assert!(
                matches!(error, NetError::Kernel { errno: 16, what, .. } if what == "a delete")
            );
        }
    }
}

fn generations(count: usize) -> Vec<SlotGeneration> {
    let mut ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(Cidr::parse("10.240.0.0/16").unwrap()),
        ipv6_pool: Some(Cidr::parse("fd42:7362:6e61::/48").unwrap()),
        max_network_slots: 64,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    let now = Instant::now();
    (0..count).map(|_| ipam.allocate(now).unwrap()).collect()
}

/// A socket as sock_diag dumps it: `inet_diag_msg` with its identity.
fn sock_payload(v6: bool, local: IpAddr, port: u16) -> Vec<u8> {
    let mut payload = vec![if v6 { 10 } else { 2 }, 6, 0, 0];
    let mut id = [0u8; 48];
    id[0..2].copy_from_slice(&port.to_be_bytes());
    id[2..4].copy_from_slice(&50_000u16.to_be_bytes());
    match local {
        IpAddr::V4(v4) => id[4..8].copy_from_slice(&v4.octets()),
        IpAddr::V6(v6) => id[4..20].copy_from_slice(&v6.octets()),
    }
    payload.extend_from_slice(&id);
    payload.resize(72, 0);
    payload
}

/// A conntrack entry as ctnetlink dumps it, from `source` in `zone`.
fn ct_payload(source: IpAddr, zone: u16) -> Vec<u8> {
    let (family, bytes) = match source {
        IpAddr::V4(v4) => (2u8, v4.octets().to_vec()),
        IpAddr::V6(v6) => (10u8, v6.octets().to_vec()),
    };
    let (src_kind, dst_kind, other) = if family == 2 {
        (1, 2, vec![1u8, 1, 1, 1])
    } else {
        (3, 4, vec![0u8; 16])
    };
    let mut attrs = Attrs::new();
    attrs
        .begin(1)
        .begin(1)
        .bytes(src_kind, &bytes)
        .bytes(dst_kind, &other)
        .end();
    attrs.begin(2).u8(1, 6).be16(2, 4_000).be16(3, 443).end();
    if zone != 0 {
        attrs.be16(3, zone);
    }
    attrs.end();
    attrs.be32(8, 0).be32(12, 7);
    let mut payload = vec![family, 0, 0, 0];
    payload.extend_from_slice(&attrs.into_bytes());
    payload
}

/// A kernel whose dumps answer from `tables` by the request's kind and family, and that
/// acknowledges every delete and destroy, recording each.
fn table_kernel(tables: BTreeMap<(u16, u8), Vec<Vec<u8>>>) -> Kernel {
    Kernel::new(move |request| {
        let (kind, sequence, payload) = messages(request).remove(0);
        match tables.get(&(kind, payload[0])) {
            Some(rows) => {
                let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
                vec![Ok([dumped(sequence, &rows), done(sequence)].concat())]
            }
            None => vec![Ok(messages(request)
                .iter()
                .flat_map(|message| answer(message.1, 0))
                .collect())],
        }
    })
}

const SOCK_DUMP: u16 = 20;
const CT_GET: u16 = (1 << 8) | 1;
const CT_DELETE: u16 = (1 << 8) | 2;

#[test]
fn the_hub_sweep_destroys_the_pass_sockets_and_deletes_its_zones_entries() {
    let gens = generations(2);
    let pass = SweepPass::new(vec![gens[1]]);
    let mine = gens[1].listener_port();
    let theirs = gens[0].listener_port();
    let listener4 = IpAddr::V4(crate::hub::LISTENER4);
    let listener6 = IpAddr::V6(crate::hub::LISTENER6);
    let mut tables = BTreeMap::new();
    tables.insert(
        (SOCK_DUMP, 2),
        vec![
            sock_payload(false, listener4, mine),
            sock_payload(false, listener4, theirs),
            sock_payload(false, "10.0.0.1".parse().unwrap(), mine),
        ],
    );
    tables.insert((SOCK_DUMP, 10), vec![sock_payload(true, listener6, mine)]);
    let diag = table_kernel(tables);
    sweep_hub_sockets(&mut NetlinkQuery::over(diag.socket()), &pass).unwrap();
    let destroyed: Vec<(u16, u8)> = diag
        .sent()
        .iter()
        .map(|m| messages(m).remove(0))
        .filter(|m| m.0 == crate::conntrack::SOCK_DESTROY)
        .map(|m| (m.0, m.2[0]))
        .collect();
    assert_eq!(
        destroyed.len(),
        2,
        "one socket of each family is the pass's"
    );

    let peer: IpAddr = "169.254.0.21".parse().unwrap();
    let mut tables = BTreeMap::new();
    tables.insert(
        (CT_GET, 0),
        vec![
            ct_payload(peer, gens[1].zone.get()),
            ct_payload(peer, gens[0].zone.get()),
            ct_payload(peer, 0),
        ],
    );
    let conntrack = table_kernel(tables);
    sweep_hub_conntrack(&mut NetlinkQuery::over(conntrack.socket()), &pass).unwrap();
    let kinds: Vec<u16> = conntrack.sent().iter().map(|m| messages(m)[0].0).collect();
    assert_eq!(kinds, [CT_GET, CT_DELETE], "one walk for both families");
}

/// A hub whose table holds the entries of `zones` in order, that answers each delete as `errno`
/// says by its place in the order the deletes came, one datagram of answers for each `split` of
/// them and the last delete's first.
fn deleting_kernel(
    zones: Vec<u16>,
    split: usize,
    errno: impl Fn(usize) -> i32 + Send + 'static,
) -> Kernel {
    let peer: IpAddr = "169.254.0.21".parse().unwrap();
    let mut seen = 0;
    Kernel::new(move |request| {
        let asked = messages(request);
        let (kind, sequence, payload) = asked[0].clone();
        if kind == CT_GET {
            let rows: Vec<Vec<u8>> = if payload[0] == 0 {
                zones.iter().map(|zone| ct_payload(peer, *zone)).collect()
            } else {
                Vec::new()
            };
            let rows: Vec<&[u8]> = rows.iter().map(Vec::as_slice).collect();
            return vec![Ok([dumped(sequence, &rows), done(sequence)].concat())];
        }
        let mut answers: Vec<Vec<u8>> = asked
            .iter()
            .map(|message| {
                seen += 1;
                answer(message.1, errno(seen - 1))
            })
            .collect();
        answers.reverse();
        answers
            .chunks(split)
            .map(|part| Ok(part.concat()))
            .collect()
    })
}

#[test]
fn deletes_go_many_to_a_datagram_and_a_refused_one_keeps_none_of_the_others() {
    let gens = generations(3);
    let zone = |place: usize| gens[place * 3 / 130].zone.get();
    let zones: Vec<u16> = (0..130).map(zone).collect();
    let pass = SweepPass::new(gens.clone());
    for split in [64, 7, 1] {
        // The 65th is refused, and one that went already is no refusal.
        let kernel = deleting_kernel(zones.clone(), split, |place| match place {
            64 => 16,
            90 => ENOENT,
            _ => 0,
        });
        let swept = sweep_hub_conntrack(&mut NetlinkQuery::over(kernel.socket()), &pass).unwrap();
        assert_eq!(
            swept.refused,
            [Refusal {
                zone: zone(64),
                errno: 16
            }]
        );
        let deletes: Vec<usize> = kernel
            .sent()
            .iter()
            .map(|datagram| messages(datagram))
            .filter(|asked| asked[0].0 == CT_DELETE)
            .map(|asked| asked.len())
            .collect();
        assert_eq!(deletes, [64, 64, 2]);
    }
}

#[test]
fn a_reason_that_is_the_hosts_fails_the_whole_pass() {
    let gens = generations(2);
    let zones: Vec<u16> = gens.iter().map(|g| g.zone.get()).collect();
    for errno in [1, EOPNOTSUPP] {
        let kernel = deleting_kernel(zones.clone(), 64, move |_| errno);
        let pass = SweepPass::new(gens.clone());
        let outcome = sweep_hub_conntrack(&mut NetlinkQuery::over(kernel.socket()), &pass);
        assert!(
            matches!(outcome, Err(NetError::Kernel { errno: told, .. }) if told == errno),
            "{outcome:?}"
        );
    }
}

#[test]
fn the_purge_names_the_zone_of_an_entry_the_kernel_keeps() {
    let gens = generations(3);
    let zones: Vec<u16> = gens.iter().map(|g| g.zone.get()).collect();
    let purge = Purge::new([zones[0]]);
    let kernel = deleting_kernel(zones.clone(), 64, |place| if place == 1 { 16 } else { 0 });
    let purged = purge_hub_conntrack(&mut NetlinkQuery::over(kernel.socket()), &purge).unwrap();
    assert_eq!(purged.deleted, 1);
    assert_eq!(
        purged.refused,
        [Refusal {
            zone: zones[2],
            errno: 16
        }]
    );
}

#[test]
fn the_purge_deletes_the_entries_of_stale_zones_alone() {
    let gens = generations(2);
    let purge = Purge::new([gens[0].zone.get()]);
    let peer: IpAddr = "169.254.0.21".parse().unwrap();
    let mut tables = BTreeMap::new();
    tables.insert(
        (CT_GET, 0),
        vec![
            ct_payload(peer, gens[0].zone.get()),
            ct_payload(peer, gens[1].zone.get()),
            ct_payload(peer, 0),
        ],
    );
    let hub = table_kernel(tables);
    let purged = purge_hub_conntrack(&mut NetlinkQuery::over(hub.socket()), &purge).unwrap();
    assert_eq!((purged.deleted, purged.refused.len()), (1, 0));
    let kinds: Vec<u16> = hub.sent().iter().map(|m| messages(m)[0].0).collect();
    assert_eq!(kinds, [CT_GET, CT_DELETE]);
}

#[test]
fn the_purge_destroys_the_listeners_of_stale_ports_alone() {
    let gens = generations(2);
    let purge = Purge::new([gens[0].zone.get()]);
    let listener4 = IpAddr::V4(crate::hub::LISTENER4);
    let listener6 = IpAddr::V6(crate::hub::LISTENER6);
    let (held, stale) = (gens[0].listener_port(), gens[1].listener_port());
    let mut tables = BTreeMap::new();
    let rows = vec![
        sock_payload(false, listener4, held),
        sock_payload(false, listener4, stale),
        sock_payload(false, "10.0.0.1".parse().unwrap(), stale),
    ];
    tables.insert((SOCK_DUMP, 2), rows);
    let rows = vec![sock_payload(true, listener6, stale)];
    tables.insert((SOCK_DUMP, 10), rows);
    let diag = table_kernel(tables);
    let purged = purge_hub_sockets(&mut NetlinkQuery::over(diag.socket()), &purge).unwrap();
    assert_eq!((purged.sockets, purged.refused.len()), (2, 0));
    let asked = diag.sent();
    let destroyed = asked.iter().map(|sent| messages(sent).remove(0));
    let destroyed = destroyed.filter(|sent| sent.0 == crate::conntrack::SOCK_DESTROY);
    assert_eq!(destroyed.count(), 2);
}

/// An rtnetlink kernel with the links of `links`: a link query answers the index or `ENODEV`;
/// every other request is acknowledged, or refused with the errno `refuse` gives its kind.
fn rtnl_kernel(
    links: &[(&str, i32)],
    refuse: impl Fn(u16) -> i32 + Send + 'static,
) -> (agentrun_rtnl::NetlinkSocket<FakeSocket>, Kernel) {
    let links: BTreeMap<String, i32> = links.iter().map(|(n, i)| (n.to_string(), *i)).collect();
    let kernel = Kernel::new(move |request| {
        let (kind, sequence, payload) = messages(request).remove(0);
        if kind == 18 {
            let attrs = crate::nft::netlink::attrs(&payload[16..]).unwrap();
            let name = crate::nft::netlink::find(&attrs, 3).unwrap().value;
            let name = String::from_utf8_lossy(name.strip_suffix(&[0]).unwrap_or(name));
            return match links.get(name.as_ref()) {
                Some(index) => {
                    let mut body = vec![0u8; 4];
                    body.extend_from_slice(&index.to_ne_bytes());
                    body.extend_from_slice(&[0u8; 8]);
                    vec![Ok(raw_message(16, 0, sequence, &body))]
                }
                None => vec![Ok(answer(sequence, 19))],
            };
        }
        vec![Ok(answer(sequence, refuse(kind)))]
    });
    (
        agentrun_rtnl::NetlinkSocket::over(FakeSocket(kernel.clone())),
        kernel,
    )
}

#[test]
fn a_link_is_found_or_missing_and_other_refusals_pass_through() {
    let (mut rtnl, _) = rtnl_kernel(&[("uplink0", 4)], |_| 0);
    assert_eq!(link_named(&mut rtnl, "uplink0").unwrap(), Some(4));
    assert_eq!(link_named(&mut rtnl, "absent0").unwrap(), None);
    assert!(
        ignore_exists(Err(agentrun_rtnl::Error::Kernel {
            request: "x",
            errno: 17,
            reason: None,
            location: snafu::location!(),
        }))
        .is_ok()
    );
    assert!(matches!(
        ignore_exists(Err(agentrun_rtnl::Error::Kernel {
            request: "x",
            errno: 1,
            reason: None,
            location: snafu::location!(),
        })),
        Err(NetError::Rtnl { .. })
    ));
}

#[test]
fn addresses_go_on_their_links_and_one_there_already_is_kept() {
    let address = |link: &str, address: &str| PlannedAddress {
        link: link.into(),
        address: address.parse().unwrap(),
        prefix: 30,
        no_dad: true,
    };
    // EEXIST on every address: kept.
    let (mut rtnl, kernel) = rtnl_kernel(&[("uplink0", 4)], |kind| if kind == 20 { 17 } else { 0 });
    add_addresses(&mut rtnl, &[address("uplink0", "10.240.0.1")]).unwrap();
    let sent = kernel.sent();
    let expected = AddressRequest {
        index: 4,
        address: "10.240.0.1".parse().unwrap(),
        prefix_len: 30,
        no_dad: true,
    };
    assert_eq!(
        sent[1],
        agentrun_rtnl::Request::encode(&expected, 2).unwrap()
    );
    // A missing link is the plan's error, before any request for it.
    let error = add_addresses(&mut rtnl, &[address("absent0", "10.240.0.5")]).unwrap_err();
    assert!(error.to_string().contains("rules"), "{error}");
    assert!(format!("{error:?}").contains("absent0"));
    // Another refusal is the step's.
    let (mut rtnl, _) = rtnl_kernel(&[("uplink0", 4)], |_| 1);
    assert!(matches!(
        add_addresses(&mut rtnl, &[address("uplink0", "10.240.0.1")]),
        Err(NetError::Rtnl { .. })
    ));
}

#[test]
fn each_route_target_sends_its_request() {
    let prefix: (IpAddr, u8) = ("10.0.0.0".parse().unwrap(), 8);
    let destination = Some(prefix);
    let routes = [
        PlannedRoute {
            link: "uplink0".into(),
            destination: None,
            target: RouteTarget::Gateway("10.240.0.1".parse().unwrap()),
        },
        PlannedRoute {
            link: "steer0".into(),
            destination,
            target: RouteTarget::Device,
        },
        PlannedRoute {
            link: "lo".into(),
            destination,
            target: RouteTarget::Local(100),
        },
        // A device or local route with no destination is nothing to send.
        PlannedRoute {
            link: "lo".into(),
            destination: None,
            target: RouteTarget::Local(100),
        },
        PlannedRoute {
            link: "steer0".into(),
            destination: None,
            target: RouteTarget::Device,
        },
    ];
    let (mut rtnl, kernel) = rtnl_kernel(&[("uplink0", 4), ("steer0", 5), ("lo", 1)], |_| 17);
    add_routes(&mut rtnl, &routes, false).unwrap();
    let sent = kernel.sent();
    assert_eq!(
        sent[1],
        agentrun_rtnl::Request::encode(
            &RouteRequest {
                index: 4,
                gateway: "10.240.0.1".parse().unwrap(),
                destination: None,
                origin: agentrun_rtnl::RouteOrigin::Boot,
                replaces: false,
            },
            2
        )
        .unwrap()
    );
    assert_eq!(
        sent[3],
        agentrun_rtnl::Request::encode(
            &DeviceRoute {
                index: 5,
                destination: prefix,
                table: None,
                local: false,
            },
            4
        )
        .unwrap()
    );
    assert_eq!(
        sent[5],
        agentrun_rtnl::Request::encode(
            &DeviceRoute {
                index: 1,
                destination: prefix,
                table: Some(100),
                local: true,
            },
            6
        )
        .unwrap()
    );
    // Three routes sent, each after its link's query; the last two only queried their links.
    assert_eq!(sent.len(), 8);
    let (mut rtnl, _) = rtnl_kernel(&[], |_| 0);
    assert!(add_routes(&mut rtnl, &routes[..1], true).is_err());
}
