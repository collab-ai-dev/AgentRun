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
    let mut into = job(&chain.text, &store, &dir.path().join("i.img"));
    into.into = Some(crate::records::jobs::IntoLayer {
        payload: dir.path().join("layer"),
        chain: "c".into(),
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

#[tokio::test]
async fn a_cancel_with_nothing_running_answers_at_once() {
    Flattens::new()
        .cancel(None, Duration::from_millis(10))
        .await
        .unwrap();
    assert_eq!(CANCEL_WAIT, Duration::from_secs(20));
}
