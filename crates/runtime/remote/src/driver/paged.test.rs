use agentrun_remote_reads::{Engine, EngineSettings};

use super::*;
use crate::backing::{BackingEvents, Liveness, OpenPlace};
use crate::records::backing::TakeOver;
use crate::records::{RecordDir, RecordWaker};
use crate::testkit::{memory_chain, memory_spec, root_spec};

fn sources() -> FillSources {
    FillSources {
        indexes: Default::default(),
        engine: Engine::new(EngineSettings::default()),
        cache: None,
        sources: Vec::new(),
        peers: None,
        complete: Vec::new(),
    }
}

fn paging(takes_over: bool) -> Paging {
    let terms = PagerTerms { takes_over };
    let reads = ReadTerms::default();
    Paging::new(terms, sources(), &[], reads, Handle::current(), None)
}

fn context(dir: &std::path::Path) -> OpenContext {
    OpenContext {
        backing: 1,
        records: RecordDir::new(dir.to_path_buf(), RecordWaker::new().0),
        liveness: Liveness::new(),
        events: BackingEvents::new().0,
        resume: None,
        place: OpenPlace::none(),
    }
}

/// The specification of a memory backing that names no device.
fn paged(dir: &std::path::Path) -> MemoryBackingSpec {
    MemoryBackingSpec {
        manifest: memory_chain(8).text,
        device: None,
        ..memory_spec(dir, 1, "one")
    }
}

#[tokio::test]
async fn a_host_without_devices_refuses_what_needs_one() {
    let dir = tempfile::tempdir().unwrap();
    let driver = paging(true);
    let unsupported = |error: RemoteError| matches!(error, RemoteError::Unsupported { .. });
    let spec = memory_spec(dir.path(), 1, "one");
    assert!(spec.device.is_some());
    let asked = driver.open_memory(&spec, context(dir.path()));
    assert!(unsupported(asked.unwrap_err()));
    let asked = driver.open_rootfs(&root_spec(dir.path(), 1, "one"), context(dir.path()));
    assert!(unsupported(asked.unwrap_err()));
}

#[tokio::test]
async fn a_node_that_allows_no_pager_and_a_chain_that_is_none_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let driver = paging(true);
    let open = |terms, spec: &MemoryBackingSpec| {
        super::open(
            &driver.reading,
            terms,
            &driver.left,
            spec,
            context(dir.path()),
        )
        .map(drop)
        .map_err(|error| error.to_string())
    };
    let off = open(None, &paged(dir.path())).unwrap_err();
    assert!(off.contains("is off"), "{off}");
    let undecoded = MemoryBackingSpec {
        manifest: "{}".to_owned(),
        ..paged(dir.path())
    };
    let undecoded = open(Some(driver.terms), &undecoded).unwrap_err();
    assert!(undecoded.contains("does not decode"), "{undecoded}");
}

#[tokio::test]
async fn a_guest_of_a_gone_pager_is_taken_over_only_where_the_node_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let left = MemoryBackingSpec {
        take_over: Some(TakeOver {
            pid: 1,
            start_time: 1,
            uid: 0,
        }),
        ..paged(dir.path())
    };
    let refused = paging(false).open_memory(&left, context(dir.path()));
    let refused = refused.unwrap_err().to_string();
    assert!(refused.contains("takes no guest over"), "{refused}");
}

// A pager is Linux's alone.
#[cfg(not(target_os = "linux"))]
#[tokio::test]
async fn a_system_without_userfaultfd_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let driver = paging(true);
    assert!(!driver.pages_memory());
    let asked = driver.open_memory(&paged(dir.path()), context(dir.path()));
    assert!(matches!(
        asked.unwrap_err(),
        RemoteError::Unsupported { .. }
    ));
}
