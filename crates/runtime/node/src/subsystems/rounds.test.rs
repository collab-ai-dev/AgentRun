#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::os::unix::fs::FileExt;
use std::path::Path;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ArtifactId, ChainIdentity, ObjectDigest, TenantId};
use agentrun_publication::memory::{sealed_chain, shows_holes};
use agentrun_publication::store::PublicationStore;
use agentrun_publication::{Compression, DiskBase, LocalDisk};

use super::{ROUND_MEMORY, RoundEncoder};
use crate::subsystems::RoundEncode;

const PAGES: u64 = 64;

fn tenant() -> TenantId {
    crate::testing::tenant()
}

/// A round's directory: its pages, each `(page, byte)` written whole, at their offsets.
fn round(dir: &Path, written: &[(u64, u8)]) {
    fs::create_dir_all(dir).unwrap();
    let file = fs::File::create(dir.join(ROUND_MEMORY)).unwrap();
    file.set_len(PAGES * 4096).unwrap();
    for (page, byte) in written {
        file.write_all_at(&[*byte; 4096], page * 4096).unwrap();
    }
}

/// A root's chain at a cut: an ext4 base file of 1 MiB and one sealed delta over it.
fn root_cut(dir: &Path) -> LocalDisk {
    fs::create_dir_all(dir).unwrap();
    let base = fs::File::create(dir.join("base.img")).unwrap();
    base.set_len(1 << 20).unwrap();
    let mut superblock = [0u8; 1024];
    superblock[0x18..0x1C].copy_from_slice(&2u32.to_le_bytes());
    superblock[0x38..0x3A].copy_from_slice(&0xEF53u16.to_le_bytes());
    base.write_all_at(&superblock, 1024).unwrap();
    agentrun_chains::Writer::create(
        dir,
        "d0.cow",
        agentrun_cow::delta::ParentKind::RawFile,
        "base.img",
        1 << 20,
        agentrun_chains::writer::WriterOptions::default(),
    )
    .unwrap();
    agentrun_chains::writer::seal(&dir.join("d0.cow")).unwrap();
    LocalDisk {
        file: "drive-0.img".to_owned(),
        base: DiskBase::Image(dir.join("base.img")),
        deltas: vec![dir.join("d0.cow")],
        compression: Compression::Lz4,
        content_names: true,
        recorded: None,
        derived_from: None,
        shared: None,
    }
}

#[test]
fn rounds_are_one_chain_named_for_the_checkpoint_and_the_root_is_encoded_at_each_cut() {
    let root = tempfile::tempdir().unwrap();
    let encoder = RoundEncoder::new(root.path(), Compression::Lz4);
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let artifact = ArtifactId::new_v7(false, tenant());
    let sandbox = crate::testing::sandbox();

    // The first round of a booted guest: a seed, with the root's chain at its cut.
    let first = root.path().join("rounds/0001");
    round(&first, &[(1, 0x11), (2, 0x12)]);
    let cut = root_cut(&root.path().join("vm"));
    let one = encoder
        .encode(&RoundEncode {
            sandbox,
            artifact,
            round: 1,
            dir: &first,
            parent: None,
            root: Some(&cut),
            lineage: false,
            given_up: &agentrun_publication::Stop::new(),
        })
        .unwrap();
    let chain = ChainIdentity::from_bytes(*one.memory_chain.as_bytes());
    let document = sealed_chain(&store, chain, artifact).unwrap();
    let document = document.document.document();
    assert_eq!(document.generations.len(), 1);
    assert_eq!(document.generations[0].owned_pages, PAGES);
    assert!(document.vmm.is_rounds());
    let disk = one.rootfs_chain.expect("the root's chain at the cut");
    let name = ObjectName::Content(ObjectDigest::from_bytes(*disk.as_bytes()));
    assert!(store.object_path(&name).is_file());

    // The second round lies over the first; where the filesystem shows no holes page by page
    // it cannot say what the round copied, and is refused.
    let second = root.path().join("rounds/0002");
    round(&second, &[(2, 0x22)]);
    let encoded = encoder.encode(&RoundEncode {
        sandbox,
        artifact,
        round: 2,
        dir: &second,
        parent: Some(one.memory_chain),
        root: None,
        lineage: false,
        given_up: &agentrun_publication::Stop::new(),
    });
    if !shows_holes(&second).unwrap() {
        assert!(encoded.is_err());
        return;
    }
    let two = encoded.unwrap();
    assert!(two.rootfs_chain.is_none());
    let chain = ChainIdentity::from_bytes(*two.memory_chain.as_bytes());
    let document = sealed_chain(&store, chain, artifact).unwrap();
    let document = document.document.document();
    assert_eq!(document.generations.len(), 2);
    assert_eq!(document.generations[1].owned_pages, 1);
}

#[test]
fn a_round_that_copied_no_page_leaves_the_chain_as_it_was() {
    // A simulated guest's memory holds no bytes: each round's file is holes of the image's
    // length, and its set a file beside it.
    let root = tempfile::tempdir().unwrap();
    let encoder = RoundEncoder::new(root.path(), Compression::Lz4);
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let artifact = ArtifactId::new_v7(false, tenant());
    let sandbox = crate::testing::sandbox();
    let mut parent = None;
    for number in 1..=3u32 {
        let dir = root.path().join(format!("rounds/{number:04}"));
        round(&dir, &[]);
        fs::write(dir.join("round.set"), b"agentrun simulated set").unwrap();
        let encoded = encoder.encode(&RoundEncode {
            sandbox,
            artifact,
            round: number,
            dir: &dir,
            parent,
            root: None,
            lineage: false,
            given_up: &agentrun_publication::Stop::new(),
        });
        if number > 1 && !shows_holes(&dir).unwrap() {
            assert!(encoded.is_err());
            return;
        }
        let encoded = encoded.unwrap();
        let chain = ChainIdentity::from_bytes(*encoded.memory_chain.as_bytes());
        let document = sealed_chain(&store, chain, artifact).unwrap();
        let document = document.document.document();
        assert_eq!(document.generations.len(), 1);
        let base = &document.generations[0];
        assert_eq!((base.owned_pages, base.zero_pages), (PAGES, PAGES));
        assert!(parent.is_none_or(|parent| parent == encoded.memory_chain));
        parent = Some(encoded.memory_chain);
    }
}

#[test]
fn rounds_that_name_their_runs_extend_the_chain_on_any_filesystem() {
    // The backend names what each copy wrote: no round reads the file's holes, so a second and a
    // third round extend the chain even where the filesystem does not show holes page by page.
    let root = tempfile::tempdir().unwrap();
    let encoder = RoundEncoder::new(root.path(), Compression::Lz4);
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let artifact = ArtifactId::new_v7(false, tenant());
    let sandbox = crate::testing::sandbox();
    let written: [&[(u64, u8)]; 3] = [&[(1, 0x11), (2, 0x12)], &[(2, 0x22), (5, 0)], &[(9, 0x33)]];
    let mut parent = None;
    for (index, pages) in written.iter().enumerate() {
        let number = u32::try_from(index + 1).unwrap();
        let dir = root.path().join(format!("rounds/{number:04}"));
        round(&dir, pages);
        let mut owned = agentrun_chains::round_owned::OwnedRuns::new();
        for (page, _) in pages.iter() {
            owned.push(page * 4096..(page + 1) * 4096);
        }
        owned.write(&dir).unwrap();
        let encoded = encoder
            .encode(&RoundEncode {
                sandbox,
                artifact,
                round: number,
                dir: &dir,
                parent,
                root: None,
                lineage: false,
                given_up: &agentrun_publication::Stop::new(),
            })
            .unwrap();
        let chain = ChainIdentity::from_bytes(*encoded.memory_chain.as_bytes());
        let document = sealed_chain(&store, chain, artifact).unwrap();
        let document = document.document.document();
        assert_eq!(document.generations.len(), index + 1);
        let newest = document.generations.last().unwrap();
        if index == 0 {
            // A seed: every page, each it did not copy as zero.
            assert_eq!(newest.owned_pages, PAGES);
            assert_eq!(newest.zero_pages, PAGES - 2);
        } else {
            // An extension: only the pages the copy wrote, a zero page as zero.
            assert_eq!(newest.owned_pages, pages.len() as u64);
            let zeros = pages.iter().filter(|(_, byte)| *byte == 0).count() as u64;
            assert_eq!(newest.zero_pages, zeros);
        }
        parent = Some(encoded.memory_chain);
    }
}

#[test]
fn a_first_round_lies_over_a_held_chain_of_another_checkpoint() {
    // A restored guest's first round names only the pages it copied, over the chain its memory
    // stood on; the encoder holds that chain whole before it lays a round over it.
    let root = tempfile::tempdir().unwrap();
    let encoder = RoundEncoder::new(root.path(), Compression::Lz4);
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let sandbox = crate::testing::sandbox();
    // The checkpoint the guest was restored from: a booted guest's chain of its own.
    let restored = ArtifactId::new_v7(false, tenant());
    let base_dir = root.path().join("base");
    round(&base_dir, &[(1, 0x11), (3, 0x13)]);
    let base = encoder
        .encode(&RoundEncode {
            sandbox,
            artifact: restored,
            round: 1,
            dir: &base_dir,
            parent: None,
            root: None,
            lineage: false,
            given_up: &agentrun_publication::Stop::new(),
        })
        .unwrap();
    let base = ChainIdentity::from_bytes(*base.memory_chain.as_bytes());
    assert!(encoder.holds(base));
    assert!(!encoder.holds(ChainIdentity::from_bytes([3; 32])));

    let artifact = ArtifactId::new_v7(false, tenant());
    let dir = root.path().join("rounds/0001");
    round(&dir, &[(3, 0x33)]);
    let mut owned = agentrun_chains::round_owned::OwnedRuns::new();
    owned.push(3 * 4096..4 * 4096);
    owned.write(&dir).unwrap();
    let first = |lineage| {
        encoder.encode(&RoundEncode {
            sandbox,
            artifact,
            round: 1,
            dir: &dir,
            parent: Some(agentrun_identity::ContentDigest::from_bytes(
                *base.as_bytes(),
            )),
            root: None,
            lineage,
            given_up: &agentrun_publication::Stop::new(),
        })
    };
    assert!(
        first(false).is_err(),
        "another checkpoint's chain only as the lineage"
    );
    let encoded = first(true).unwrap();
    let chain = ChainIdentity::from_bytes(*encoded.memory_chain.as_bytes());
    let document = sealed_chain(&store, chain, artifact).unwrap();
    let document = document.document.document();
    assert_eq!(document.generations.len(), 2);
    let newest = document.generations.last().unwrap();
    assert_eq!(
        newest.owned_pages, 1,
        "the round owns only the page it copied"
    );
}

#[test]
fn the_start_probes_the_snapshots_directory_or_where_the_first_capture_makes_it() {
    let root = tempfile::tempdir().unwrap();
    let snapshots = root.path().join("system").join("snapshots");
    assert_eq!(
        super::holes_probe_dir(&snapshots),
        root.path(),
        "a node that captured nothing yet has no snapshots directory"
    );
    fs::create_dir_all(&snapshots).unwrap();
    assert_eq!(super::holes_probe_dir(&snapshots), snapshots.as_path());
}
