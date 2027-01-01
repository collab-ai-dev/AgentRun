use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::{GenerationData, MemoryChainDocument, PAGE_SIZE};
use agentrun_remote_reads::{ChunkStore, ObjectRef, SparseCache};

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
        chunks: false,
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
async fn a_part_is_filled_from_the_sparse_cache_where_no_root_holds_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let store = dir.path().join("store");
    chain.write_to(&store);
    // The base's data is nowhere, and the part's own in chunks alone.
    let cache = SparseCache::new(&dir.path().join("sparse"));
    let document = MemoryChainDocument::decode(chain.text.as_bytes()).unwrap();
    let data = |generation: usize| match &document.document().generations[generation].data {
        GenerationData::Raw { object } | GenerationData::Zfile { object, .. } => object.clone(),
        GenerationData::Empty => panic!("no data"),
    };
    std::fs::remove_file(store.join(data(0).name.to_string())).unwrap();
    let own = store.join(data(1).name.to_string());
    let bytes = std::fs::read(&own).unwrap();
    std::fs::remove_file(own).unwrap();
    let output = dir.path().join("memory.img");
    std::fs::write(&output, vec![0xeeu8; chain.image.len()]).unwrap();
    let ask = |chunks: bool| FlattenJob {
        chunks,
        onto: Some(Onto {
            generations: vec![1],
        }),
        ..job(&chain.text, &store, &output)
    };
    let cache: Arc<dyn ChunkStore> = Arc::new(cache);
    let flattens = Flattens::over(Some(Arc::clone(&cache)));
    let not_here = |end: &FlattenEnd| matches!(end, FlattenEnd::Failed { reason, retryable: true, .. } if reason.contains("not held whole"));
    let outcome = flattens.flatten(ask(true)).await.unwrap();
    assert!(not_here(&outcome.end), "no chunk is here: {outcome:?}");
    let object = ObjectRef::new(data(1).name, bytes.len() as u64);
    cache.write_run(&object, 0, &[bytes.into()]).unwrap();
    let outcome = flattens.flatten(ask(false)).await.unwrap();
    assert!(
        not_here(&outcome.end),
        "the job reads its roots alone: {outcome:?}"
    );
    let outcome = flattens.flatten(ask(true)).await.unwrap();
    let FlattenEnd::Flattened { data_pages, .. } = outcome.end else {
        panic!("{outcome:?}");
    };
    // The newest generation holds pages 1 and 2.
    assert_eq!(data_pages, 2);
    let filled = std::fs::read(&output).unwrap();
    let pages = PAGE_SIZE as usize..3 * PAGE_SIZE as usize;
    assert_eq!(filled[pages.clone()], chain.image[pages]);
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

/// A round of a move places one generation in the stop: it reads nothing of those beneath it.
#[tokio::test]
async fn onto_checks_only_what_it_places() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let store = dir.path().join("store");
    chain.write_to(&store);
    let base = store.join(chain.data[0].to_string());
    let damaged = vec![0xeeu8; std::fs::metadata(&base).unwrap().len() as usize];
    std::fs::write(&base, damaged).unwrap();
    let output = dir.path().join("memory.img");
    std::fs::write(&output, vec![0u8; chain.image.len()]).unwrap();
    let mut onto = job(&chain.text, &store, &output);
    onto.onto = Some(Onto {
        generations: vec![1],
    });
    let outcome = Flattens::new().flatten(onto).await.unwrap();
    let FlattenEnd::Flattened { verified_bytes, .. } = outcome.end else {
        panic!("{outcome:?}");
    };
    let newer = std::fs::metadata(store.join(chain.data[1].to_string())).unwrap();
    assert_eq!(verified_bytes, newer.len());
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

/// Whether `end` is a failure that a retry does not mend.
fn is_refused(end: &FlattenEnd) -> bool {
    matches!(
        end,
        FlattenEnd::Failed {
            retryable: false,
            ..
        }
    )
}

/// The output's path is another process's: what lies there already is never removed, followed or
/// written to unless it is a file of the image that the node made.
#[tokio::test]
async fn a_file_that_is_not_the_flatten_s_is_left_as_it_is() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let store = dir.path().join("store");
    chain.write_to(&store);
    let onto = |output: &std::path::Path, generations: Vec<u32>| {
        let mut onto = job(&chain.text, &store, output);
        onto.onto = Some(Onto { generations });
        onto
    };
    let file = |name: &str, bytes: usize| {
        let path = dir.path().join(name);
        std::fs::write(&path, vec![0xeeu8; bytes]).unwrap();
        path
    };
    let image = chain.image.len();
    let taken = file("taken", image);
    let short = file("short", image - 1);
    let linked = file("linked", image);
    std::fs::hard_link(&linked, dir.path().join("second-name")).unwrap();
    let target = file("target", image);
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let past = file("past", image);
    let jobs = [
        (&taken, job(&chain.text, &store, &taken)),
        (&target, job(&chain.text, &store, &link)),
        (&short, onto(&short, vec![1])),
        (&linked, onto(&linked, vec![1])),
        (&target, onto(&link, vec![1])),
        (&past, onto(&past, vec![1, 2])),
    ];
    for (path, job) in jobs {
        let seen = |path| {
            let meta = std::fs::metadata(path).unwrap();
            (meta.ino(), meta.mode(), std::fs::read(path).unwrap())
        };
        let before = seen(path);
        let outcome = Flattens::new().flatten(job).await.unwrap();
        assert!(is_refused(&outcome.end), "{}: {outcome:?}", path.display());
        assert!(before == seen(path), "{} changed", path.display());
    }
    assert!(link.is_symlink());
}

#[tokio::test]
async fn a_flatten_that_fails_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let store = dir.path().join("store");
    chain.write_to(&store);
    let newer = store.join(chain.data[1].to_string());
    let bytes = std::fs::read(&newer).unwrap();
    std::fs::remove_file(&newer).unwrap();
    let output = dir.path().join("m.img");
    let ask = || job(&chain.text, &store, &output);
    let outcome = Flattens::new().flatten(ask()).await.unwrap();
    assert!(matches!(outcome.end, FlattenEnd::Failed { .. }));
    assert!(!output.exists());
    // The same name serves the retry.
    std::fs::write(&newer, bytes).unwrap();
    let outcome = Flattens::new().flatten(ask()).await.unwrap();
    assert!(
        matches!(outcome.end, FlattenEnd::Flattened { .. }),
        "{outcome:?}"
    );
    assert_eq!(std::fs::read(&output).unwrap(), chain.image);
}

/// What was made goes with its flatten unless that ended well, and another file that took the name
/// meanwhile stays.
#[test]
fn an_output_goes_unless_it_is_kept() {
    use super::Output;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("deep").join("m.img");
    drop(Output::create(&path, 8192).unwrap());
    assert!(!path.exists());
    let output = Output::create(&path, 8192).unwrap();
    assert!(is_refused(&Output::create(&path, 8192).unwrap_err()));
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 8192);
    output.keep();
    assert!(path.exists());
    std::fs::remove_file(&path).unwrap();
    let output = Output::create(&path, 8192).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, b"another's").unwrap();
    drop(output);
    assert_eq!(std::fs::read(&path).unwrap(), b"another's");
}

/// Pages that a newer generation zeroes give their blocks back.
#[cfg(target_os = "linux")] // Only Linux makes holes here.
#[test]
fn zeros_onto_an_image_are_holes() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m.img");
    std::fs::write(&path, vec![0xeeu8; 1 << 20]).unwrap();
    let output = super::Output::existing(&path, Some(1 << 20)).unwrap();
    let before = std::fs::metadata(&path).unwrap().blocks();
    let written = output.zero(256 << 10, &vec![0u8; 512 << 10]).unwrap();
    let after = std::fs::metadata(&path).unwrap();
    assert_eq!(after.len(), 1 << 20);
    if written == 0 {
        assert!(after.blocks() < before, "{} of {before}", after.blocks());
    }
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes[256 << 10..768 << 10].iter().all(|byte| *byte == 0));
    assert!(bytes[..256 << 10].iter().all(|byte| *byte == 0xee));
}

/// Two asks of one key that name two files are two pieces of work: the second is not told that its
/// file is written.
#[tokio::test]
async fn a_key_that_runs_answers_for_its_own_output_alone() {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let store = dir.path().join("store");
    chain.write_to(&store);
    let flattens = Flattens::new();
    let (_running, done) = tokio::sync::watch::channel(None);
    flattens.running.lock().insert(
        "memory-flat".to_owned(),
        super::Running {
            stop: Arc::new(AtomicBool::new(false)),
            output: dir.path().join("one.img"),
            done,
        },
    );
    let other = job(&chain.text, &store, &dir.path().join("other.img"));
    let error = flattens.flatten(other).await.unwrap_err();
    assert!(error.to_string().contains("another file"), "{error}");
}
