use std::sync::Arc;

use parking_lot::Mutex;

use bytes::Bytes;
use http::{Request, Response};
use http_body_util::{BodyExt, Full};
use kube::client::Body;

use super::*;
use crate::crd::{SandboxBatchStatus, SandboxStatus};

type Seen = Arc<Mutex<Vec<(String, String, String, String)>>>;

/// A Kubernetes API that answers every request with an empty `Sandbox` and records it.
fn fake_client() -> (Client, Seen) {
    let seen: Seen = Arc::default();
    let record = Arc::clone(&seen);
    let service = tower::service_fn(move |request: Request<Body>| {
        let record = Arc::clone(&record);
        async move {
            let method = request.method().to_string();
            let uri = request.uri().to_string();
            let content_type = request
                .headers()
                .get(http::header::CONTENT_TYPE)
                .map(|v| v.to_str().unwrap().to_owned())
                .unwrap_or_default();
            let body = request.into_body().collect().await.unwrap().to_bytes();
            record.lock().push((
                method,
                uri,
                content_type,
                String::from_utf8_lossy(&body).to_string(),
            ));
            let answer = serde_json::json!({
                "apiVersion": "agentrun.io/v1alpha1",
                "kind": "Sandbox",
                "metadata": {"name": "s1", "namespace": "ns", "resourceVersion": "42"},
                "spec": {"template": "o/t"}
            });
            Ok::<_, std::convert::Infallible>(
                Response::builder()
                    .status(200)
                    .header("content-type", "application/json")
                    .body(Full::new(Bytes::from(answer.to_string())))
                    .unwrap(),
            )
        }
    });
    (Client::new(service, "ns"), seen)
}

fn place(name: &str) -> Place {
    Place {
        namespace: "ns".to_owned(),
        name: name.to_owned(),
        uid: "u1".to_owned(),
    }
}

fn json_of(body: &str) -> Value {
    serde_json::from_str(body).unwrap()
}

#[tokio::test]
async fn a_status_write_is_a_merge_patch_that_takes_away_what_is_not_there() {
    let (client, seen) = fake_client();
    let writer = KubeWriter::new(client, None);
    let was = SandboxStatus {
        phase: "running".to_owned(),
        endpoint: Some("https://s".to_owned()),
        create_started_at: Some("2026-12-01T00:00:00Z".to_owned()),
        ..SandboxStatus::default()
    };
    let status = SandboxStatus {
        phase: "gone".to_owned(),
        ..SandboxStatus::default()
    };
    let made = writer
        .status::<Sandbox>(&place("s1"), &was, &status, None)
        .await
        .unwrap();
    assert_eq!(made.as_deref(), Some("42"));
    let (method, uri, content_type, body) = seen.lock()[0].clone();
    assert_eq!(method, "PATCH");
    assert!(
        uri.starts_with("/apis/agentrun.io/v1alpha1/namespaces/ns/sandboxes/s1/status"),
        "{uri}"
    );
    assert!(uri.contains("fieldManager=agentrun-operator"), "{uri}");
    assert_eq!(content_type, "application/merge-patch+json");
    let body = json_of(&body);
    assert_eq!(body["status"]["phase"], "gone");
    for gone in ["endpoint", "createStartedAt"] {
        let member = body["status"].get(gone);
        assert_eq!(member, Some(&Value::Null), "{gone}");
    }
    assert_eq!(body["status"].get("sandboxId"), None);
    assert_eq!(body.get("metadata"), None);
}

#[tokio::test]
async fn a_write_that_must_not_pass_an_old_copy_names_its_version() {
    let (client, seen) = fake_client();
    let writer = KubeWriter::new(client, None);
    let status = SandboxStatus::default();
    writer
        .status::<Sandbox>(&place("s1"), &status, &status, Some("41"))
        .await
        .unwrap();
    let finalizers = [crate::crd::FINALIZER.to_owned()];
    writer
        .finalizers::<Sandbox>(&place("s1"), &finalizers, Some("41"))
        .await
        .unwrap();
    let seen = seen.lock();
    let status = json_of(&seen[0].3);
    assert_eq!(status["metadata"]["resourceVersion"], "41");
    assert!(seen[1].1.contains("/sandboxes/s1?"), "{}", seen[1].1);
    let body = json_of(&seen[1].3);
    assert_eq!(body["metadata"]["finalizers"][0], crate::crd::FINALIZER);
    assert_eq!(body["metadata"]["resourceVersion"], "41");
}

#[tokio::test]
async fn a_batch_status_goes_to_its_own_resource() {
    let (client, seen) = fake_client();
    let writer = KubeWriter::new(client, None);
    let was = SandboxBatchStatus::default();
    let status = SandboxBatchStatus {
        ready: 3,
        ..SandboxBatchStatus::default()
    };
    // The fake answers a `Sandbox` whatever it is asked, which is no batch.
    let _ = writer
        .status::<SandboxBatch>(&place("b1"), &was, &status, None)
        .await;
    let (_, uri, _, body) = seen.lock()[0].clone();
    assert!(
        uri.starts_with("/apis/agentrun.io/v1alpha1/namespaces/ns/sandboxbatches/b1/status"),
        "{uri}"
    );
    assert_eq!(json_of(&body)["status"]["ready"], 3);
}

#[tokio::test]
async fn an_event_names_its_resource_and_fits_its_note() {
    let (client, seen) = fake_client();
    let writer = KubeWriter::new(client, Some("pod-0".to_owned()));
    let note = "ended ".to_owned() + &"é".repeat(2_000);
    writer
        .tell::<Sandbox>(&place("s1"), Reason::DuplicateRemoved, note)
        .await;
    let (method, uri, _, body) = seen.lock()[0].clone();
    assert_eq!(method, "POST");
    assert!(uri.starts_with("/apis/events.k8s.io/v1/namespaces/ns/events"));
    let body = json_of(&body);
    assert_eq!(body["reason"], "DuplicateRemoved");
    assert_eq!(body["regarding"]["kind"], "Sandbox");
    assert_eq!(body["regarding"]["apiVersion"], "agentrun.io/v1alpha1");
    assert_eq!(body["regarding"]["uid"], "u1");
    let note = body["note"].as_str().unwrap();
    assert!((1_020..=NOTE_BYTES).contains(&note.len()), "{}", note.len());
}

#[test]
fn each_outcome_has_its_rate() {
    assert_eq!(action(Outcome::Released), Action::await_change());
    let soon = Duration::from_secs(5);
    assert_eq!(action(Outcome::Changing(soon)), Action::requeue(soon));
    let waits: Vec<Duration> = (0..200).map(|_| spread(STABLE)).collect();
    let (least, most) = (waits.iter().min().unwrap(), waits.iter().max().unwrap());
    assert!(*least >= Duration::from_secs(54), "{least:?}");
    assert!(*most <= Duration::from_secs(66), "{most:?}");
    assert!(*most - *least > Duration::from_secs(6), "they spread");
}

#[test]
fn a_copy_that_was_out_of_date_is_no_failure() {
    let refused = |code| {
        let status = kube::core::Status::failure("refused", "x").with_code(code);
        let refused: std::result::Result<(), _> = Err(kube::Error::Api(Box::new(status)));
        refused.context(KubeSnafu { what: "a write" }).unwrap_err()
    };
    let conflict = kube::core::Status::failure("old", "Conflict").with_code(409);
    let conflict: std::result::Result<(), _> = Err(kube::Error::Api(Box::new(conflict)));
    let conflict = conflict.context(KubeSnafu { what: "a write" }).unwrap_err();
    assert!(is_conflict(&conflict));
    assert!(!is_conflict(&refused(500)));
}

#[test]
fn the_operator_is_ready_while_its_passes_end() {
    let health = Health::default();
    let at = Duration::from_secs;
    assert!(health.ready_at(at(0)).is_err(), "nothing was read yet");
    health.resources.store(0, Ordering::Relaxed);
    assert_eq!(health.ready_at(at(3_600)), Ok(()), "nothing to do");
    health.resources.store(3, Ordering::Relaxed);
    health.last_pass.store(100_000, Ordering::Relaxed);
    assert_eq!(health.ready_at(at(399)), Ok(()));
    assert!(health.ready_at(at(401)).is_err());
}
