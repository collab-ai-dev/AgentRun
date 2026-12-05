use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use agentrun_artifact_format::PAGE_SIZE;

use super::{CANCEL_WAIT, Flattens};
use crate::records::RecordVersion;
use crate::records::jobs::{FlattenEnd, FlattenJob, Onto};
use crate::testkit::{memory_chain, tenant};

fn job(text: &str, roots: &std::path::Path, output: &std::path::Path) -> FlattenJob {
    FlattenJob {
        version: RecordVersion::CURRENT,
        key: "memory-flat".into(),
        manifest: text.to_string(),
        source: "origin".into(),
        tenant_id: tenant(),
        grants: Vec::new(),
        roots: vec![roots.to_path_buf()],
        output: output.to_path_buf(),
        onto: None,
        keep_writable: false,
        into: None,
    }
}

#[tokio::test]
async fn a_chain_held_whole_flattens_into_its_image() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    chain.write_to(&dir.path().join("store"));
    let output = dir.path().join("out").join("memory.img");
    let flattens = Flattens::new();
    let outcome = flattens
        .flatten(job(&chain.text, &dir.path().join("store"), &output))
        .await
        .unwrap();
    let FlattenEnd::Flattened {
        image_bytes,
        data_pages,
        zero_pages,
        written_bytes,
        verified_bytes,
    } = outcome.end
    else {
        panic!("{outcome:?}");
    };
    assert_eq!(image_bytes, 16 * PAGE_SIZE);
    // Base: pages 0, 4, 8, 12 zero; top: 1 and 2 data, 5 zero.
    assert_eq!(zero_pages, 4 + 1);
    assert_eq!(data_pages, 16 - 5);
    assert_eq!(written_bytes, data_pages * PAGE_SIZE);
    let data_bytes: u64 = chain
        .objects
        .iter()
        .filter(|(name, _)| chain.data.contains(name))
        .map(|(_, bytes)| bytes.len() as u64)
        .sum();
    assert_eq!(verified_bytes, data_bytes);
    assert_eq!(std::fs::read(&output).unwrap(), chain.image);
    let mode = std::fs::metadata(&output).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        mode, 0o444,
        "a flattened file is sealed unless kept writable"
    );
}

#[tokio::test]
async fn onto_places_only_the_named_generations() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    chain.write_to(&dir.path().join("store"));
    let output = dir.path().join("memory.img");
    std::fs::write(&output, vec![0xeeu8; chain.image.len()]).unwrap();
    let mut onto = job(&chain.text, &dir.path().join("store"), &output);
    onto.onto = Some(Onto {
        generations: vec![1],
    });
    onto.keep_writable = true;
    let outcome = Flattens::new().flatten(onto).await.unwrap();
    assert!(
        matches!(
            outcome.end,
            FlattenEnd::Flattened {
                data_pages: 2,
                zero_pages: 1,
                ..
            }
        ),
        "{outcome:?}"
    );
    let written = std::fs::read(&output).unwrap();
    let page = |p: usize| &written[p * 4096..(p + 1) * 4096];
    let image = |p: usize| &chain.image[p * 4096..(p + 1) * 4096];
    assert_eq!(page(1), image(1));
    assert_eq!(page(2), image(2));
    assert_eq!(page(5), image(5));
    assert!(
        page(3).iter().all(|b| *b == 0xee),
        "a base page stays as it was"
    );
}

#[tokio::test]
async fn an_object_that_is_not_its_digest_fails_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let store = dir.path().join("store");
    chain.write_to(&store);
    let data = store.join(chain.data[0].to_string());
    let mut bytes = std::fs::read(&data).unwrap();
    bytes[0] ^= 0xff;
    std::fs::write(&data, bytes).unwrap();
    let outcome = Flattens::new()
        .flatten(job(&chain.text, &store, &dir.path().join("m.img")))
        .await
        .unwrap();
    assert!(
        matches!(
            outcome.end,
            FlattenEnd::Failed {
                retryable: false,
                ..
            }
        ),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn a_missing_object_fails_retryably_and_a_bad_key_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let store = dir.path().join("store");
    chain.write_to(&store);
    std::fs::remove_file(store.join(chain.data[1].to_string())).unwrap();
    let outcome = Flattens::new()
        .flatten(job(&chain.text, &store, &dir.path().join("m.img")))
        .await
        .unwrap();
    assert!(
        matches!(
            outcome.end,
            FlattenEnd::Failed {
                retryable: true,
                ..
            }
        ),
        "{outcome:?}"
    );
    let mut bad = job(&chain.text, &store, &dir.path().join("m.img"));
    bad.key = "a/b".into();
    assert!(Flattens::new().flatten(bad).await.is_err());
    // A layer of another chain is refused for good.
    let full = memory_chain(16);
    full.write_to(&dir.path().join("full"));
    let layer = empty_layer(dir.path(), full.image.len() as u64);
    let mut into = job(&full.text, &dir.path().join("full"), &layer);
    into.into = Some(crate::records::jobs::IntoLayer {
        payload: layer,
        chain: "c".into(),
        steps: None,
    });
    let outcome = Flattens::new().flatten(into).await.unwrap();
    assert!(matches!(
        outcome.end,
        FlattenEnd::Failed {
            retryable: false,
            ..
        }
    ));
}

/// An empty writer of `size` bytes over `memory.base`, as the node makes one.
fn empty_layer(dir: &std::path::Path, size: u64) -> std::path::PathBuf {
    use agentrun_cow::delta::{FlushPolicy, ParentKind, PartKind, PayloadCache};
    let path = dir.join("layer.m.cow");
    let _ = std::fs::remove_file(&path);
    agentrun_cow::file::create_delta(
        &path,
        &agentrun_cow::DeltaHeader {
            size,
            sealed: false,
            parent_kind: ParentKind::RawFile,
            parent_name: "memory.base".to_owned(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::PageCache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        },
    )
    .unwrap();
    path
}

fn identity(text: &str) -> agentrun_identity::ChainIdentity {
    agentrun_artifact_format::MemoryChainDocument::decode(text.as_bytes())
        .unwrap()
        .identity()
}

#[tokio::test]
async fn into_fills_a_layer_that_over_an_image_of_the_older_generations_reads_as_the_chain() {
    use agentrun_cow::BlockSource as _;
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let store = dir.path().join("store");
    chain.write_to(&store);
    // The image of generation 0 alone: a prefix image.
    let image = dir.path().join("memory.base");
    std::fs::write(&image, vec![0u8; chain.image.len()]).unwrap();
    let mut prefix = job(&chain.text, &store, &image);
    prefix.onto = Some(Onto {
        generations: vec![0],
    });
    prefix.keep_writable = true;
    let outcome = Flattens::new().flatten(prefix).await.unwrap();
    assert!(
        matches!(outcome.end, FlattenEnd::Flattened { .. }),
        "{outcome:?}"
    );
    // The part, generation 1, filled into an empty layer.
    let layer = empty_layer(dir.path(), chain.image.len() as u64);
    let mut into = job(&chain.text, &store, &layer);
    into.onto = Some(Onto {
        generations: vec![1],
    });
    into.into = Some(crate::records::jobs::IntoLayer {
        payload: layer.clone(),
        chain: identity(&chain.text).to_string(),
        steps: None,
    });
    let outcome = Flattens::new().flatten(into).await.unwrap();
    assert!(
        matches!(
            outcome.end,
            FlattenEnd::Flattened {
                data_pages: 2,
                zero_pages: 1,
                ..
            }
        ),
        "{outcome:?}"
    );
    let bytes = std::fs::read(&layer).unwrap();
    let sealed = agentrun_cow::SealedDelta::decode(&bytes).unwrap();
    let header = sealed.header().clone();
    assert!(header.sealed);
    assert_eq!(
        header.remote,
        Some(agentrun_cow::delta::RemotePart {
            digest: *identity(&chain.text).as_bytes(),
            first: 1,
            last: 1,
        })
    );
    // The layer owns pages 1 and 2 as data and 5 as zero; every other page is its parent's.
    let owned: Vec<(u64, agentrun_cow::Ownership)> = sealed.map().owned().collect();
    assert_eq!(
        owned,
        vec![
            (1, agentrun_cow::Ownership::Data),
            (2, agentrun_cow::Ownership::Data),
            (5, agentrun_cow::Ownership::Zero),
        ]
    );
    let base_bytes = std::fs::read(&image).unwrap();
    let base = agentrun_cow::RawFile::new(&base_bytes, chain.image.len() as u64).unwrap();
    let read = agentrun_cow::Chain::new(vec![sealed], &base).unwrap();
    for page in 0..16u64 {
        let mut block = [0u8; 4096];
        read.read_block(page, &mut block).unwrap();
        let at = (page * PAGE_SIZE) as usize;
        assert_eq!(&block[..], &chain.image[at..at + 4096], "page {page}");
    }
    let mode = std::fs::metadata(&layer).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o444);
}

#[tokio::test]
async fn a_layer_filled_in_steps_reads_as_the_chain_once_its_last_step_seals_it() {
    use agentrun_cow::BlockSource as _;
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let store = dir.path().join("store");
    chain.write_to(&store);
    let layer = empty_layer(dir.path(), chain.image.len() as u64);
    let step = |generation: u32, first: u32, seal: bool| {
        let mut step = job(&chain.text, &store, &layer);
        step.onto = Some(Onto {
            generations: vec![generation],
        });
        step.keep_writable = !seal;
        step.into = Some(crate::records::jobs::IntoLayer {
            payload: layer.clone(),
            chain: identity(&chain.text).to_string(),
            steps: Some(crate::records::jobs::LayerSteps { first, seal }),
        });
        step
    };
    // The first step places generation 0 and leaves the layer open.
    let outcome = Flattens::new().flatten(step(0, 0, false)).await.unwrap();
    assert!(
        matches!(outcome.end, FlattenEnd::Flattened { .. }),
        "{outcome:?}"
    );
    let header = {
        let file = std::fs::File::open(&layer).unwrap();
        agentrun_cow::file::read_header(&agentrun_cow::PositionalIo::new(file)).unwrap()
    };
    assert!(!header.sealed, "a step that does not seal leaves a writer");
    // A step below the part's first is refused, and leaves the layer as it was.
    let outcome = Flattens::new().flatten(step(0, 1, false)).await.unwrap();
    assert!(
        matches!(
            outcome.end,
            FlattenEnd::Failed {
                retryable: false,
                ..
            }
        ),
        "{outcome:?}"
    );
    // The last places generation 1 over what the first placed and seals the part 0 to 1: page
    // 5, data in generation 0, reads as zero, and pages 1 and 2 as generation 1 wrote them.
    let outcome = Flattens::new().flatten(step(1, 0, true)).await.unwrap();
    assert!(
        matches!(
            outcome.end,
            FlattenEnd::Flattened {
                data_pages: 2,
                zero_pages: 1,
                ..
            }
        ),
        "{outcome:?}"
    );
    let bytes = std::fs::read(&layer).unwrap();
    let sealed = agentrun_cow::SealedDelta::decode(&bytes).unwrap();
    assert_eq!(
        sealed.header().remote,
        Some(agentrun_cow::delta::RemotePart {
            digest: *identity(&chain.text).as_bytes(),
            first: 0,
            last: 1,
        })
    );
    let zeros = vec![0u8; chain.image.len()];
    let base = agentrun_cow::RawFile::new(&zeros, chain.image.len() as u64).unwrap();
    let read = agentrun_cow::Chain::new(vec![sealed], &base).unwrap();
    for page in 0..16u64 {
        let mut block = [0u8; 4096];
        read.read_block(page, &mut block).unwrap();
        let at = (page * PAGE_SIZE) as usize;
        assert_eq!(&block[..], &chain.image[at..at + 4096], "page {page}");
    }
    let mode = std::fs::metadata(&layer).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o444);
}

#[tokio::test]
async fn into_refuses_a_part_of_generations_apart_and_a_layer_that_is_not_an_empty_writer() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let store = dir.path().join("store");
    chain.write_to(&store);
    let refused = |end: &FlattenEnd| {
        matches!(
            end,
            FlattenEnd::Failed {
                retryable: false,
                ..
            }
        )
    };
    let into = |layer: &std::path::Path, generations: Option<Vec<u32>>| {
        let mut into = job(&chain.text, &store, layer);
        into.onto = generations.map(|generations| Onto { generations });
        into.into = Some(crate::records::jobs::IntoLayer {
            payload: layer.to_path_buf(),
            chain: identity(&chain.text).to_string(),
            steps: None,
        });
        into
    };
    let layer = empty_layer(dir.path(), chain.image.len() as u64);
    let outcome = Flattens::new()
        .flatten(into(&layer, Some(vec![0, 2])))
        .await
        .unwrap();
    assert!(refused(&outcome.end), "{outcome:?}");
    let small = empty_layer(dir.path(), 4096);
    let outcome = Flattens::new().flatten(into(&small, None)).await.unwrap();
    assert!(refused(&outcome.end), "{outcome:?}");
    // A sealed layer is no empty writer.
    let layer = empty_layer(dir.path(), chain.image.len() as u64);
    let outcome = Flattens::new().flatten(into(&layer, None)).await.unwrap();
    assert!(
        matches!(outcome.end, FlattenEnd::Flattened { .. }),
        "{outcome:?}"
    );
    std::fs::set_permissions(&layer, std::fs::Permissions::from_mode(0o644)).unwrap();
    let outcome = Flattens::new().flatten(into(&layer, None)).await.unwrap();
    assert!(refused(&outcome.end), "{outcome:?}");
}

#[tokio::test]
async fn a_cancel_with_nothing_running_answers_at_once() {
    Flattens::new()
        .cancel(None, Duration::from_millis(10))
        .await
        .unwrap();
    assert_eq!(CANCEL_WAIT, Duration::from_secs(20));
}
