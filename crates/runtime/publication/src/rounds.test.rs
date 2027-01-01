#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;

use agentrun_artifact_format::Compression;
use agentrun_chains::round_owned::OwnedRuns;

use super::*;
use crate::record::{ChainBase, DiskBase, DiskPlan, MemoryImage, PublicationStep, RegisteredBase};
use crate::testkit::{Checkpoint, PAGE, PAGES, artifact, from_store, read_memory, template_of};

/// A round's directory: each `(page, byte)` written whole at its offset and named as owned.
fn round(dir: &Path, written: &[(u64, u8)]) {
    std::fs::create_dir_all(dir).unwrap();
    let file = File::create(dir.join(ROUND_MEMORY_FILE)).unwrap();
    file.set_len(PAGES * PAGE).unwrap();
    let mut owned = OwnedRuns::new();
    for (page, byte) in written {
        file.write_all_at(&vec![*byte; PAGE as usize], page * PAGE)
            .unwrap();
        owned.push(page * PAGE..(page + 1) * PAGE);
    }
    owned.write(dir).unwrap();
}

fn order(dir: &Path, number: u32, parent: Option<ChainIdentity>) -> RoundOrder {
    RoundOrder {
        artifact_id: artifact(),
        round: number,
        dir: dir.to_path_buf(),
        parent,
        lineage: false,
        root: None,
        memory_compression: crate::Compression::Lz4,
    }
}

#[test]
fn rounds_encoded_again_answer_the_same_chain() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let first_dir = root.path().join("0001");
    round(&first_dir, &[(1, 0x11), (2, 0x12)]);
    let mut first = order(&first_dir, 1, None);
    let one = encode_round(&store, &first, "agentrun-test 1", &Stop::new()).unwrap();
    // The remote process restarted and the step is asked again: the same objects, the same chain.
    let again = encode_round(&store, &first, "agentrun-test 1", &Stop::new()).unwrap();
    assert_eq!(one, again);

    let second_dir = root.path().join("0002");
    round(&second_dir, &[(2, 0x22)]);
    let mut second = order(&second_dir, 2, Some(one.memory_chain));
    second.artifact_id = first.artifact_id;
    let two = encode_round(&store, &second, "agentrun-test 1", &Stop::new()).unwrap();
    let document = crate::memory::sealed_chain(&store, two.memory_chain, first.artifact_id)
        .unwrap()
        .document;
    let document = document.document();
    assert_eq!(document.generations.len(), 2);
    let mut expected = vec![0u8; (PAGES * PAGE) as usize];
    expected[PAGE as usize..(2 * PAGE) as usize].fill(0x11);
    expected[(2 * PAGE) as usize..(3 * PAGE) as usize].fill(0x22);
    assert_eq!(read_memory(document, &from_store(&store)), expected);
    // Another checkpoint's round never extends this chain.
    first.artifact_id = artifact();
    first.parent = Some(two.memory_chain);
    first.round = 3;
    assert!(encode_round(&store, &first, "agentrun-test 1", &Stop::new()).is_err());
}

/// The root of a guest over a registered template: each round names the template's layers as the
/// stop does and says which they are, and the stop encodes no delta that a round encoded.
#[test]
fn a_round_sends_the_root_in_the_form_of_the_stop() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let (document, layer) = template_of(root.path(), &checkpoint);
    let template = crate::disk::read_document(&document).unwrap();
    let DiskPlan::Local(plan) = checkpoint.disk_plan(Compression::Lz4) else {
        panic!("no local plan");
    };
    let stop = LocalDisk {
        base: DiskBase::Registered(RegisteredBase {
            document: document.clone(),
            copies: Vec::new(),
            image: Some(checkpoint.base.clone()),
        }),
        content_names: true,
        derived_from: Some(document),
        shared: ChainBase::of(template.document(), 1),
        ..plan
    };
    let mut parent = None;
    let mut rounds = Vec::new();
    // The first round's cut sealed the older delta, the second round's the newer.
    for (number, deltas) in [(1, &stop.deltas[1..]), (2, &stop.deltas[..])] {
        let dir = root.path().join(format!("{number:04}"));
        round(&dir, &[(u64::from(number), 0x11)]);
        let order = RoundOrder {
            artifact_id: checkpoint.artifact,
            root: Some(LocalDisk {
                deltas: deltas.to_vec(),
                ..stop.clone()
            }),
            ..order(&dir, number, parent)
        };
        let encoded = encode_round(&store, &order, "agentrun-test 1", &Stop::new()).unwrap();
        let base = encoded.rootfs_base.unwrap();
        assert_eq!(base.layers, 1);
        assert_eq!(
            base.image.as_bytes(),
            template.document().assembly_digest().as_bytes()
        );
        assert_eq!(base.size, template.document().virtual_size);
        parent = Some(encoded.memory_chain);
        let name = agentrun_artifact_format::ObjectName::Content(
            agentrun_identity::ObjectDigest::from_bytes(*encoded.rootfs_chain.unwrap().as_bytes()),
        );
        rounds.push(crate::disk::read_document(&store.object_path(&name)).unwrap());
    }
    let (one, two) = (rounds[0].document(), rounds[1].document());
    assert_eq!((one.lowers.len(), two.lowers.len()), (2, 3));
    assert_eq!(
        one.lowers[..],
        two.lowers[..2],
        "a later round adds a layer"
    );
    assert_eq!(one.lowers[0].name, layer);
    assert!(!store.holds(&layer, one.lowers[0].encoded_size));

    let reused = crate::METRICS.layers_reused_total.value();
    let encoded = crate::encode::encode(
        &store,
        &crate::EncodeOrder {
            disk: Some(DiskPlan::Local(stop)),
            ..checkpoint.encode_order(Compression::Lz4)
        },
        "agentrun-test 1",
        &Stop::new(),
    )
    .unwrap();
    assert!(crate::METRICS.layers_reused_total.value() >= reused + 2);
    let last = encoded.rootfs_chain.unwrap().identity().unwrap();
    assert_eq!(last.as_bytes(), rounds[1].identity().as_bytes());
}

#[test]
fn a_round_step_decodes_and_refuses_what_does_not_hold() {
    let dir = tempfile::tempdir().unwrap();
    let good = order(dir.path(), 1, None);
    let bytes = PublicationStep::Round(Box::new(good.clone()))
        .encode()
        .unwrap();
    assert_eq!(
        PublicationStep::decode(&bytes).unwrap(),
        PublicationStep::Round(Box::new(good.clone()))
    );
    for bad in [
        RoundOrder {
            round: 0,
            ..good.clone()
        },
        RoundOrder {
            dir: "relative/0001".into(),
            ..good.clone()
        },
        RoundOrder {
            lineage: true,
            ..good.clone()
        },
    ] {
        let bytes = PublicationStep::Round(Box::new(bad)).encode().unwrap();
        assert!(PublicationStep::decode(&bytes).is_err());
    }
}

#[test]
fn a_stop_owns_the_runs_its_backend_names_beside_its_diff() {
    let root = tempfile::tempdir().unwrap();
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let round_dir = root.path().join("0001");
    round(&round_dir, &[(1, 0x11), (2, 0x12)]);
    let first = order(&round_dir, 1, None);
    let rounds = encode_round(&store, &first, "agentrun-test 1", &Stop::new()).unwrap();
    // The held capture writes page 2 again and names it; page 3 holds bytes it does not name,
    // as a filesystem that shows no holes shows every page: the named runs alone are owned.
    let dir = root.path().join("capture");
    std::fs::create_dir_all(&dir).unwrap();
    let file = File::create(dir.join("memory")).unwrap();
    file.set_len(PAGES * PAGE).unwrap();
    file.write_all_at(&vec![0x22; PAGE as usize], 2 * PAGE)
        .unwrap();
    file.write_all_at(&vec![0x33; PAGE as usize], 3 * PAGE)
        .unwrap();
    let mut owned = OwnedRuns::new();
    owned.push(2 * PAGE..3 * PAGE);
    owned.write(&dir).unwrap();
    std::fs::write(dir.join("state"), b"state").unwrap();
    let order = StopOrder {
        artifact_id: first.artifact_id,
        dir,
        image: MemoryImage {
            image: "memory".to_owned(),
            state: "state".to_owned(),
            page_size: PAGE,
            regions: vec![agentrun_artifact_format::Region {
                guest_base: 0,
                len: PAGES * PAGE,
            }],
            backend: "simulated".to_owned(),
            snapshot_format: "sim".to_owned(),
            cpu_template: "t2".to_owned(),
            compression: crate::Compression::Lz4,
        },
        parent: rounds.memory_chain,
    };
    let chain = encode_stop(&store, &order, "agentrun-test 1", &Stop::new()).unwrap();
    let document = crate::memory::sealed_chain(&store, chain, first.artifact_id)
        .unwrap()
        .document;
    let document = document.document();
    assert_eq!(document.generations.len(), 2, "the round's and the stop's");
    let mut expected = vec![0u8; (PAGES * PAGE) as usize];
    expected[PAGE as usize..(2 * PAGE) as usize].fill(0x11);
    expected[(2 * PAGE) as usize..(3 * PAGE) as usize].fill(0x22);
    assert_eq!(read_memory(document, &from_store(&store)), expected);
}
