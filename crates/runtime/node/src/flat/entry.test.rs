#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::os::unix::fs::PermissionsExt;

use agentrun_artifact_format::{
    ChainObject, FrameCodec, Generation, GenerationData, ObjectName, PageRun,
};
use agentrun_identity::ObjectDigest;

use super::*;
use crate::flat::fixture::{chain, chain_id, image_id, make_writable, write_image};

const MIB: u64 = 1 << 20;

#[test]
fn an_image_id_has_one_spelling_and_orders_by_its_bytes() {
    let id = ImageId::new();
    assert_eq!(ImageId::parse(&id.to_string()), Some(id));
    assert_eq!(id.to_string().len(), 32);
    assert!(ImageId::parse(&id.to_string().to_uppercase()).is_none());
    assert!(ImageId::parse("staging").is_none());
    assert!(image_id(1) < image_id(2));
    assert!(ImageId::new() < ImageId::new() || ImageId::new() != ImageId::new());
}

#[test]
fn a_generation_is_named_by_its_objects() {
    let object = |tag: &str| ChainObject {
        media_type: "application/octet-stream".to_owned(),
        name: ObjectName::Content(ObjectDigest::of_bytes(tag.as_bytes())),
        size: 1,
    };
    let generation = Generation {
        owned: object("owned"),
        zero: object("zero"),
        data: GenerationData::Zfile {
            codec: FrameCodec::Zstd,
            object: object("data"),
            index: object("index"),
        },
        owned_pages: 4,
        zero_pages: 1,
    };
    let names = GenerationNames::of(&generation);
    assert_eq!(names.owned, object("owned").name.to_string());
    assert_eq!(names.data, Some(object("data").name.to_string()));
    assert_eq!(names.index, Some(object("index").name.to_string()));
    let empty = Generation {
        data: GenerationData::Empty,
        ..generation
    };
    let names = GenerationNames::of(&empty);
    assert_eq!((names.data, names.index), (None, None));
}

#[test]
fn an_entry_is_written_whole_and_read_back() {
    let root = tempfile::tempdir().unwrap();
    let dir = write_image(root.path(), image_id(1), chain("x", 3), 2);
    let EntryFile::Parsed(entry) = FlatEntry::read(&dir) else {
        panic!("the entry does not read");
    };
    assert_eq!(entry.image_id, image_id(1));
    assert_eq!(entry.chain, chain_id("x"));
    assert_eq!(entry.generations, chain("x", 3));
    assert_eq!(entry.length, 2 * 4096);
    assert!(entry.complete(&dir, image_id(1)));
    // No temporary file is left beside it.
    let names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|item| item.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
}

#[test]
fn an_entry_is_incomplete_unless_its_image_is_the_file_it_names() {
    let root = tempfile::tempdir().unwrap();
    let dir = write_image(root.path(), image_id(1), chain("x", 1), 2);
    let EntryFile::Parsed(entry) = FlatEntry::read(&dir) else {
        panic!("the entry does not read");
    };
    // Another directory's name.
    assert!(!entry.complete(&dir, image_id(2)));
    // A write bit.
    make_writable(&dir);
    assert!(!entry.complete(&dir, image_id(1)));
    // Another length.
    let image = dir.join(IMAGE_FILE);
    fs::set_permissions(&image, fs::Permissions::from_mode(0o644)).unwrap();
    fs::write(&image, vec![0u8; 4096]).unwrap();
    fs::set_permissions(&image, fs::Permissions::from_mode(0o444)).unwrap();
    assert!(!entry.complete(&dir, image_id(1)));
    // The same length in another file: another inode. It is written beside the image and
    // renamed over it, since a filesystem may give a new file the number of one just removed.
    let other = dir.join("other");
    fs::write(&other, vec![0u8; 2 * 4096]).unwrap();
    fs::set_permissions(&other, fs::Permissions::from_mode(0o444)).unwrap();
    fs::rename(&other, &image).unwrap();
    assert!(!entry.complete(&dir, image_id(1)));
    // Gone.
    fs::remove_file(&image).unwrap();
    assert!(!entry.complete(&dir, image_id(1)));
}

#[test]
fn an_entry_that_breaks_a_rule_is_incomplete() {
    let root = tempfile::tempdir().unwrap();
    let dir = write_image(root.path(), image_id(1), chain("x", 2), 4);
    let EntryFile::Parsed(good) = FlatEntry::read(&dir) else {
        panic!("the entry does not read");
    };
    assert!(good.complete(&dir, image_id(1)));
    let broken = [
        FlatEntry {
            image: ENTRY_FILE.to_owned(),
            ..good.clone()
        },
        FlatEntry {
            image: "../memory.img".to_owned(),
            ..good.clone()
        },
        FlatEntry {
            generations: Vec::new(),
            ..good.clone()
        },
        FlatEntry {
            generations: vec![GenerationNames {
                owned: "not a name".to_owned(),
                ..chain("x", 1).remove(0)
            }],
            ..good.clone()
        },
        FlatEntry {
            read_first: vec![ReadRun {
                offset: 0,
                len: 5 * 4096,
            }],
            ..good.clone()
        },
        FlatEntry {
            read_first: vec![ReadRun {
                offset: 1,
                len: 4096,
            }],
            ..good.clone()
        },
        FlatEntry {
            read_first: vec![
                ReadRun {
                    offset: 8192,
                    len: 4096,
                },
                ReadRun {
                    offset: 0,
                    len: 4096,
                },
            ],
            ..good.clone()
        },
        FlatEntry {
            read_first: vec![ReadRun { offset: 0, len: 0 }],
            ..good.clone()
        },
    ];
    for entry in broken {
        assert!(!entry.complete(&dir, image_id(1)), "{entry:?}");
    }
}

#[test]
fn an_entry_that_does_not_parse_or_is_missing_says_so() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("d");
    fs::create_dir(&dir).unwrap();
    assert_eq!(FlatEntry::read(&dir), EntryFile::Missing);
    fs::write(dir.join(ENTRY_FILE), b"{\"image_id\": 1}").unwrap();
    assert_eq!(FlatEntry::read(&dir), EntryFile::Unparsed);
    let dir = write_image(root.path(), image_id(1), chain("x", 1), 1);
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join(ENTRY_FILE)).unwrap()).unwrap();
    value["unknown"] = serde_json::json!(1);
    fs::write(dir.join(ENTRY_FILE), value.to_string()).unwrap();
    assert_eq!(FlatEntry::read(&dir), EntryFile::Unparsed);
}

#[test]
fn read_first_holds_an_eighth_of_memory_within_its_floor_and_ceiling() {
    assert_eq!(read_first_bound(4096 * MIB), 512 * MIB);
    assert_eq!(read_first_bound(512 * MIB), 128 * MIB);
    assert_eq!(read_first_bound(64 * 1024 * MIB), 1024 * MIB);
    assert_eq!(read_first_bound(64 * MIB), 64 * MIB);
}

#[test]
fn read_first_takes_the_earliest_reads_in_file_order_joined_across_small_gaps() {
    let memory = 1024 * MIB;
    let record = [
        PageRun {
            first_page: 100,
            pages: 2,
        },
        PageRun {
            first_page: 10,
            pages: 1,
        },
        // Eight pages after the run above: joined.
        PageRun {
            first_page: 19,
            pages: 1,
        },
        // Nine pages after: apart.
        PageRun {
            first_page: 29,
            pages: 1,
        },
    ];
    assert_eq!(
        read_first_of(&record, memory),
        vec![
            ReadRun {
                offset: 10 * 4096,
                len: 10 * 4096
            },
            ReadRun {
                offset: 29 * 4096,
                len: 4096
            },
            ReadRun {
                offset: 100 * 4096,
                len: 2 * 4096
            },
        ]
    );
    // Past the bound, the latest reads are left out.
    let memory = 16 * 1024 * MIB;
    let bound_pages = read_first_bound(memory) / 4096;
    let record = [
        PageRun {
            first_page: 1_000_000,
            pages: bound_pages,
        },
        PageRun {
            first_page: 0,
            pages: 1,
        },
    ];
    let runs = read_first_of(&record, memory);
    assert_eq!(
        runs,
        vec![ReadRun {
            offset: 1_000_000 * 4096,
            len: bound_pages * 4096
        }]
    );
}

#[test]
fn read_first_of_too_many_runs_is_halved_until_they_fit() {
    // 10,000 single pages 16 pages apart: each its own run.
    let record: Vec<PageRun> = (0..10_000)
        .map(|at| PageRun {
            first_page: at * 16,
            pages: 1,
        })
        .collect();
    let runs = read_first_of(&record, 4096 * MIB);
    assert!(runs.len() <= READ_FIRST_MOST_RUNS);
    // 10,000 halved to 5,000 then 2,500 of the earliest reads.
    assert_eq!(runs.len(), 2_500);
    assert_eq!(runs[0].offset, 0);
    assert_eq!(runs.last().unwrap().offset, 2_499 * 16 * 4096);
}
