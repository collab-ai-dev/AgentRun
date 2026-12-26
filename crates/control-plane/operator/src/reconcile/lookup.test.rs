use agentrun_api::models::{ErrorCode, SandboxList, SandboxState, VcpusResize};

use super::super::testkit::{Cell, record, refusal};
use super::*;
use crate::api::HttpPublicApi;

const KEY: &str = "agentrun.io/operator-key";

fn cell_of(count: usize, page: usize) -> Cell {
    let cell = Cell::default();
    {
        let mut s = cell.0.lock();
        s.page = page;
        for n in 0..count {
            let labels = [(KEY, "mine")];
            s.add(
                record(&format!("s-{n:05}"), SandboxState::Running, &labels),
                0,
            );
        }
    }
    cell
}

#[tokio::test(start_paused = true)]
async fn a_list_is_followed_to_its_last_page() {
    let cell = cell_of(140, 2);
    let found = complete(&cell, KEY, "mine").await.unwrap();
    assert_eq!(found.len(), 140);
    assert_eq!(cell.0.lock().lists, 70);
}

fn is_incomplete(list: ApiResult<Vec<Sandbox>>) -> String {
    match list {
        Err(ApiError::Incomplete { reason, .. }) => reason,
        other => panic!("{other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_list_longer_than_its_bound_is_an_error_and_not_a_short_list() {
    let cell = cell_of(LIST_PAGES + 1, 1);
    assert!(is_incomplete(complete(&cell, KEY, "mine").await).contains("pages"));
}

#[tokio::test(start_paused = true)]
async fn a_list_that_leaves_something_out_is_no_list() {
    let cell = cell_of(3, 2);
    cell.0.lock().silent.insert(9);
    // The API refuses it, and one that does not know how to says what is missing.
    assert!(is_incomplete(complete(&cell, KEY, "mine").await).contains("owner_unavailable"));
    cell.0.lock().is_lenient = true;
    assert_eq!(
        is_incomplete(complete(&cell, KEY, "mine").await),
        "1 nodes did not answer"
    );
}

#[tokio::test(start_paused = true)]
async fn a_refused_token_is_not_a_short_list() {
    let cell = cell_of(1, 2);
    let error = refusal(401, ErrorCode::Unauthenticated, false);
    cell.0.lock().read_error = Some(error.clone());
    assert_eq!(complete(&cell, KEY, "mine").await, Err(error));
}

/// An API whose pages never end, or never come.
struct Endless {
    is_silent: bool,
}

impl SandboxApi for Endless {
    async fn list(&self, _: &str, _: &str, _: Option<&str>) -> ApiResult<SandboxList> {
        if self.is_silent {
            std::future::pending::<()>().await;
        }
        Ok(SandboxList {
            sandboxes: vec![record("other", SandboxState::Running, &[(KEY, "other")])],
            next_cursor: Some("again".to_owned()),
            ..SandboxList::default()
        })
    }

    async fn create(&self, _: &agentrun_api::models::CreateSandboxRequest) -> ApiResult<Sandbox> {
        unreachable!()
    }

    async fn get(&self, _: &str) -> ApiResult<Sandbox> {
        unreachable!()
    }

    async fn pause(&self, _: &str, _: &str) -> ApiResult<()> {
        unreachable!()
    }

    async fn resume(&self, _: &str, _: &str) -> ApiResult<()> {
        unreachable!()
    }

    async fn kill(&self, _: &str, _: &str) -> ApiResult<()> {
        unreachable!()
    }
}

#[tokio::test(start_paused = true)]
async fn a_list_has_an_end_in_pages_and_in_time() {
    let looping = Endless { is_silent: false };
    assert!(is_incomplete(complete(&looping, KEY, "mine").await).contains("itself"));
    let started = tokio::time::Instant::now();
    let silent = Endless { is_silent: true };
    assert_eq!(
        is_incomplete(complete(&silent, KEY, "mine").await),
        "it took 30 s"
    );
    assert_eq!(started.elapsed(), LIST_TIME);
}

#[tokio::test]
async fn a_sandbox_without_the_label_is_never_taken() {
    // A server that ignores the filter answers every sandbox of the tenant.
    struct Open(Cell);
    impl SandboxApi for Open {
        async fn list(&self, _: &str, _: &str, _: Option<&str>) -> ApiResult<SandboxList> {
            let s = self.0.0.lock();
            Ok(SandboxList {
                sandboxes: s.lives.iter().map(|l| l.record.clone()).collect(),
                ..SandboxList::default()
            })
        }
        async fn create(
            &self,
            _: &agentrun_api::models::CreateSandboxRequest,
        ) -> ApiResult<Sandbox> {
            unreachable!()
        }
        async fn get(&self, _: &str) -> ApiResult<Sandbox> {
            unreachable!()
        }
        async fn pause(&self, _: &str, _: &str) -> ApiResult<()> {
            unreachable!()
        }
        async fn resume(&self, _: &str, _: &str) -> ApiResult<()> {
            unreachable!()
        }
        async fn kill(&self, _: &str, _: &str) -> ApiResult<()> {
            unreachable!()
        }
    }
    let cell = cell_of(1, 0);
    cell.0
        .lock()
        .add(record("another", SandboxState::Running, &[]), 0);
    let found = complete(&Open(cell), KEY, "mine").await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].sandbox_id, "s-00000");
}

#[test]
fn a_sandbox_is_known_by_its_template_and_its_size() {
    let sandbox = record("s", SandboxState::Running, &[]);
    for template in ["owner/tpl", "owner/tpl@3"] {
        assert!(is_made_of(&sandbox, template, None, None), "{template}");
    }
    for template in ["owner/tp", "owner/tpl@2", "owner/tpl@33", "tpl"] {
        assert!(!is_made_of(&sandbox, template, None, None), "{template}");
    }
    assert!(is_made_of(&sandbox, "owner/tpl", Some(2), Some(512)));
    assert!(!is_made_of(&sandbox, "owner/tpl", Some(4), None));
    assert!(!is_made_of(&sandbox, "owner/tpl", None, Some(1_024)));
    let resizable = Sandbox {
        vcpus_resize: Some(VcpusResize::default()),
        ..sandbox
    };
    assert!(is_made_of(&resizable, "owner/tpl", Some(4), None));
}

#[test]
fn the_one_on_record_stays_then_the_oldest_that_runs_then_the_lowest_id() {
    let of = |id: &str, state, created_at_ms| Sandbox {
        created_at_ms,
        ..record(id, state, &[])
    };
    let all = || {
        vec![
            of("d", SandboxState::Running, 2),
            of("c", SandboxState::Running, 2),
            of("b", SandboxState::Running, 5),
            of("a", SandboxState::Paused, 1),
        ]
    };
    let kept = |known: Option<&str>, found: Vec<Sandbox>| {
        let mut found = found;
        let kept = keep(&mut found, known).map(|s| s.sandbox_id);
        (kept, found.len())
    };
    assert_eq!(kept(Some("b"), all()), (Some("b".to_owned()), 3));
    assert_eq!(kept(Some("gone"), all()), (Some("c".to_owned()), 3));
    assert_eq!(kept(None, all()), (Some("c".to_owned()), 3));
    let paused = vec![of("a", SandboxState::Paused, 1)];
    assert_eq!(kept(None, paused), (Some("a".to_owned()), 0));
    assert_eq!(kept(None, Vec::new()), (None, 0));
}

/// The production client is a [`SandboxApi`] whose futures a controller may run.
#[test]
fn the_list_of_the_production_client_is_send() {
    fn is_send<T: Send>(_: &T) {}
    fn check(api: &HttpPublicApi) {
        is_send(&complete(api, KEY, "mine"));
    }
    let _ = check;
}
