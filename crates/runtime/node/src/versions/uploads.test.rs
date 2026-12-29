use super::*;
use crate::versions::store::Policy;
use crate::versions::testing::{Bench, deltas};

const DOCUMENT: &str = "sha256:aa";

fn chain(document: &str, sets: &[&str]) -> DurableChain {
    DurableChain {
        document: document.to_owned(),
        layers: sets
            .iter()
            .map(|set| super::super::record::DurableLayer {
                level: 0,
                blocks: Some((*set).to_owned()),
            })
            .collect(),
    }
}

/// Files as a turn would have staged them.
fn sent(bench: &Bench, document: &str, sets: &[&str]) -> SentChain {
    let chain = chain(document, sets);
    let dir = bench.root.path().join("staged");
    std::fs::create_dir_all(&dir).unwrap();
    let files = chain.files().into_iter().map(|name| {
        let path = dir.join(&name);
        std::fs::write(&path, &name).unwrap();
        (name, path)
    });
    SentChain {
        files: files.collect(),
        chain,
    }
}

fn durable(bench: &mut Bench, store: &mut VersionStore, byte: u8) -> DiskVersionId {
    bench.write(u64::from(byte), 1, byte);
    let head = bench.cut();
    let mut take = bench.take(&head, 0);
    take.durable = true;
    store.take(&take).unwrap().id
}

#[test]
fn the_exact_bytes_of_the_last_upload() {
    let uploaded = Uploaded {
        head: Some("a.d1.cow".to_owned()),
        chain: DurableChain {
            document: DOCUMENT.to_owned(),
            layers: vec![
                super::super::record::DurableLayer {
                    level: 255,
                    blocks: None,
                },
                super::super::record::DurableLayer {
                    level: 0,
                    blocks: Some("sha256:bb".to_owned()),
                },
            ],
        },
    };
    let text = serde_json::to_string(&uploaded).unwrap();
    assert_eq!(
        text,
        r#"{"head":"a.d1.cow","chain":{"document":"sha256:aa","layers":[{"level":255},{"level":0,"blocks":"sha256:bb"}]}}"#
    );
    let unknown = text.replace("\"chain\"", "\"more\":1,\"chain\"");
    assert!(serde_json::from_str::<Uploaded>(&unknown).is_err());
}

#[test]
fn the_files_of_the_last_upload_stay_until_the_next_one_is_recorded() {
    let mut bench = Bench::new(64);
    let mut store = bench.store(Policy::default());
    let first = durable(&mut bench, &mut store, 1);
    let sent_first = sent(&bench, DOCUMENT, &["sha256:b1"]);
    assert!(store.recorded(first, &sent_first).unwrap());
    let head = store.uploaded().unwrap().head.clone().unwrap();
    // The version goes, and the chain that the next upload goes over stays with its files.
    store.delete(first).unwrap();
    assert_eq!(deltas(&store), [head]);
    let again = bench.store(Policy::default());
    assert_eq!(again.counted(), store.counted());
    assert_eq!(again.uploaded(), store.uploaded());

    let second = durable(&mut bench, &mut store, 2);
    let into = bench.root.path().join("laid");
    std::fs::create_dir(&into).unwrap();
    let laid = store.lay_out_upload(second, &into).unwrap().unwrap();
    let (earlier, below) = laid.earlier.unwrap();
    assert_eq!(below, sent_first.chain);
    for name in [&laid.head, &earlier].into_iter().chain(&below.files()) {
        assert!(into.join(name).exists(), "{name}");
    }
    let sent_second = sent(&bench, "sha256:cc", &["sha256:b1", "sha256:b2"]);
    assert!(store.recorded(second, &sent_second).unwrap());
    store.delete(second).unwrap();
    let names = store.dir().names().unwrap();
    let ours: Vec<&String> = names
        .iter()
        .filter(|name| name.contains("sha256"))
        .collect();
    assert_eq!(
        ours,
        ["sha256:b1.blocks", "sha256:b2.blocks", "sha256:cc.document"]
    );
    // One that is not here any more is not recorded, and the chain stays as it is.
    assert!(!store.recorded(second, &sent_first).unwrap());
    assert_eq!(store.uploaded().unwrap().chain, sent_second.chain);
}

#[test]
fn the_directory_of_uploads_is_there_exactly_while_a_version_waits() {
    let mut bench = Bench::new(64);
    let mut store = bench.store(Policy::default());
    let versions: Vec<DiskVersionId> = (1..=4)
        .map(|byte| durable(&mut bench, &mut store, byte))
        .collect();
    let local = bench.version(&mut store, 9, 9);
    assert_eq!(store.waiting(0), versions);
    let recorded = sent(&bench, DOCUMENT, &["sha256:b1"]);
    store.recorded(versions[0], &recorded).unwrap();
    assert!(store.dir().uploading());
    store
        .give_up(versions[1], UploadRefused::OverQuota)
        .unwrap();
    store.delete(versions[2]).unwrap();
    // The sandbox ends: what waits stays.
    assert_eq!(store.drop_all_but_waiting(1).unwrap(), 3);
    assert!(store.version(local).is_none());
    assert!(store.dir().uploading());
    let again = bench.store(Policy::default());
    assert_eq!(again.versions(), store.versions());
    assert_eq!(again.waiting(0), [versions[3]]);
    store.recorded_before(versions[3], "sha256:dd").unwrap();
    assert!(!store.dir().uploading());
    // It is recorded with a document that this node does not have: nothing stands on it.
    assert_eq!(store.uploaded().unwrap().chain, recorded.chain);
    let Durability::Durable { chain } = &store.versions()[0].durability else {
        panic!("the version is not durable");
    };
    assert_eq!(
        (chain.document.as_str(), chain.layers.len()),
        ("sha256:dd", 0)
    );

    // A version on this node alone may be asked for later: then something waits again.
    let later = bench.version(&mut store, 10, 10);
    assert!(store.request_upload(later).unwrap().uploading());
    assert!(store.dir().uploading());
    // One past its end time waits for nothing.
    store
        .amend(later, |record| record.expires_at_ms = Some(5))
        .unwrap();
    assert_eq!(store.waiting(4), [later]);
    assert!(store.waiting(5).is_empty());
}

#[test]
fn a_commit_that_is_out_is_known_until_it_is_answered() {
    let mut bench = Bench::new(64);
    let mut store = bench.store(Policy::default());
    let (one, other) = (
        durable(&mut bench, &mut store, 1),
        durable(&mut bench, &mut store, 2),
    );
    assert_eq!(store.begin_commit(one).unwrap().id, one);
    store.begin_commit(other).unwrap();
    assert!(store.commit_is_out(one) && store.commit_is_out(other));
    store.commit_ended(one);
    assert!(!store.commit_is_out(one) && store.commit_is_out(other));
    store.give_up(other, UploadRefused::Failed).unwrap();
    assert!(!store.commit_is_out(other));
    assert!(store.begin_commit(other).is_none());
}
