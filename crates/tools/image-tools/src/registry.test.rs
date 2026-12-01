use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderMap, Response, StatusCode};
use axum::routing::get;

use super::{
    Challenge, ImageReference, PullOptions, encode_query, pull, resolve_location, same_authority,
};
use crate::layout::OciLayout;
use crate::oci::{MEDIA_OCI_INDEX, PlatformSpec};
use crate::testimage::{LayerSpec, TestImage, index_of};

#[test]
fn references_normalize_as_a_container_runtime_does() {
    let r = ImageReference::parse("alpine").unwrap();
    assert_eq!(r.registry, "docker.io");
    assert_eq!(r.repository, "library/alpine");
    assert_eq!(r.tag.as_deref(), Some("latest"));
    assert_eq!(r.host(), "registry-1.docker.io");
    assert_eq!(r.to_string(), "docker.io/library/alpine:latest");

    let r = ImageReference::parse("ghcr.io/org/team/app:v1.2").unwrap();
    assert_eq!(
        (r.registry.as_str(), r.repository.as_str()),
        ("ghcr.io", "org/team/app")
    );
    assert_eq!(r.reference(), "v1.2");

    let digest = format!("sha256:{}", "c".repeat(64));
    let r = ImageReference::parse(&format!("localhost:5000/app@{digest}")).unwrap();
    assert_eq!(r.registry, "localhost:5000");
    assert_eq!(r.tag, None);
    assert_eq!(r.reference(), digest);

    let r = ImageReference::parse("user/app:tag").unwrap();
    assert_eq!(r.repository, "user/app");
    for bad in [
        "UPPER/app",
        "app:bad tag",
        "app:-x",
        "app@sha256:short",
        "a//b",
    ] {
        assert!(ImageReference::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn challenges_parse_quoted_and_bare_parameters() {
    let c = Challenge::parse(
        r#"Bearer realm="https://auth.docker.io/token",service="registry.docker.io",scope="repository:library/alpine:pull,push""#,
    )
    .unwrap();
    assert_eq!(c.scheme, "Bearer");
    assert_eq!(c.params["realm"], "https://auth.docker.io/token");
    assert_eq!(c.params["service"], "registry.docker.io");
    assert_eq!(c.params["scope"], "repository:library/alpine:pull,push");
    let c = Challenge::parse("Basic realm=registry").unwrap();
    assert_eq!(c.scheme, "Basic");
    assert_eq!(c.params["realm"], "registry");
    assert!(Challenge::parse(r#"Bearer realm="unterminated"#).is_none());
}

#[test]
fn urls_resolve_and_compare_by_authority() {
    assert_eq!(
        encode_query("repository:a/b:pull"),
        "repository%3Aa%2Fb%3Apull"
    );
    assert_eq!(
        resolve_location("http://r:5000/v2/x/blobs/y", "/cdn/y"),
        "http://r:5000/cdn/y"
    );
    assert_eq!(
        resolve_location("http://r:5000/v2/x", "https://cdn.example/y?sig=1"),
        "https://cdn.example/y?sig=1"
    );
    assert!(same_authority("http://R:5000/a", "http://r:5000"));
    assert!(!same_authority("http://r:5001/a", "http://r:5000"));
    assert!(!same_authority("https://r:5000/a", "http://r:5000"));
}

/// A registry that serves one repository, asks for a bearer token, and redirects blobs to a
/// second server that refuses a registry token.
struct Mock {
    base: String,
    cdn: Option<String>,
    documents: BTreeMap<String, (Vec<u8>, String)>,
    blobs: BTreeMap<String, Vec<u8>>,
    fail_once: tokio::sync::Mutex<HashSet<String>>,
    basic_only: bool,
    token_requests: AtomicUsize,
    unauthorized: AtomicUsize,
}

fn challenge(mock: &Mock) -> Response<Body> {
    mock.unauthorized.fetch_add(1, Ordering::Relaxed);
    let value = if mock.basic_only {
        "Basic realm=\"mock\"".to_owned()
    } else {
        format!(
            "Bearer realm=\"{}/token\",service=\"mock\",scope=\"repository:test/app:pull\"",
            mock.base
        )
    };
    Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .header("www-authenticate", value)
        .body(Body::empty())
        .unwrap()
}

async fn token(
    State(mock): State<Arc<Mock>>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Response<Body> {
    mock.token_requests.fetch_add(1, Ordering::Relaxed);
    if query.get("service").map(String::as_str) != Some("mock")
        || query.get("scope").map(String::as_str) != Some("repository:test/app:pull")
    {
        return Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .body(Body::empty())
            .unwrap();
    }
    Response::new(Body::from(r#"{"token":"t0k","expires_in":300}"#))
}

async fn v2(
    State(mock): State<Arc<Mock>>,
    UrlPath(rest): UrlPath<String>,
    headers: HeaderMap,
) -> Response<Body> {
    let authorized =
        headers.get("authorization").and_then(|v| v.to_str().ok()) == Some("Bearer t0k");
    if !authorized {
        return challenge(&mock);
    }
    if let Some(reference) = rest.strip_prefix("test/app/manifests/") {
        return match mock.documents.get(reference) {
            Some((bytes, media)) => Response::builder()
                .header("content-type", media.as_str())
                .body(Body::from(bytes.clone()))
                .unwrap(),
            None => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Body::empty())
                .unwrap(),
        };
    }
    if let Some(digest) = rest.strip_prefix("test/app/blobs/") {
        if mock.fail_once.lock().await.remove(digest) {
            return Response::builder()
                .status(StatusCode::SERVICE_UNAVAILABLE)
                .body(Body::empty())
                .unwrap();
        }
        if let Some(cdn) = &mock.cdn {
            return Response::builder()
                .status(StatusCode::TEMPORARY_REDIRECT)
                .header("location", format!("{cdn}/cdn/{digest}"))
                .body(Body::empty())
                .unwrap();
        }
        return blob(&mock, digest);
    }
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .body(Body::empty())
        .unwrap()
}

fn blob(mock: &Mock, digest: &str) -> Response<Body> {
    match mock.blobs.get(digest) {
        Some(bytes) => Response::new(Body::from(bytes.clone())),
        None => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::empty())
            .unwrap(),
    }
}

async fn cdn(
    State(mock): State<Arc<Mock>>,
    UrlPath(digest): UrlPath<String>,
    headers: HeaderMap,
) -> Response<Body> {
    if headers.contains_key("authorization") {
        return Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .body(Body::from("a registry token sent to the CDN"))
            .unwrap();
    }
    blob(&mock, &digest)
}

struct Setup {
    documents: BTreeMap<String, (Vec<u8>, String)>,
    blobs: BTreeMap<String, Vec<u8>>,
    fail_once: HashSet<String>,
    redirect: bool,
    basic_only: bool,
}

async fn serve(setup: Setup) -> (String, Arc<Mock>) {
    let registry = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let cdn_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", registry.local_addr().unwrap());
    let cdn_base = format!("http://{}", cdn_listener.local_addr().unwrap());
    let mock = Arc::new(Mock {
        base: base.clone(),
        cdn: setup.redirect.then_some(cdn_base),
        documents: setup.documents,
        blobs: setup.blobs,
        fail_once: tokio::sync::Mutex::new(setup.fail_once),
        basic_only: setup.basic_only,
        token_requests: AtomicUsize::new(0),
        unauthorized: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/token", get(token))
        .route("/v2/{*rest}", get(v2))
        .with_state(mock.clone());
    tokio::spawn(async move { axum::serve(registry, app).await.unwrap() });
    let cdn_app = Router::new()
        .route("/cdn/{digest}", get(cdn))
        .with_state(mock.clone());
    tokio::spawn(async move { axum::serve(cdn_listener, cdn_app).await.unwrap() });
    let host = base.trim_start_matches("http://").to_owned();
    (host, mock)
}

fn images() -> (TestImage, TestImage) {
    let amd = TestImage::build(
        &[
            LayerSpec::new(true)
                .dir("etc/")
                .file("etc/os-release", b"ID=mock\n"),
            LayerSpec::new(false).file("srv/app", b"app"),
        ],
        "amd64",
        &["/srv/app"],
    );
    let arm = TestImage::build(
        &[LayerSpec::new(false).file("arm", b"arm")],
        "arm64",
        &["sh"],
    );
    (amd, arm)
}

fn setup_for(images: &[&TestImage], tag_index: bool) -> Setup {
    let mut documents = BTreeMap::new();
    let mut blobs = BTreeMap::new();
    for image in images {
        for (digest, bytes) in &image.blobs {
            blobs.insert(digest.clone(), bytes.clone());
        }
        let manifest = image.blobs[&image.manifest.digest].clone();
        documents.insert(
            image.manifest.digest.clone(),
            (manifest.clone(), image.manifest.media_type.clone()),
        );
        if !tag_index {
            documents.insert(
                "1.0".to_owned(),
                (manifest, image.manifest.media_type.clone()),
            );
        }
    }
    if tag_index {
        let (bytes, descriptor) = index_of(images);
        documents.insert(
            descriptor.digest.clone(),
            (bytes.clone(), MEDIA_OCI_INDEX.to_owned()),
        );
        documents.insert("1.0".to_owned(), (bytes, MEDIA_OCI_INDEX.to_owned()));
    }
    Setup {
        documents,
        blobs,
        fail_once: HashSet::new(),
        redirect: true,
        basic_only: false,
    }
}

fn options() -> PullOptions {
    PullOptions {
        platform: PlatformSpec::parse("linux/amd64").unwrap(),
        plain_http: true,
        timeout: Duration::from_secs(10),
    }
}

fn leftovers(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_resolves_an_index_through_a_token_and_a_redirect() {
    let (amd, arm) = images();
    let mut setup = setup_for(&[&amd, &arm], true);
    // The first layer answers 503 once; the pull tries it again.
    setup.fail_once.insert(amd.layers[0].digest.clone());
    let (host, mock) = serve(setup).await;
    let dir = tempfile::tempdir().unwrap();
    let layout_dir = dir.path().join("layout");
    let reference = ImageReference::parse(&format!("{host}/test/app:1.0")).unwrap();
    let report = pull(&reference, &layout_dir, &options()).await.unwrap();
    assert_eq!(report.manifest_digest, amd.manifest.digest);
    assert_eq!(report.platform, "linux/amd64");
    assert_eq!(report.layers, 2);
    assert!(mock.token_requests.load(Ordering::Relaxed) >= 1);

    let layout = OciLayout::open(&layout_dir).unwrap();
    let image = layout
        .resolve(Some("1.0"), &PlatformSpec::parse("linux/amd64").unwrap())
        .unwrap();
    assert_eq!(image.manifest_digest.to_string(), amd.manifest.digest);
    for layer in &amd.layers {
        let digest = layer.digest().unwrap();
        assert!(layout.has_blob(&digest, layer.size));
    }
    // The other platform's layers were not fetched.
    assert!(!layout.has_blob(&arm.layers[0].digest().unwrap(), arm.layers[0].size));
    assert_eq!(leftovers(dir.path()), ["layout"], "no staging is left");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_of_a_manifest_by_tag_or_digest() {
    let (amd, _) = images();
    let setup = setup_for(&[&amd], false);
    let (host, _mock) = serve(setup).await;
    let dir = tempfile::tempdir().unwrap();
    let by_tag = ImageReference::parse(&format!("{host}/test/app:1.0")).unwrap();
    pull(&by_tag, &dir.path().join("a"), &options())
        .await
        .unwrap();
    let by_digest =
        ImageReference::parse(&format!("{host}/test/app@{}", amd.manifest.digest)).unwrap();
    let report = pull(&by_digest, &dir.path().join("b"), &options())
        .await
        .unwrap();
    assert_eq!(report.manifest_digest, amd.manifest.digest);
    // A layout pulled by digest holds the image with no tag; it is the layout's only one.
    let layout = OciLayout::open(&dir.path().join("b")).unwrap();
    let image = layout
        .resolve(None, &PlatformSpec::parse("linux/amd64").unwrap())
        .unwrap();
    assert_eq!(image.manifest_digest.to_string(), amd.manifest.digest);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manifest_that_is_not_its_digest_is_refused() {
    let (amd, _) = images();
    let mut setup = setup_for(&[&amd], false);
    let entry = setup.documents.get_mut(&amd.manifest.digest).unwrap();
    entry.0.push(b' ');
    let (host, _mock) = serve(setup).await;
    let dir = tempfile::tempdir().unwrap();
    let reference =
        ImageReference::parse(&format!("{host}/test/app@{}", amd.manifest.digest)).unwrap();
    let error = pull(&reference, &dir.path().join("layout"), &options())
        .await
        .unwrap_err();
    assert!(error.to_string().contains(&amd.manifest.digest), "{error}");
    assert!(leftovers(dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blob_that_is_not_its_digest_is_refused_and_nothing_is_left() {
    let (amd, _) = images();
    let mut setup = setup_for(&[&amd], false);
    let layer = setup.blobs.get_mut(&amd.layers[1].digest).unwrap();
    let last = layer.len() - 1;
    layer[last] ^= 0xff;
    let (host, _mock) = serve(setup).await;
    let dir = tempfile::tempdir().unwrap();
    let reference = ImageReference::parse(&format!("{host}/test/app:1.0")).unwrap();
    let error = pull(&reference, &dir.path().join("layout"), &options())
        .await
        .unwrap_err();
    assert!(error.to_string().contains(&amd.layers[1].digest), "{error}");
    assert!(leftovers(dir.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_registry_that_wants_credentials_is_refused() {
    let (amd, _) = images();
    let mut setup = setup_for(&[&amd], false);
    setup.basic_only = true;
    let (host, _mock) = serve(setup).await;
    let dir = tempfile::tempdir().unwrap();
    let reference = ImageReference::parse(&format!("{host}/test/app:1.0")).unwrap();
    let error = pull(&reference, &dir.path().join("layout"), &options())
        .await
        .unwrap_err();
    assert!(error.to_string().contains("anonymous"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_image_or_an_existing_layout_is_refused() {
    let (amd, _) = images();
    let setup = setup_for(&[&amd], false);
    let (host, _mock) = serve(setup).await;
    let dir = tempfile::tempdir().unwrap();
    let missing = ImageReference::parse(&format!("{host}/test/app:2.0")).unwrap();
    let error = pull(&missing, &dir.path().join("layout"), &options())
        .await
        .unwrap_err();
    assert!(error.to_string().contains("404"), "{error}");
    let existing = dir.path().join("exists");
    std::fs::create_dir(&existing).unwrap();
    let reference = ImageReference::parse(&format!("{host}/test/app:1.0")).unwrap();
    assert!(pull(&reference, &existing, &options()).await.is_err());
    assert_eq!(std::fs::read_dir(&existing).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_platform_the_index_lacks_is_refused() {
    let (amd, arm) = images();
    let setup = setup_for(&[&amd, &arm], true);
    let (host, _mock) = serve(setup).await;
    let dir = tempfile::tempdir().unwrap();
    let reference = ImageReference::parse(&format!("{host}/test/app:1.0")).unwrap();
    let mut opts = options();
    opts.platform = PlatformSpec::parse("linux/riscv64").unwrap();
    let error = pull(&reference, &dir.path().join("layout"), &opts)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("linux/riscv64"), "{error}");
}
