use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::Uuid;
use agentrun_internal_api::models as internal;
use parking_lot::Mutex;

use super::*;

/// A builder that answers what it is told, once released.
struct Scripted {
    answer: Mutex<Option<Result<BuiltToolkit, String>>>,
    built: Mutex<Vec<Uuid>>,
}

impl ToolkitBuilder for Scripted {
    fn build(
        &self,
        request: &internal::NodeToolkitBuildRequest,
        _deadline: Instant,
    ) -> Result<BuiltToolkit, String> {
        self.built.lock().push(request.operation_id);
        loop {
            if let Some(answer) = self.answer.lock().take() {
                return answer;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn request(operation: Uuid, deadline_ms: u64) -> internal::NodeToolkitBuildRequest {
    serde_json::from_value(serde_json::json!({
        "operation_id": operation,
        "toolkit": "art1-t0a1b2c3-0123456789abcdef0123456789abcdef",
        "tenant_id": "t0a1b2c3",
        "source": {"url": "https://tools.example/kit.tar"},
        "format": "tar",
        "extract": true,
        "owner": {"uid": 0, "gid": 0},
        "max_image_bytes": 20 << 20,
        "deadline_ms": deadline_ms,
        "allowed_hosts": ["tools.example"],
    }))
    .unwrap()
}

fn wait_ended(builds: &ToolkitBuilds, operation: Uuid) -> internal::NodeToolkitBuild {
    for _ in 0..400 {
        let status = builds.status(operation).unwrap();
        if status.state != internal::NodeToolkitBuildState::Building {
            return status;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the build never ended");
}

#[test]
fn a_build_answers_building_then_its_result_and_a_repeat_answers_the_same_build() {
    let builder = Arc::new(Scripted {
        answer: Mutex::new(None),
        built: Mutex::new(Vec::new()),
    });
    let builds = ToolkitBuilds::new(Arc::clone(&builder) as Arc<dyn ToolkitBuilder>);
    let operation = Uuid::now_v7();
    let later = now_ms() + 60_000;
    let started = builds.start(request(operation, later)).unwrap();
    assert_eq!(started.state, internal::NodeToolkitBuildState::Building);
    let again = builds.start(request(operation, later)).unwrap();
    assert_eq!(again.state, internal::NodeToolkitBuildState::Building);
    *builder.answer.lock() = Some(Ok(BuiltToolkit {
        digest: format!("sha256:{}", "ab".repeat(32)),
        size_bytes: 8_192,
        origin_id: "o1".to_owned(),
        origin: "objects/sha256:ab.0190f000aaaa7bbb8ccc000000000001".to_owned(),
    }));
    let ended = wait_ended(&builds, operation);
    assert_eq!(ended.state, internal::NodeToolkitBuildState::Ready);
    assert_eq!(ended.size_bytes, Some(8_192));
    assert_eq!(builder.built.lock().len(), 1, "one build an operation");
    let repeat = builds.start(request(operation, later)).unwrap();
    assert_eq!(repeat, ended);
    assert!(builds.status(Uuid::now_v7()).is_none());
}

#[test]
fn a_failed_build_says_why_and_a_late_or_third_one_is_not_started() {
    let builder = Arc::new(Scripted {
        answer: Mutex::new(Some(Err("the source answered 404".to_owned()))),
        built: Mutex::new(Vec::new()),
    });
    let builds = ToolkitBuilds::new(Arc::clone(&builder) as Arc<dyn ToolkitBuilder>);
    let operation = Uuid::now_v7();
    builds.start(request(operation, now_ms() + 60_000)).unwrap();
    let ended = wait_ended(&builds, operation);
    assert_eq!(ended.state, internal::NodeToolkitBuildState::Failed);
    assert_eq!(ended.error.as_deref(), Some("the source answered 404"));
    assert_eq!(
        builds.start(request(Uuid::now_v7(), 1)),
        Err(NotStarted::Late)
    );
    // Two builds hold every place; a third is refused until one ends.
    let first = Uuid::now_v7();
    let second = Uuid::now_v7();
    builds.start(request(first, now_ms() + 60_000)).unwrap();
    builds.start(request(second, now_ms() + 60_000)).unwrap();
    assert_eq!(
        builds.start(request(Uuid::now_v7(), now_ms() + 60_000)),
        Err(NotStarted::Busy)
    );
    for _ in 0..2 {
        *builder.answer.lock() = Some(Err("stop".to_owned()));
        while builder.answer.lock().is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    wait_ended(&builds, first);
    wait_ended(&builds, second);
}

/// A tenant's archive makes the error's text, of any length and in any script.
#[test]
fn an_error_is_cut_between_two_characters() {
    let text = format!("{}\u{4f60}\u{597d}", "a".repeat(4_095));
    let builds = ToolkitBuilds::new(Arc::new(Scripted {
        answer: Mutex::new(Some(Err(text))),
        built: Mutex::new(Vec::new()),
    }));
    let operation = Uuid::now_v7();
    builds.start(request(operation, now_ms() + 60_000)).unwrap();
    let ended = wait_ended(&builds, operation);
    assert_eq!(ended.state, internal::NodeToolkitBuildState::Failed);
    assert_eq!(ended.error, Some("a".repeat(4_095)));
}

#[test]
fn a_build_whose_thread_stops_has_failed_and_gives_its_place_back() {
    struct Stops;
    impl ToolkitBuilder for Stops {
        fn build(
            &self,
            _request: &internal::NodeToolkitBuildRequest,
            _deadline: Instant,
        ) -> Result<BuiltToolkit, String> {
            panic!("a defect of the builder")
        }
    }
    let builds = ToolkitBuilds::new(Arc::new(Stops));
    for _ in 0..=AT_ONCE {
        let operation = Uuid::now_v7();
        builds.start(request(operation, now_ms() + 60_000)).unwrap();
        let ended = wait_ended(&builds, operation);
        assert_eq!(ended.state, internal::NodeToolkitBuildState::Failed);
        assert!(ended.error.unwrap().contains("thread stopped"));
    }
}
