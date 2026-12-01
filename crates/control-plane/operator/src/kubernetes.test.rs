use std::sync::Arc;

use parking_lot::Mutex;

use bytes::Bytes;
use http::{Request, Response};
use http_body_util::{BodyExt, Full};
use kube::client::Body;

use super::*;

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
                "metadata": {"name": "s1", "namespace": "ns"},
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

#[tokio::test]
async fn a_status_write_is_a_merge_patch_of_the_status_subresource() {
    let (client, seen) = fake_client();
    let writer = KubeWriter::new(client);
    let status = SandboxStatus {
        phase: "running".to_owned(),
        sandbox_id: Some("sbx-1".to_owned()),
        ..SandboxStatus::default()
    };
    writer.sandbox_status("ns", "s1", &status).await.unwrap();
    let (method, uri, content_type, body) = seen.lock()[0].clone();
    assert_eq!(method, "PATCH");
    assert!(
        uri.starts_with("/apis/agentrun.io/v1alpha1/namespaces/ns/sandboxes/s1/status"),
        "{uri}"
    );
    assert!(uri.contains("fieldManager=agentrun-operator"));
    assert_eq!(content_type, "application/merge-patch+json");
    let body: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["status"]["sandboxId"], "sbx-1");
    assert_eq!(body["status"]["phase"], "running");
}

#[tokio::test]
async fn a_finalizer_write_names_the_resource_version_read() {
    let (client, seen) = fake_client();
    let writer = KubeWriter::new(client);
    writer
        .finalizers("ns", "s1", &[crate::crd::FINALIZER.to_owned()], Some("41"))
        .await
        .unwrap();
    let (method, uri, _, body) = seen.lock()[0].clone();
    assert_eq!(method, "PATCH");
    assert!(
        uri.starts_with("/apis/agentrun.io/v1alpha1/namespaces/ns/sandboxes/s1?"),
        "{uri}"
    );
    let body: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["metadata"]["finalizers"][0], crate::crd::FINALIZER);
    assert_eq!(body["metadata"]["resourceVersion"], "41");
}

#[tokio::test]
async fn a_batch_status_goes_to_its_own_resource() {
    let (client, seen) = fake_client();
    let writer = KubeWriter::new(client);
    writer
        .batch_status(
            "ns",
            "b1",
            &SandboxBatchStatus {
                ready: 3,
                ..SandboxBatchStatus::default()
            },
        )
        .await
        .unwrap();
    let (_, uri, _, body) = seen.lock()[0].clone();
    assert!(
        uri.starts_with("/apis/agentrun.io/v1alpha1/namespaces/ns/sandboxbatches/b1/status"),
        "{uri}"
    );
    assert!(body.contains("\"ready\":3"));
}

#[test]
fn a_reconcile_that_asks_no_requeue_awaits_a_change() {
    assert_eq!(action(None), Action::await_change());
    assert_eq!(
        action(Some(Duration::from_secs(5))),
        Action::requeue(Duration::from_secs(5))
    );
}
