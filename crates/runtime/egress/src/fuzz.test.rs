//! What a guest sends the worker, as hostile bytes: arbitrary input, and messages of each protocol
//! with bytes overwritten. No parser panics or reads past its bound, and one that reads a message
//! in pieces reads it as it reads the whole.

use std::sync::{Arc, OnceLock};

use agentrun_node_channel::net::v1 as wire;
use proptest::prelude::*;
use sha2::Digest as _;

use crate::admission::AdmissionKey;
use crate::dns::{alias_chain, check_answers, parse_query, parse_response};
use crate::erofs::Erofs;
use crate::export::{HANDLE_BYTES, Handle};
use crate::exports::ExportService;
use crate::nfs::{MAX_READ, MOUNT_PROGRAM, NFS_PROGRAM};
use crate::recognize::{Recognition, recognize};
use crate::rpc::tests::call;
use crate::rpc::{MAX_CALL_BYTES, RecordReader, XdrOut, parse_call};
use crate::support::{https_with_ech, response, sample_toolkit, wire_name};
use crate::tls::tests::client_hello;
use crate::tls::{CLIENT_HELLO_BOUND, HelloParse, parse_client_hello};

type Damage = Vec<(prop::sample::Index, u8)>;

fn damage() -> impl Strategy<Value = Damage> {
    prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..6)
}

fn damaged(mut bytes: Vec<u8>, damage: &Damage) -> Vec<u8> {
    for (at, byte) in damage {
        let at = at.index(bytes.len());
        bytes[at] = *byte;
    }
    bytes
}

fn query() -> Vec<u8> {
    let mut query = vec![0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 1];
    query.extend_from_slice(&wire_name("api.example.com"));
    query.extend_from_slice(&[0, 1, 0, 1]);
    // An EDNS record offering 1,232 bytes.
    query.extend_from_slice(&[0, 0, 41, 0x04, 0xd0, 0, 0, 0, 0, 0, 0]);
    query
}

fn answer() -> Vec<u8> {
    let answers = [
        ("api.example.com", 5, 30, wire_name("edge.example.net")),
        ("edge.example.net", 1, 20, vec![192, 0, 2, 7]),
        ("edge.example.net", 28, 20, vec![0x20; 16]),
        ("edge.example.net", 65, 20, https_with_ech()),
    ];
    response(&query(), 0, &answers)
}

/// A service that exports the sample toolkit as entry 0 of the mounts, with the image's bytes.
struct Exports {
    service: Arc<ExportService>,
    key: AdmissionKey,
    image: Vec<u8>,
    prefix: [u8; 16],
}

fn exports() -> &'static Exports {
    static EXPORTS: OnceLock<Exports> = OnceLock::new();
    EXPORTS.get_or_init(|| {
        let image = sample_toolkit();
        let digest: [u8; 32] = sha2::Sha256::digest(&image).into();
        let mut file = tempfile::tempfile().unwrap();
        std::io::Write::write_all(&mut file, &image).unwrap();
        let service = ExportService::new();
        let key = AdmissionKey {
            epoch: "e".into(),
            mark: 1,
        };
        let mut tables = service.write();
        let length = image.len() as u64;
        let digest_bytes = digest.to_vec();
        tables.add_image(
            &wire::ExportImage {
                digest: digest_bytes.clone(),
                length,
            },
            Some(file.into()),
        );
        let entry = wire::ExportEntry {
            index: 0,
            tree: wire::ExportTree::Mounts as i32,
            name: "0".into(),
            digest: digest_bytes,
            toolkit: "tk".into(),
        };
        tables.set_table(&key, &[entry]).unwrap();
        drop(tables);
        let mut prefix = [0; 16];
        prefix.copy_from_slice(&digest[..16]);
        Exports {
            service,
            key,
            image,
            prefix,
        }
    })
}

/// Every node of the sample toolkit.
fn nodes() -> &'static [u64] {
    static NODES: OnceLock<Vec<u64>> = OnceLock::new();
    NODES.get_or_init(|| {
        let image = Erofs::open(exports().image.clone()).unwrap();
        let mut nodes = vec![image.root_nid()];
        let mut at = 0;
        while let Some(&nid) = nodes.get(at) {
            at += 1;
            let inode = image.inode(nid).unwrap();
            if inode.is_dir() {
                let entries = crate::erofs::tests::entries(&image, &inode).unwrap();
                nodes.extend(
                    (entries.into_iter())
                        .filter(|entry| entry.0 != b"." && entry.0 != b"..")
                        .map(|entry| entry.1),
                );
            }
        }
        nodes
    })
}

/// A handle: one of the toolkit's, one like them, or any bytes.
fn handles() -> impl Strategy<Value = Vec<u8>> {
    let file = |inode| {
        let handle = Handle::File {
            index: 0,
            digest_prefix: exports().prefix,
            inode,
        };
        handle.encode().to_vec()
    };
    prop_oneof![
        4 => any::<prop::sample::Index>().prop_map(move |at| file(*at.get(nodes()))),
        1 => prop_oneof![any::<u64>(), 0..2_000u64, u64::MAX - 8..=u64::MAX].prop_map(file),
        1 => (0..5u32).prop_map(|tree| {
            let mut bytes = vec![0; HANDLE_BYTES];
            bytes[0] = 2;
            bytes[4] = tree as u8;
            bytes
        }),
        1 => prop::collection::vec(any::<u8>(), 0..70),
    ]
}

proptest! {
    #[test]
    fn a_dns_message_parses_or_is_refused(
        is_query in any::<bool>(),
        damage in damage(),
        cut in any::<prop::sample::Index>(),
        whole in any::<bool>(),
        noise in prop::collection::vec(any::<u8>(), 0..300),
    ) {
        let mut message = damaged(if is_query { query() } else { answer() }, &damage);
        if !whole {
            message.truncate(cut.index(message.len() + 1));
        }
        for message in [&message, &noise] {
            let asked = parse_query(message);
            if let Ok(asked) = &asked {
                prop_assert!(asked.question.name.len() <= 255);
                prop_assert!(asked.udp_bound() >= 512);
            }
            if let Ok(answered) = parse_response(message) {
                let of = parse_query(&query()).unwrap();
                let _ = check_answers(&of, &answered);
                if let Ok(chain) = alias_chain("api.example.com", &answered.answers) {
                    prop_assert!(chain.len() <= answered.answers.len() + 1);
                }
            }
        }
    }

    #[test]
    fn a_hello_in_pieces_is_the_hello(
        damage in damage(),
        named in any::<bool>(),
        ech in any::<bool>(),
        noise in prop::collection::vec(any::<u8>(), 0..300),
    ) {
        let hello = client_hello(named.then_some("api.example.com"), ech);
        for bytes in [damaged(hello, &damage), noise] {
            let whole = parse_client_hello(&bytes);
            for end in 0..bytes.len() {
                match parse_client_hello(&bytes[..end]) {
                    HelloParse::NeedMore => prop_assert!(end < CLIENT_HELLO_BOUND),
                    // What a prefix decides the rest does not change.
                    decided => prop_assert_eq!(&decided, &whole),
                }
            }
        }
    }

    #[test]
    fn what_a_prefix_is_recognized_as_it_stays(
        start in prop::sample::select(vec![
            &b""[..], b"\x16\x03", b"SSH-", b"GET / HTTP/1.1\r\n", b"PRI * HTTP/2.0\r\n", b"get ",
        ]),
        rest in prop::collection::vec(any::<u8>(), 0..80),
    ) {
        let bytes = [start, &rest].concat();
        let mut decided = None;
        for end in 0..=bytes.len() {
            let now = recognize(&bytes[..end], false);
            if let Some(decided) = &decided {
                prop_assert_eq!(&now, decided, "at {}", end);
            } else if now != Recognition::NeedMore {
                decided = Some(now);
            }
            prop_assert!(recognize(&bytes[..end], true) != Recognition::NeedMore);
        }
    }

    #[test]
    fn records_come_whole_whatever_pieces_they_come_in(
        fragments in prop::collection::vec(
            (prop::collection::vec(any::<u8>(), 0..300), any::<bool>()),
            0..12,
        ),
        pieces in prop::collection::vec(1..200usize, 1..20),
        noise in prop::collection::vec(any::<u8>(), 0..40),
    ) {
        let (mut stream, mut records, mut record) = (Vec::new(), Vec::new(), Vec::new());
        for (data, is_last) in fragments {
            let last = if is_last { 1 << 31 } else { 0 };
            stream.extend_from_slice(&(data.len() as u32 | last).to_be_bytes());
            stream.extend_from_slice(&data);
            record.extend_from_slice(&data);
            if is_last {
                records.push(std::mem::take(&mut record));
            }
        }
        let (mut reader, mut read) = (RecordReader::default(), Vec::new());
        let mut rest = &stream[..];
        for piece in pieces.iter().cycle() {
            let (now, later) = rest.split_at((*piece).min(rest.len()));
            reader.push(now);
            while let Some(record) = reader.next_record().unwrap() {
                read.push(record);
            }
            if later.is_empty() {
                break;
            }
            rest = later;
        }
        prop_assert_eq!(read, records);
        reader.push(&noise);
        while let Ok(Some(record)) = reader.next_record() {
            prop_assert!(record.len() <= MAX_CALL_BYTES);
        }
    }

    #[test]
    fn a_guest_s_call_is_answered_within_its_bound(
        program in prop::sample::select(vec![NFS_PROGRAM, NFS_PROGRAM, NFS_PROGRAM, MOUNT_PROGRAM, 7]),
        version in prop::sample::select(vec![3, 3, 3, 3, 2]),
        procedure in 0..24u32,
        handle in handles(),
        name in prop_oneof![
            prop::sample::select(vec!["bin", "tool", "big.bin", "0", ".", "..", "many", "/mounts"])
                .prop_map(|name| name.as_bytes().to_vec()),
            prop::collection::vec(any::<u8>(), 0..300),
        ],
        words in prop::collection::vec(
            prop_oneof![any::<u32>(), 0..20u32, Just(u32::MAX), Just(1 << 20)],
            0..8,
        ),
        damage in damage(),
        whole in any::<bool>(),
    ) {
        let mut arguments = XdrOut::default();
        if program != MOUNT_PROGRAM {
            arguments.opaque(&handle);
        }
        if program == MOUNT_PROGRAM || procedure == 3 {
            arguments.opaque(&name);
        }
        for word in words {
            arguments.u32(word);
        }
        let record = call(9, program, version, procedure, &arguments.into_bytes());
        let record = if whole { record } else { damaged(record, &damage) };
        let _ = parse_call(&record);
        if let Some(reply) = exports().service.answer(&exports().key, &record) {
            prop_assert!(reply.len() <= MAX_READ as usize + 4_096, "{} bytes", reply.len());
        }
    }

    /// The images are a node's own build of a tenant's files; a damaged one is refused all the same.
    #[test]
    fn a_damaged_image_reads_or_is_refused(
        damage in prop::collection::vec(
            (
                any::<prop::sample::Index>(),
                prop_oneof![Just(0), Just(8), 0..96usize],
                prop_oneof![
                    any::<u8>().prop_map(|byte| vec![byte]),
                    Just(vec![0xff; 4]),
                    (0..5_000u64).prop_map(|under| (u64::MAX - under).to_le_bytes().to_vec()),
                ],
            ),
            1..10,
        ),
        superblock in prop::option::of((0..128usize, any::<u8>())),
        at in any::<u64>(),
    ) {
        let mut bytes = exports().image.clone();
        if let Some((at, byte)) = superblock {
            bytes[1_024 + at] = byte;
        }
        // An inode's format, its size, or anything in it or just past it.
        for (node, at, written) in damage {
            let at = (*node.get(nodes()) * 32) as usize + at;
            let at = at.min(bytes.len() - written.len());
            bytes[at..at + written.len()].copy_from_slice(&written);
        }
        let Ok(image) = Erofs::open(bytes) else {
            return Ok(());
        };
        let mut data = vec![0; 9_000];
        for &nid in nodes().iter().take(40) {
            let Ok(inode) = image.inode(nid) else {
                continue;
            };
            let _ = image.read_link(&inode);
            let _ = image.lookup(&inode, b"tool");
            for offset in [0, 4_000, at, inode.size.saturating_sub(5)] {
                if let Ok(read) = image.read(&inode, offset, &mut data) {
                    prop_assert!(read as u64 <= inode.size.saturating_sub(offset));
                }
            }
        }
    }
}
