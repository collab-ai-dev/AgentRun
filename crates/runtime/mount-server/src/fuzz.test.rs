//! What a guest sends a session's server, as hostile bytes: calls of every procedure with
//! arguments of any value, whole or with bytes overwritten. Every one a reply can name is
//! answered, within its bound, and the volume stays whole.

use std::sync::OnceLock;

use proptest::prelude::*;

use crate::fake_s3::FakeS3;
use crate::nfs::{DataPlaces, MAX_IO, MOUNT_PROGRAM, NFS_PROGRAM, dispatch};
use crate::protocol::{Secret, StoreSpec};
use crate::rpc::{CallRefusal, MAX_CALL_BYTES, RecordReader, XdrOut, call, parse_call};
use crate::store::{MAX_FILE_BYTES, Store};
use crate::volume::{ROOT, Volume, VolumeSettings};

/// A volume every case shares, with its store and cache.
struct Shared {
    runtime: tokio::runtime::Runtime,
    volume: Volume,
    _s3: FakeS3,
    _dir: tempfile::TempDir,
}

fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| {
        let s3 = FakeS3::start("bkt", "AKFUZZ");
        s3.put("seed.txt", b"seed");
        s3.put("dir/inner.txt", b"inner");
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(
            &StoreSpec {
                endpoint: s3.endpoint(),
                region: None,
                product: None,
                bucket: "bkt".into(),
                prefix: String::new(),
            },
            Some(&Secret::new(s3.credential())),
        )
        .unwrap();
        let settings = VolumeSettings {
            cookie: Some(77),
            fsid: 5,
            ..VolumeSettings::new(dir.path().join("cache"), dir.path().join("lost"))
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let volume = runtime.block_on(Volume::open(store, settings)).unwrap().0;
        Shared {
            runtime,
            volume,
            _s3: s3,
            _dir: dir,
        }
    })
}

/// One argument of a call.
#[derive(Clone, Debug)]
enum Argument {
    Word(u32),
    Long(u64),
    Bytes(Vec<u8>),
}

fn arguments() -> impl Strategy<Value = Vec<Argument>> {
    let word = prop_oneof![0..3u32, any::<u32>(), Just(1 << 20), Just(u32::MAX)];
    let long = prop_oneof![
        0..10_000u64,
        any::<u64>(),
        MAX_FILE_BYTES - 4..MAX_FILE_BYTES + 4,
        u64::MAX - 4..=u64::MAX
    ];
    let bytes = prop_oneof![
        prop::sample::select(vec![
            "seed.txt",
            "dir",
            "inner.txt",
            "new",
            ".",
            "..",
            "",
            "a/b"
        ])
        .prop_map(|name| name.as_bytes().to_vec()),
        prop::collection::vec(any::<u8>(), 0..300),
    ];
    prop::collection::vec(
        prop_oneof![
            4 => word.prop_map(Argument::Word),
            2 => long.prop_map(Argument::Long),
            2 => bytes.prop_map(Argument::Bytes),
        ],
        0..10,
    )
}

fn handles() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        6 => (ROOT..ROOT + 12).prop_map(|id| shared().volume.handle(id).to_vec()),
        1 => any::<u64>().prop_map(|id| shared().volume.handle(id).to_vec()),
        1 => prop::collection::vec(any::<u8>(), 0..70),
    ]
}

/// The arguments the procedure reads after its handle, their values any: so that a call gets past
/// their decoding.
fn shaped(procedure: u32, name: &[u8], number: u64, word: u32, data: &[u8], out: &mut XdrOut) {
    let attributes = |out: &mut XdrOut| {
        let (sized, times) = (word & 1 == 0, word % 2);
        out.bool(false).bool(false).bool(false).bool(sized);
        if sized {
            out.u64(number);
        }
        out.u32(times).u32(times);
    };
    match procedure {
        2 => {
            attributes(out);
            out.bool(false);
        }
        3 | 12 | 13 => {
            out.opaque(name);
        }
        6 => {
            out.u64(number).u32(word);
        }
        7 => {
            out.u64(number).u32(data.len() as u32).u32(2).opaque(data);
        }
        8 => {
            out.opaque(name).u32(word % 2);
            attributes(out);
        }
        9 => {
            out.opaque(name);
            attributes(out);
        }
        14 => {
            let to = shared().volume.handle(ROOT + number % 12);
            out.opaque(name).opaque(&to).opaque(data);
        }
        16 | 17 => {
            out.u64(number).u64(0).u32(word).u32(word);
        }
        _ => {
            out.u64(number).u32(word);
        }
    }
}

proptest! {
    #[test]
    fn a_guest_s_calls_are_answered_within_their_bound(
        calls in prop::collection::vec(
            (
                (prop::sample::select(vec![NFS_PROGRAM, NFS_PROGRAM, NFS_PROGRAM, MOUNT_PROGRAM, 7]), 0..24u32),
                handles(),
                (
                    prop_oneof![
                        prop::sample::select(vec!["seed.txt", "dir", "inner.txt", "a", "b", ".", ".."])
                            .prop_map(|name| name.as_bytes().to_vec()),
                        prop::collection::vec(any::<u8>(), 0..300),
                    ],
                    prop_oneof![0..9_000u64, any::<u64>(), MAX_FILE_BYTES - 9..MAX_FILE_BYTES + 2],
                    prop_oneof![0..300u32, any::<u32>()],
                    prop_oneof!["[a-d]{1,3}".prop_map(String::into_bytes), prop::collection::vec(any::<u8>(), 0..64)],
                ),
                prop::option::of(arguments()),
                prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..5),
            ),
            1..12,
        ),
    ) {
        let shared = shared();
        for ((program, procedure), handle, (name, number, word, data), free, damage) in calls {
            let mut out = XdrOut::default();
            if program != MOUNT_PROGRAM {
                out.opaque(&handle);
            }
            match free {
                None => shaped(procedure, &name, number, word, &data, &mut out),
                Some(arguments) => {
                    for argument in arguments {
                        match argument {
                            Argument::Word(word) => out.u32(word),
                            Argument::Long(long) => out.u64(long),
                            Argument::Bytes(bytes) => out.opaque(&bytes),
                        };
                    }
                }
            }
            let mut record = call(1, program, 3, procedure, 0, 0, &out.into_bytes())[4..].to_vec();
            // Half of the calls go as they are.
            if word % 2 == 0 {
                for (at, byte) in damage {
                    let at = at.index(record.len());
                    record[at] = byte;
                }
            }
            let nameless = parse_call(&record) == Err(CallRefusal::Garbage);
            let (places, mut held) = (DataPlaces::new(1), None);
            let answered = dispatch(&shared.volume, &record, &places, &mut held);
            let reply = shared.runtime.block_on(answered);
            prop_assert_eq!(reply.is_none(), nameless);
            let bytes = reply.map_or(0, |reply| reply.len());
            prop_assert!(bytes <= MAX_IO as usize + 4_096, "{} bytes", bytes);
        }
        prop_assert!(shared.volume.attributes(ROOT).is_ok());
        let listed = shared.volume.read_dir(ROOT, 0, usize::MAX);
        prop_assert!(shared.runtime.block_on(listed).is_ok());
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
}
