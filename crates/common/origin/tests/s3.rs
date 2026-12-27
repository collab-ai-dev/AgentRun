#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The S3 backend against a fake S3-compatible store that checks every signature: stores, reads,
//! multipart uploads and their resume, conditional creates and deletes, listings, retries of
//! transient failures and refused credentials.

mod support;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::ObjectDigest;
use agentrun_origin::sigv4::{self, AmzDate, Scope, SigningInput};
use agentrun_origin::{
    Addressing, ClientSettings, CompleteOutcome, ConditionalCreate, Credentials, CredentialsConfig,
    CredentialsProvider, DeleteOutcome, Fault, ListFrom, NoPermits, ObjectName, Origin,
    OriginClient, PhysicalCopy, PutOutcome, ReadBounds, S3Config, S3Origin, Upload, UploadOutcome,
    WriteCondition, WriteOutcome,
};
use bytes::Bytes;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use support::{BodyPlan, Request, Response, Server};

const AK: &str = "AKIDTEST";
const SK: &str = "secret/key+test";
const MIB: usize = 1 << 20;

type Intercept = Box<dyn FnMut(&Request) -> Option<Response> + Send>;

#[derive(Default)]
struct Store {
    objects: BTreeMap<String, Vec<u8>>,
    uploads: BTreeMap<String, (String, BTreeMap<u32, Vec<u8>>)>,
    next_upload: u32,
    intercept: Option<Intercept>,
    conditional: bool,
    bad_signatures: usize,
    /// The next completion lands, then answers 404 as a retry of a landed completion sees.
    lose_completion_reply: bool,
}

fn etag(bytes: &[u8]) -> String {
    format!("\"{}\"", &hex::encode(Sha256::digest(bytes))[..16])
}

fn verify(request: &Request) -> bool {
    let Some(auth) = request.header("authorization") else {
        return false;
    };
    let Some(rest) = auth.strip_prefix("AWS4-HMAC-SHA256 ") else {
        return false;
    };
    let mut credential = "";
    let mut signed = "";
    let mut signature = "";
    for part in rest.split(", ") {
        if let Some(v) = part.strip_prefix("Credential=") {
            credential = v;
        } else if let Some(v) = part.strip_prefix("SignedHeaders=") {
            signed = v;
        } else if let Some(v) = part.strip_prefix("Signature=") {
            signature = v;
        }
    }
    let scope: Vec<&str> = credential.split('/').collect();
    if scope.len() != 5 || scope[0] != AK || scope[3] != "s3" || scope[4] != "aws4_request" {
        return false;
    }
    let payload = request.header("x-amz-content-sha256").unwrap_or("");
    if payload != sigv4::UNSIGNED_PAYLOAD && payload != hex::encode(Sha256::digest(&request.body)) {
        return false;
    }
    let names: Vec<&str> = signed.split(';').collect();
    if names.contains(&"range") || !names.contains(&"host") {
        return false;
    }
    let headers: Vec<(&str, &str)> = names
        .iter()
        .map(|n| (*n, request.header(n).unwrap_or("")))
        .collect();
    let Some(date) = request.header("x-amz-date").and_then(AmzDate::parse) else {
        return false;
    };
    let input = SigningInput {
        method: &request.method,
        path: request.path(),
        query: request.query(),
        headers: &headers,
        payload_hash: payload,
    };
    let expected = sigv4::sign(
        &input,
        &Credentials::new(AK, SK, None, None),
        &date,
        Scope {
            region: scope[2],
            service: "s3",
        },
    );
    expected.signature == signature
}

fn error(status: u16, code: &str) -> Response {
    Response::new(status).body(format!("<Error><Code>{code}</Code></Error>"))
}

/// The refusal of a write whose condition does not hold.
fn refused(store: &Store, request: &Request, key: &str) -> Option<Response> {
    let held = store.objects.get(key);
    if !store.conditional {
        return None;
    }
    if request.header("if-none-match") == Some("*") && held.is_some() {
        return Some(error(412, "PreconditionFailed"));
    }
    match (request.header("if-match"), held) {
        (Some(_), None) => Some(error(404, "NoSuchKey")),
        (Some(tag), Some(body)) if tag != etag(body) => Some(error(412, "PreconditionFailed")),
        _ => None,
    }
}

fn handle(store: &Mutex<Store>, request: &Request) -> Response {
    let mut store = store.lock();
    if let Some(intercept) = store.intercept.as_mut()
        && let Some(response) = intercept(request)
    {
        return response;
    }
    if !verify(request) {
        store.bad_signatures += 1;
        return error(403, "SignatureDoesNotMatch");
    }
    let path = support::percent_decode(request.path());
    let Some(rest) = path.strip_prefix("/bkt") else {
        return error(404, "NoSuchBucket");
    };
    if rest.is_empty() || rest == "/" {
        // ListObjectsV2.
        let prefix = request.query_value("prefix").unwrap_or_default();
        let started = request.query_value("start-after");
        let after = request.query_value("continuation-token").or(started);
        let max: usize = request
            .query_value("max-keys")
            .and_then(|m| m.parse().ok())
            .unwrap_or(1000)
            .min(2);
        let keys: Vec<(&String, &Vec<u8>)> = store
            .objects
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .filter(|(k, _)| after.as_ref().is_none_or(|a| k.as_str() > a.as_str()))
            .collect();
        let page = &keys[..keys.len().min(max)];
        let mut xml = String::from("<ListBucketResult>");
        for (key, body) in page {
            xml.push_str(&format!(
                "<Contents><Key>{key}</Key><LastModified>2026-11-30T10:00:00.000Z</LastModified><ETag>{}</ETag><Size>{}</Size></Contents>",
                agentrun_origin::xml::escape(&etag(body)),
                body.len()
            ));
        }
        let truncated = keys.len() > page.len();
        xml.push_str(&format!("<IsTruncated>{truncated}</IsTruncated>"));
        if truncated {
            xml.push_str(&format!(
                "<NextContinuationToken>{}</NextContinuationToken>",
                page.last().unwrap().0
            ));
        }
        xml.push_str("</ListBucketResult>");
        return Response::new(200).body(xml);
    }
    let key = rest.trim_start_matches('/').to_owned();
    let upload = request.query_value("uploadId");
    match (request.method.as_str(), upload) {
        ("POST", None) if request.has_query("uploads") => {
            store.next_upload += 1;
            let id = format!("up+{}/x", store.next_upload);
            store.uploads.insert(id.clone(), (key, BTreeMap::new()));
            Response::new(200).body(format!(
                "<InitiateMultipartUploadResult><UploadId>{}</UploadId></InitiateMultipartUploadResult>",
                agentrun_origin::xml::escape(&id)
            ))
        }
        ("PUT", Some(id)) => {
            let number: u32 = request.query_value("partNumber").unwrap().parse().unwrap();
            let Some((owner, parts)) = store.uploads.get_mut(&id) else {
                return error(404, "NoSuchUpload");
            };
            assert_eq!(*owner, key);
            parts.insert(number, request.body.clone());
            Response::new(200).header("etag", etag(&request.body))
        }
        ("GET", Some(id)) => {
            let Some((_, parts)) = store.uploads.get(&id) else {
                return error(404, "NoSuchUpload");
            };
            let marker: u32 = request
                .query_value("part-number-marker")
                .and_then(|m| m.parse().ok())
                .unwrap_or(0);
            let listed: Vec<_> = parts.iter().filter(|(n, _)| **n > marker).take(2).collect();
            let truncated = parts.iter().filter(|(n, _)| **n > marker).count() > listed.len();
            let mut xml = String::from("<ListPartsResult>");
            for (number, body) in &listed {
                xml.push_str(&format!(
                    "<Part><PartNumber>{number}</PartNumber><ETag>{}</ETag><Size>{}</Size></Part>",
                    agentrun_origin::xml::escape(&etag(body)),
                    body.len()
                ));
            }
            xml.push_str(&format!("<IsTruncated>{truncated}</IsTruncated>"));
            if let Some((last, _)) = listed.last() {
                xml.push_str(&format!(
                    "<NextPartNumberMarker>{last}</NextPartNumberMarker>"
                ));
            }
            xml.push_str("</ListPartsResult>");
            Response::new(200).body(xml)
        }
        ("POST", Some(id)) => {
            let Some((_, parts)) = store.uploads.get(&id).cloned() else {
                return error(404, "NoSuchUpload");
            };
            if let Some(refusal) = refused(&store, request, &key) {
                return refusal;
            }
            let text = String::from_utf8(request.body.clone()).unwrap();
            let mut whole = Vec::new();
            for part in agentrun_origin::xml::elements(&text, "Part") {
                let number: u32 = agentrun_origin::xml::text(part, "PartNumber")
                    .unwrap()
                    .parse()
                    .unwrap();
                let tag = agentrun_origin::xml::text(part, "ETag").unwrap();
                let Some(body) = parts.get(&number) else {
                    return error(400, "InvalidPart");
                };
                if etag(body) != tag {
                    return error(400, "InvalidPart");
                }
                whole.extend_from_slice(body);
            }
            store.uploads.remove(&id);
            let tag = etag(&whole);
            store.objects.insert(key, whole);
            if std::mem::take(&mut store.lose_completion_reply) {
                return error(404, "NoSuchUpload");
            }
            Response::new(200).body(format!(
                "<CompleteMultipartUploadResult><ETag>{tag}</ETag></CompleteMultipartUploadResult>"
            ))
        }
        ("DELETE", Some(id)) => {
            if store.uploads.remove(&id).is_none() {
                return error(404, "NoSuchUpload");
            }
            Response::new(204)
        }
        ("PUT", None) => {
            if let Some(refusal) = refused(&store, request, &key) {
                return refusal;
            }
            store.objects.insert(key, request.body.clone());
            Response::new(200).header("etag", etag(&request.body))
        }
        ("HEAD", None) => match store.objects.get(&key) {
            Some(body) => Response::new(200)
                .header("content-length", body.len().to_string())
                .header("etag", etag(body))
                .header("last-modified", "Mon, 30 Nov 2026 10:00:00 GMT"),
            None => Response::new(404),
        },
        ("GET", None) => {
            let Some(body) = store.objects.get(&key) else {
                return error(404, "NoSuchKey");
            };
            if request
                .header("if-match")
                .is_some_and(|tag| tag != etag(body))
            {
                return error(412, "PreconditionFailed");
            }
            let range = request
                .header("range")
                .unwrap()
                .trim_start_matches("bytes=");
            let (a, b) = range.split_once('-').unwrap();
            let (a, b): (usize, usize) = (a.parse().unwrap(), b.parse().unwrap());
            if b >= body.len() {
                return error(416, "InvalidRange");
            }
            Response::new(206)
                .header("content-range", format!("bytes {a}-{b}/{}", body.len()))
                .body(body[a..=b].to_vec())
        }
        ("DELETE", None) => {
            let Some(body) = store.objects.get(&key) else {
                return Response::new(204);
            };
            if let Some(tag) = request.header("if-match")
                && tag != etag(body)
            {
                return error(412, "PreconditionFailed");
            }
            store.objects.remove(&key);
            Response::new(204)
        }
        _ => error(405, "MethodNotAllowed"),
    }
}

struct Fake {
    server: Server,
    store: Arc<Mutex<Store>>,
}

async fn fake() -> Fake {
    let store = Arc::new(Mutex::new(Store::default()));
    let shared = Arc::clone(&store);
    let server = Server::start(move |r| handle(&shared, r)).await;
    Fake { server, store }
}

fn config(fake: &Fake, prefix: &str) -> S3Config {
    S3Config {
        id: "cell".to_owned(),
        endpoint: format!("http://{}", fake.server.addr),
        region: "us-test-1".to_owned(),
        bucket: "bkt".to_owned(),
        prefix: prefix.to_owned(),
        addressing: Addressing::Path,
        credentials: CredentialsConfig::Static {
            access_key_id: AK.to_owned(),
            secret_access_key: SK.to_owned(),
        },
        conditional_create: None,
        part_bytes: 0,
        max_concurrent_parts: 0,
        request_timeout_secs: 5,
    }
}

fn open(config: &S3Config) -> Origin {
    Origin::S3(
        S3Origin::new(
            config,
            OriginClient::plain(ClientSettings::default()).unwrap(),
        )
        .unwrap(),
    )
}

const BOUNDS: ReadBounds = ReadBounds {
    timeout: Duration::from_secs(5),
    deadline: None,
};

fn pattern(len: usize, seed: u8) -> Bytes {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(13).wrapping_add(seed))
        .collect::<Vec<_>>()
        .into()
}

fn copy_of(bytes: &[u8]) -> PhysicalCopy {
    PhysicalCopy::mint(ObjectName::Content(ObjectDigest::of_bytes(bytes)))
}

#[tokio::test]
async fn an_object_is_stored_stat_read_listed_and_deleted() {
    let fake = fake().await;
    let origin = open(&config(&fake, "pre/"));
    let body = pattern(5000, 1);
    let copy = copy_of(&body);
    let key = copy.key();
    assert_eq!(origin.head(&key).await.unwrap(), None);
    assert_eq!(
        origin.put(&key, body.clone()).await.unwrap(),
        PutOutcome::Stored
    );
    // The store holds it under the prefix, the colon decoded back.
    assert!(
        fake.store
            .lock()
            .objects
            .contains_key(&format!("pre/{key}"))
    );
    let meta = origin.head(&key).await.unwrap().unwrap();
    assert_eq!(meta.size, 5000);
    assert!(meta.etag.is_some() && meta.last_modified.is_some());
    let mut range = origin.read_range(&key, 100, 900, BOUNDS).await.unwrap();
    assert_eq!(range.collect().await.unwrap(), body.slice(100..1000));
    let listed = origin.list("objects/", None).await.unwrap();
    assert_eq!(listed.objects.len(), 1);
    assert_eq!(listed.objects[0].key, key);
    assert_eq!(listed.objects[0].size, 5000);
    assert!(listed.objects[0].last_modified.is_some());
    assert_eq!(
        origin.delete(&key, None).await.unwrap(),
        DeleteOutcome::Deleted
    );
    assert_eq!(origin.head(&key).await.unwrap(), None);
    assert_eq!(fake.store.lock().bad_signatures, 0);
}

#[tokio::test]
async fn a_listing_follows_its_continuation_tokens() {
    let fake = fake().await;
    let origin = open(&config(&fake, ""));
    let mut keys = Vec::new();
    for i in 0..5u8 {
        let copy = copy_of(&[i]);
        origin.put(&copy.key(), Bytes::from(vec![i])).await.unwrap();
        keys.push(copy.key());
    }
    keys.sort();
    let mut seen = Vec::new();
    let mut token = None;
    loop {
        let page = origin.list("objects/", token.as_deref()).await.unwrap();
        assert!(page.objects.len() <= 2);
        seen.extend(page.objects.into_iter().map(|o| o.key));
        match page.next {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    assert_eq!(seen, keys);
    let from = Some(ListFrom::After(&keys[2]));
    let rest = origin.list_from("objects/", from).await.unwrap();
    let rest: Vec<_> = rest.objects.into_iter().map(|o| o.key).collect();
    assert_eq!(rest, keys[3..]);
}

#[tokio::test]
async fn transient_failures_are_retried_up_to_four_attempts() {
    let fake = fake().await;
    let origin = open(&config(&fake, ""));
    let copy = copy_of(b"x");
    let mut failures = 2;
    fake.store.lock().intercept = Some(Box::new(move |_| {
        if failures > 0 {
            failures -= 1;
            return Some(error(503, "SlowDown"));
        }
        None
    }));
    assert_eq!(
        origin
            .put(&copy.key(), Bytes::from_static(b"x"))
            .await
            .unwrap(),
        PutOutcome::Stored
    );
    assert_eq!(fake.server.count(), 3);
    fake.store.lock().intercept = Some(Box::new(|_| Some(error(500, "InternalError"))));
    let started = std::time::Instant::now();
    let error = origin.head(&copy.key()).await.unwrap_err();
    assert_eq!(error.fault(), Fault::NotNow);
    assert_eq!(fake.server.count(), 3 + 4);
    // 100 + 200 + 400 ms between the four attempts.
    assert!(started.elapsed() >= Duration::from_millis(700));
}

#[tokio::test]
async fn a_not_here_answer_is_never_retried() {
    let fake = fake().await;
    let origin = open(&config(&fake, ""));
    fake.store.lock().intercept = Some(Box::new(|_| Some(error(400, "BadRequest"))));
    let error = origin
        .put("objects/x", Bytes::from_static(b"x"))
        .await
        .unwrap_err();
    assert_eq!(error.fault(), Fault::NotHere);
    assert_eq!(error.status(), Some(400));
    assert_eq!(fake.server.count(), 1);
}

#[tokio::test]
async fn a_refused_credential_is_retried_once_without_an_attempt() {
    let fake = fake().await;
    let origin = open(&config(&fake, ""));
    let mut refusals = 1;
    fake.store.lock().intercept = Some(Box::new(move |_| {
        if refusals > 0 {
            refusals -= 1;
            return Some(error(403, "ExpiredToken"));
        }
        None
    }));
    origin
        .put("objects/a", Bytes::from_static(b"a"))
        .await
        .unwrap();
    assert_eq!(fake.server.count(), 2);
    // Refused every time: one retry, then the refusal answers.
    fake.store.lock().intercept = Some(Box::new(|_| Some(error(401, "InvalidAccessKeyId"))));
    let error = origin
        .put("objects/b", Bytes::from_static(b"b"))
        .await
        .unwrap_err();
    assert_eq!(error.fault(), Fault::CredentialRefused);
    assert_eq!(fake.server.count(), 4);
}

#[tokio::test]
async fn a_wrong_secret_is_refused_by_the_store() {
    let fake = fake().await;
    let config = config(&fake, "");
    let provider = CredentialsProvider::fixed(Credentials::new(AK, "not the secret", None, None));
    let origin = Origin::S3(
        S3Origin::with_credentials(
            &config,
            OriginClient::plain(ClientSettings::default()).unwrap(),
            provider,
        )
        .unwrap(),
    );
    let error = origin.head("objects/x").await.unwrap_err();
    assert_eq!(error.fault(), Fault::CredentialRefused);
    assert_eq!(fake.store.lock().bad_signatures, 2);
}

#[tokio::test]
async fn a_pending_credential_sends_nothing() {
    let fake = fake().await;
    let config = config(&fake, "");
    let expired = Credentials::new(
        AK,
        SK,
        None,
        Some(std::time::SystemTime::now() - Duration::from_secs(1)),
    );
    let origin = Origin::S3(
        S3Origin::with_credentials(
            &config,
            OriginClient::plain(ClientSettings::default()).unwrap(),
            CredentialsProvider::fixed(expired),
        )
        .unwrap(),
    );
    let error = origin.head("objects/x").await.unwrap_err();
    assert_eq!(error.fault(), Fault::NotReady);
    assert!(error.to_string().contains("credentials pending"));
    let read = origin
        .read_range("objects/x", 0, 1, BOUNDS)
        .await
        .unwrap_err();
    assert_eq!(read.fault(), Fault::NotReady);
    assert_eq!(fake.server.count(), 0);
}

#[tokio::test]
async fn a_conditional_create_answers_already_present() {
    let fake = fake().await;
    fake.store.lock().conditional = true;
    let mut config = config(&fake, "");
    config.conditional_create = Some(ConditionalCreate {
        header: "If-None-Match".to_owned(),
        value: "*".to_owned(),
        on_multipart: true,
    });
    let origin = open(&config);
    assert_eq!(
        origin
            .put("objects/k", Bytes::from_static(b"1"))
            .await
            .unwrap(),
        PutOutcome::Stored
    );
    assert_eq!(
        origin
            .put("objects/k", Bytes::from_static(b"2"))
            .await
            .unwrap(),
        PutOutcome::AlreadyPresent
    );
    assert_eq!(fake.store.lock().objects["objects/k"], b"1");
    // A completion onto a stored key is refused the same way.
    let upload = origin.create_upload("objects/k").await.unwrap();
    let tag = origin
        .upload_part("objects/k", &upload, 1, Bytes::from_static(b"3"))
        .await
        .unwrap();
    assert_eq!(
        origin
            .complete_upload("objects/k", &upload, &[(1, tag)])
            .await
            .unwrap(),
        CompleteOutcome::AlreadyPresent
    );
}

#[tokio::test]
async fn a_write_lands_only_where_its_condition_holds() {
    let fake = fake().await;
    fake.store.lock().conditional = true;
    let Origin::S3(origin) = open(&config(&fake, "")) else {
        panic!("not an S3 origin");
    };
    let stored = |outcome: WriteOutcome| match outcome {
        WriteOutcome::Stored { etag: Some(tag) } => tag,
        other => panic!("{other:?}"),
    };
    let put = |body: &'static [u8], condition: WriteCondition<'static>| {
        let origin = origin.clone();
        async move {
            let body = Bytes::from_static(body);
            origin.put_if("k", body, condition).await.unwrap()
        }
    };
    // Over an object that is gone, and as a new one where another is.
    let missing = WriteCondition::Matches("\"none\"");
    assert_eq!(put(b"zero", missing).await, WriteOutcome::Refused);
    let first = stored(put(b"one", WriteCondition::Absent).await);
    assert_eq!(first, etag(b"one"));
    assert_eq!(
        put(b"two", WriteCondition::Absent).await,
        WriteOutcome::Refused
    );
    let second = stored(
        origin
            .put_if(
                "k",
                Bytes::from_static(b"two"),
                WriteCondition::Matches(&first),
            )
            .await
            .unwrap(),
    );
    // Whoever read the first version writes nothing over the second.
    let stale = WriteCondition::Matches(&first);
    let late = origin.put_if("k", Bytes::from_static(b"late"), stale);
    assert_eq!(late.await.unwrap(), WriteOutcome::Refused);
    // The completion of a multipart upload takes the same conditions.
    let upload = origin.create_upload("k").await.unwrap();
    let tag = origin
        .upload_part("k", &upload, 1, Bytes::from_static(b"three"))
        .await
        .unwrap();
    let parts = [(1, tag)];
    let complete = |condition| origin.complete_upload_if("k", &upload, &parts, condition);
    assert_eq!(complete(stale).await.unwrap(), WriteOutcome::Refused);
    let third = stored(complete(WriteCondition::Matches(&second)).await.unwrap());
    assert_eq!(
        complete(WriteCondition::Matches(&third)).await.unwrap(),
        WriteOutcome::Vanished
    );
    // A read of one version never answers another's bytes.
    let bounds = ReadBounds {
        timeout: Duration::from_secs(5),
        deadline: None,
    };
    let read = |tag| origin.read_range_if("k", 0, 5, bounds, Some(tag));
    let whole = read(&third).await.unwrap().collect().await.unwrap();
    assert_eq!(whole, b"three"[..]);
    let error = read(&second).await.unwrap_err();
    assert_eq!(error.http_status(), Some(412));
}

#[tokio::test]
async fn a_conditional_delete_with_a_stale_tag_deletes_nothing() {
    let fake = fake().await;
    let origin = open(&config(&fake, ""));
    origin
        .put("objects/k", Bytes::from_static(b"v"))
        .await
        .unwrap();
    assert_eq!(
        origin.delete("objects/k", Some("\"stale\"")).await.unwrap(),
        DeleteOutcome::NotDeleted
    );
    let tag = origin
        .head("objects/k")
        .await
        .unwrap()
        .unwrap()
        .etag
        .unwrap();
    assert_eq!(
        origin.delete("objects/k", Some(&tag)).await.unwrap(),
        DeleteOutcome::Deleted
    );
    // The fake answers 204 for an absent key, as S3 does.
    assert_eq!(
        origin.delete("objects/k", None).await.unwrap(),
        DeleteOutcome::Deleted
    );
}

#[tokio::test]
async fn a_multipart_upload_with_odd_upload_ids_and_paged_parts() {
    let fake = fake().await;
    let mut config = config(&fake, "p/");
    config.part_bytes = 5 * MIB as u64;
    let origin = open(&config);
    let body = pattern(11 * MIB + 7, 3);
    let copy = copy_of(&body);
    let report = Upload {
        origin: &origin,
        copy,
        size: body.len() as u64,
        resume: None,
    }
    .send(Arc::new(body.clone()), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    assert_eq!(report.sent_parts, 3);
    assert_eq!(
        fake.store.lock().objects[&format!("p/{}", copy.key())],
        body.to_vec()
    );
    assert_eq!(fake.store.lock().bad_signatures, 0);
}

#[tokio::test]
async fn a_resumed_upload_sends_only_the_missing_parts() {
    let fake = fake().await;
    let mut config = config(&fake, "");
    config.part_bytes = 5 * MIB as u64;
    let origin = open(&config);
    let body = pattern(16 * MIB, 4);
    let copy = copy_of(&body);
    let key = copy.key();
    // The first attempt stops on part 3: the store breaks every send of it.
    fake.store.lock().intercept = Some(Box::new(|r| {
        (r.query_value("partNumber").as_deref() == Some("3")).then(|| error(503, "SlowDown"))
    }));
    let error = Upload {
        origin: &origin,
        copy,
        size: body.len() as u64,
        resume: None,
    }
    .send(Arc::new(body.clone()), Arc::new(NoPermits))
    .await
    .unwrap_err();
    let upload = error.resumable_upload().unwrap().to_owned();
    assert_eq!(error.fault(), Fault::NotNow);
    fake.store.lock().intercept = None;
    let before = fake.server.log.lock().len();
    let report = Upload {
        origin: &origin,
        copy,
        size: body.len() as u64,
        resume: Some(upload.clone()),
    }
    .send(Arc::new(body.clone()), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    assert_eq!(report.upload_id.as_deref(), Some(upload.as_str()));
    let sent: Vec<String> = fake.server.log.lock()[before..]
        .iter()
        .filter(|r| r.method == "PUT")
        .filter_map(|r| r.query_value("partNumber"))
        .collect();
    assert_eq!(report.reused_parts as usize + sent.len(), 4);
    assert!(sent.contains(&"3".to_owned()));
    assert!(!sent.contains(&"1".to_owned()));
    assert_eq!(fake.store.lock().objects[&key], body.to_vec());
}

#[tokio::test]
async fn a_completion_that_answers_an_error_inside_a_200_is_retried() {
    let fake = fake().await;
    let mut config = config(&fake, "");
    config.part_bytes = 5 * MIB as u64;
    let origin = open(&config);
    let body = pattern(6 * MIB, 5);
    let copy = copy_of(&body);
    let mut broken = 1;
    fake.store.lock().intercept = Some(Box::new(move |r| {
        if r.method == "POST" && r.query_value("uploadId").is_some() && broken > 0 {
            broken -= 1;
            return Some(Response::new(200).body("<Error><Code>InternalError</Code></Error>"));
        }
        None
    }));
    let report = Upload {
        origin: &origin,
        copy,
        size: body.len() as u64,
        resume: None,
    }
    .send(Arc::new(body.clone()), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    assert_eq!(fake.store.lock().objects[&copy.key()], body.to_vec());
}

#[tokio::test]
async fn a_lost_completion_reply_finds_the_object_stored() {
    let fake = fake().await;
    let mut config = config(&fake, "");
    config.part_bytes = 5 * MIB as u64;
    let origin = open(&config);
    let body = pattern(6 * MIB, 6);
    let copy = copy_of(&body);
    let key = copy.key();
    // The completion lands but its answer is a 404 (as a retry of a landed completion sees).
    fake.store.lock().lose_completion_reply = true;
    let report = Upload {
        origin: &origin,
        copy,
        size: body.len() as u64,
        resume: None,
    }
    .send(Arc::new(body.clone()), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    // Completing the vanished upload again answers through a stat.
    let upload = report.upload_id.unwrap();
    assert_eq!(
        origin.complete_upload(&key, &upload, &[]).await.unwrap(),
        CompleteOutcome::Vanished
    );
}

#[tokio::test]
async fn a_stalled_ranged_read_is_given_up() {
    let fake = fake().await;
    let origin = open(&config(&fake, ""));
    fake.store.lock().intercept = Some(Box::new(|r| {
        (r.method == "GET").then(|| {
            Response::new(206)
                .header("content-range", "bytes 0-999/1000")
                .body(vec![7u8; 1000])
                .plan(BodyPlan::StallAfter { sent: 10 })
        })
    }));
    let started = std::time::Instant::now();
    let mut range = origin
        .read_range(
            "objects/k",
            0,
            1000,
            ReadBounds {
                timeout: Duration::from_secs(2),
                deadline: None,
            },
        )
        .await
        .unwrap();
    let error = range.collect().await.unwrap_err();
    assert!(agentrun_origin::is_stall(&error), "{error:?}");
    assert!(started.elapsed() < Duration::from_millis(1900));
}
