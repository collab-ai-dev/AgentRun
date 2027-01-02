#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The S3 backend against a fake S3-compatible store that checks every signature: stores, reads,
//! multipart uploads and their resume, conditional creates and deletes, listings, retries of
//! transient failures and refused credentials.

#[path = "support/contract.rs"]
mod contract;
mod support;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::ObjectDigest;
use agentrun_origin::sigv4::{self, AmzDate, Scope, SigningInput};
use agentrun_origin::{
    Addressing, ClientSettings, CompleteOutcome, ConditionalCreate, CopyOutcome, CopySource,
    CredentialSource, Credentials, CredentialsConfig, CredentialsProvider, DeleteOutcome, Fault,
    ListFrom, Metadata, NoPermits, ObjectName, Origin, OriginClient, PhysicalCopy, PutOutcome,
    ReadBounds, S3Config, S3Origin, Upload, UploadOutcome, WriteCondition, WriteOutcome,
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
    /// The headers that an answer has of the objects that were stored with some.
    metadata: BTreeMap<String, Metadata>,
    /// The metadata of each open upload.
    opened_with: BTreeMap<String, Metadata>,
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
    let mut amz = request.headers.keys().filter(|n| n.starts_with("x-amz-"));
    if amz.any(|name| !names.contains(&name.as_str())) {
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

/// The headers of a write that stay with the object.
fn metadata_of(request: &Request) -> Metadata {
    let stays = |name: &str| {
        name.starts_with("x-amz-meta-") || matches!(name, "content-type" | "x-amz-storage-class")
    };
    let headers = request.headers.iter();
    let entries = headers.filter(|(name, _)| stays(name));
    entries.map(|(n, v)| (n.clone(), v.clone())).collect()
}

/// `answer` with the headers of the object under `key`.
fn with_metadata(answer: Response, store: &Store, key: &str) -> Response {
    let metadata = store.metadata.get(key).into_iter().flatten();
    metadata.fold(answer, |answer, (name, value)| {
        answer.header(name, value.clone())
    })
}

/// The object that a copy names, or the refusal of the copy.
fn source_of(store: &Store, request: &Request) -> Option<Result<(String, Vec<u8>), Response>> {
    let source = support::percent_decode(request.header("x-amz-copy-source")?);
    let key = source.strip_prefix("/bkt/").unwrap().to_owned();
    let Some(body) = store.objects.get(&key) else {
        return Some(Err(error(404, "NoSuchKey")));
    };
    let wanted = request.header("x-amz-copy-source-if-match");
    if wanted.is_some_and(|tag| tag != etag(body)) {
        return Some(Err(error(412, "PreconditionFailed")));
    }
    let body = match request.header("x-amz-copy-source-range") {
        Some(range) => {
            let range = range.strip_prefix("bytes=").unwrap();
            let (a, b) = range.split_once('-').unwrap();
            body[a.parse().unwrap()..=b.parse().unwrap()].to_vec()
        }
        None => body.clone(),
    };
    Some(Ok((key, body)))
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
        let delimiter = request.query_value("delimiter");
        // Each key of the page, or the directory that stands for it.
        let mut keys: Vec<(String, Option<&Vec<u8>>)> = Vec::new();
        for (key, body) in store.objects.iter().filter(|(k, _)| k.starts_with(&prefix)) {
            let below = &key[prefix.len()..];
            let entry = match delimiter
                .as_ref()
                .and_then(|d| below.split_once(d.as_str()))
            {
                Some((name, _)) => (format!("{prefix}{name}/"), None),
                None => (key.clone(), Some(body)),
            };
            if keys.last().is_none_or(|last| *last != entry) {
                keys.push(entry);
            }
        }
        keys.retain(|(k, _)| after.as_ref().is_none_or(|a| k.as_str() > a.as_str()));
        let page = &keys[..keys.len().min(max)];
        let mut xml = String::from("<ListBucketResult>");
        for (key, body) in page {
            let Some(body) = body else {
                xml.push_str(&format!(
                    "<CommonPrefixes><Prefix>{key}</Prefix></CommonPrefixes>"
                ));
                continue;
            };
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
            store.opened_with.insert(id.clone(), metadata_of(request));
            Response::new(200).body(format!(
                "<InitiateMultipartUploadResult><UploadId>{}</UploadId></InitiateMultipartUploadResult>",
                agentrun_origin::xml::escape(&id)
            ))
        }
        ("PUT", Some(id)) => {
            let number: u32 = request.query_value("partNumber").unwrap().parse().unwrap();
            let copied = match source_of(&store, request) {
                Some(Ok((_, body))) => Some(body),
                Some(Err(refusal)) => return refusal,
                None => None,
            };
            let Some((owner, parts)) = store.uploads.get_mut(&id) else {
                return error(404, "NoSuchUpload");
            };
            assert_eq!(*owner, key);
            if let Some(body) = copied {
                let tag = etag(&body);
                parts.insert(number, body);
                return Response::new(200).body(format!(
                    "<CopyPartResult><ETag>{}</ETag></CopyPartResult>",
                    agentrun_origin::xml::escape(&tag)
                ));
            }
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
            let metadata = store.opened_with.remove(&id).unwrap_or_default();
            store.metadata.insert(key.clone(), metadata);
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
            store.metadata.insert(key.clone(), metadata_of(request));
            match source_of(&store, request) {
                Some(Ok((from, body))) => {
                    let replaced = request.header("x-amz-metadata-directive") == Some("REPLACE");
                    if from == key && !replaced {
                        return error(400, "InvalidRequest");
                    }
                    let tag = etag(&body);
                    store.objects.insert(key, body);
                    Response::new(200).body(format!(
                        "<CopyObjectResult><ETag>{}</ETag></CopyObjectResult>",
                        agentrun_origin::xml::escape(&tag)
                    ))
                }
                Some(Err(refusal)) => refusal,
                None => {
                    store.objects.insert(key, request.body.clone());
                    Response::new(200).header("etag", etag(&request.body))
                }
            }
        }
        ("HEAD", None) => match store.objects.get(&key) {
            Some(body) => {
                let answer = Response::new(200)
                    .header("content-length", body.len().to_string())
                    .header("etag", etag(body))
                    .header("last-modified", "Mon, 30 Nov 2026 10:00:00 GMT");
                with_metadata(answer, &store, &key)
            }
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
            let Some(range) = request.header("range") else {
                return with_metadata(Response::new(200).body(body.clone()), &store, &key);
            };
            let range = range.trim_start_matches("bytes=");
            let (a, b) = range.split_once('-').unwrap();
            let (a, b): (usize, usize) = (a.parse().unwrap(), b.parse().unwrap());
            if b >= body.len() {
                return error(416, "InvalidRange");
            }
            let answer = Response::new(206)
                .header("content-range", format!("bytes {a}-{b}/{}", body.len()))
                .body(body[a..=b].to_vec());
            with_metadata(answer, &store, &key)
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

fn s3(fake: &Fake, prefix: &str) -> S3Origin {
    let client = OriginClient::plain(ClientSettings::default()).unwrap();
    S3Origin::new(&config(fake, prefix), client).unwrap()
}

#[tokio::test]
async fn a_directorys_listing_names_what_is_in_it_alone() {
    let fake = fake().await;
    let origin = s3(&fake, "pre/");
    for key in ["d/a", "d/b/1", "d/b/2", "d/b&c/3", "d/z", "d2", "e/x"] {
        origin.put(key, Bytes::from_static(b"x")).await.unwrap();
    }
    let (mut files, mut directories, mut from) = (Vec::new(), Vec::new(), None::<String>);
    loop {
        let page = from.as_deref().map(ListFrom::Page);
        let page = origin.list_directory("d/", page).await.unwrap();
        files.extend(page.objects.into_iter().map(|object| object.key));
        directories.extend(page.directories);
        match page.next {
            Some(next) => from = Some(next),
            None => break,
        }
    }
    assert_eq!(files, ["d/a", "d/z"]);
    assert_eq!(directories, ["d/b&c/", "d/b/"]);
    assert_eq!(fake.store.lock().bad_signatures, 0);
}

#[tokio::test]
async fn metadata_goes_with_an_object_and_is_changed_in_the_store() {
    let fake = fake().await;
    let origin = s3(&fake, "pre/");
    let metadata = |mode: &str| Metadata::from([("file-permissions".into(), mode.into())]);
    let body = pattern(500, 1);
    let absent = WriteCondition::Absent;
    let (first, second) = (metadata("0100600"), metadata("0100755"));
    let put = origin.put_if("a b", body.clone(), &first, absent).await;
    let WriteOutcome::Stored { etag: Some(tag) } = put.unwrap() else {
        panic!("stored without a tag");
    };
    let held = origin.head("a b").await.unwrap().unwrap();
    assert_eq!(held.metadata, metadata("0100600"));
    // A change leaves what it does not name, and what is no metadata.
    let web = [
        ("content-type", "text/html"),
        ("x-amz-storage-class", "STANDARD_IA"),
        ("x-amz-meta-other", "stays"),
    ];
    if let Some(headers) = fake.store.lock().metadata.get_mut("pre/a b") {
        headers.extend(web.map(|(name, value)| (name.to_owned(), value.to_owned())));
    }
    let matches = WriteCondition::Matches(&tag);
    let changed = origin.change_metadata("a b", Some(&tag), &second, matches);
    assert!(matches!(
        changed.await.unwrap(),
        WriteOutcome::Stored { etag: Some(_) }
    ));
    let held = origin.head("a b").await.unwrap().unwrap();
    let mut want = metadata("0100755");
    want.insert("other".into(), "stays".into());
    assert_eq!((held.size, &held.metadata), (500, &want));
    let headers = fake.store.lock().metadata["pre/a b"].clone();
    for (name, value) in web {
        assert_eq!(headers[name], value);
    }
    // A read tells them too.
    let bounds = ReadBounds {
        timeout: Duration::from_secs(5),
        deadline: None,
    };
    let mut read = origin.read_range("a b", 0, 10, bounds).await.unwrap();
    assert_eq!(read.metadata(), want);
    assert_eq!(read.collect().await.unwrap(), body[..10]);
    // Another object by now, or none.
    let other = Some("\"other\"");
    for key in ["a b", "none"] {
        let changed = origin
            .change_metadata(key, other, &metadata("0100644"), WriteCondition::Always)
            .await;
        assert_eq!(changed.unwrap(), WriteOutcome::Refused);
    }
    let upload = origin
        .create_upload_with("parts", &metadata("0100640"))
        .await;
    let upload = upload.unwrap();
    let tag = origin.upload_part("parts", &upload, 1, body).await.unwrap();
    let parts = [(1, tag)];
    let completed = origin.complete_upload_if("parts", &upload, &parts, WriteCondition::Absent);
    completed.await.unwrap();
    let held = origin.head("parts").await.unwrap().unwrap();
    assert_eq!(held.metadata, metadata("0100640"));
    // A value that no header can carry never leaves the host.
    let broken = metadata("two\nlines");
    let refused = origin.put_if("c", Bytes::new(), &broken, WriteCondition::Always);
    assert!(refused.await.is_err());
    assert_eq!(fake.store.lock().bad_signatures, 0);
}

#[tokio::test]
async fn an_upload_takes_parts_of_an_object_that_the_store_has() {
    let fake = fake().await;
    let origin = s3(&fake, "pre/");
    fake.store.lock().conditional = true;
    let body = pattern(1_000, 7);
    origin.put("from é", body.clone()).await.unwrap();
    let tag = origin.head("from é").await.unwrap().unwrap().etag.unwrap();
    let source = CopySource {
        key: "from é",
        tag: Some(&tag),
    };
    let upload = origin.create_upload("to").await.unwrap();
    let copied = origin.copy_part(source, (100, 300), "to", &upload, 1).await;
    let CopyOutcome::Copied(first) = copied.unwrap() else {
        panic!("the source is the one named");
    };
    let own = Bytes::from_static(b"own");
    let second = origin.upload_part("to", &upload, 2, own).await.unwrap();
    for source in [
        CopySource {
            tag: Some("\"other\""),
            ..source
        },
        CopySource {
            key: "none",
            ..source
        },
    ] {
        let copied = origin.copy_part(source, (0, 10), "to", &upload, 3).await;
        assert_eq!(copied.unwrap(), CopyOutcome::SourceChanged);
    }
    let parts = [(1, first), (2, second)];
    let completed = origin.complete_upload_if("to", &upload, &parts, WriteCondition::Absent);
    assert!(matches!(
        completed.await.unwrap(),
        WriteOutcome::Stored { .. }
    ));
    let held = fake.store.lock().objects["pre/to"].clone();
    assert_eq!(held, [&body[100..400], &b"own"[..]].concat());
    // A copy that fails after the store began its answer, and one whose upload is gone.
    fake.store.lock().intercept = Some(Box::new(|request: &Request| {
        let copy = request.header("x-amz-copy-source").is_some();
        copy.then(|| Response::new(200).body("<Error><Code>InternalError</Code></Error>"))
    }));
    let failed = origin.copy_part(source, (0, 10), "to", "u", 1).await;
    assert_eq!(failed.unwrap_err().http_status(), Some(500));
    // One that ignores that it is a copy stored a part without bytes.
    fake.store.lock().intercept = Some(Box::new(|request: &Request| {
        let copy = request.header("x-amz-copy-source").is_some();
        copy.then(|| Response::new(200).header("etag", "\"empty\""))
    }));
    assert!(
        origin
            .copy_part(source, (0, 10), "to", "u", 1)
            .await
            .is_err()
    );
    fake.store.lock().intercept = None;
    let gone = origin.copy_part(source, (0, 10), "to", "u", 1).await;
    assert_eq!(gone.unwrap_err().http_status(), Some(404));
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
    // At least the half of 100 + 200 + 400 ms between the four attempts.
    assert!(started.elapsed() >= Duration::from_millis(350));
}

#[tokio::test]
async fn an_object_is_read_whole_in_one_request() {
    let fake = fake().await;
    let origin = open(&config(&fake, ""));
    let body = pattern(5000, 3);
    let copy = copy_of(&body);
    origin.put(&copy.key(), body.clone()).await.unwrap();
    let before = fake.server.count();
    let read = origin.read_whole(&copy.key(), 5000, BOUNDS).await.unwrap();
    assert_eq!(read, body);
    assert_eq!(fake.server.count(), before + 1);
    // A longer one is refused, and not asked for again.
    let long = origin.read_whole(&copy.key(), 4999, BOUNDS).await;
    assert_eq!(long.unwrap_err().fault(), Fault::NotHere);
    assert_eq!(fake.server.count(), before + 2);
    // One that is not there says so in the same answer.
    let missing = copy_of(b"missing").key();
    let gone = origin.read_whole(&missing, 5000, BOUNDS).await.unwrap_err();
    assert!(gone.is_no_such_key());
    assert_eq!(fake.server.count(), before + 3);
    // A store that is busy for a moment is asked again.
    let mut failures = 1;
    fake.store.lock().intercept = Some(Box::new(move |_| {
        failures -= 1;
        (failures == 0).then(|| error(503, "SlowDown"))
    }));
    let read = origin.read_whole(&copy.key(), 5000, BOUNDS).await.unwrap();
    assert_eq!(read, body);
    assert_eq!(fake.server.count(), before + 5);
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

/// A rotation whose command takes its time: the reads that met the old key ask again and spend no
/// attempt, and a refused object costs the node nothing.
#[tokio::test]
async fn a_read_outlasts_a_rotation_and_a_forbidden_object_stops_no_other() {
    let fake = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.json");
    let give = |key: &str| {
        let text =
            format!(r#"{{"Version": 1, "AccessKeyId": "{key}", "SecretAccessKey": "{SK}"}}"#);
        std::fs::write(&out, text).unwrap();
    };
    give("OLD");
    let runs = dir.path().join("runs");
    let script = format!(
        "echo run >> {}; sleep 0.2; cat {}",
        runs.display(),
        out.display()
    );
    let provider = CredentialsProvider::new(CredentialSource::Process {
        command: vec!["/bin/sh".to_owned(), "-c".to_owned(), script],
    })
    .unwrap();
    provider.warmed().await.unwrap();
    let origin = Origin::S3(
        S3Origin::with_credentials(
            &config(&fake, ""),
            OriginClient::plain(ClientSettings::default()).unwrap(),
            provider.clone(),
        )
        .unwrap(),
    );
    fake.store.lock().intercept = Some(Box::new(|request| {
        if request.path().contains("forbidden") {
            return Some(error(403, "AccessDenied"));
        }
        let signed = request.header("authorization").unwrap();
        signed
            .contains("Credential=OLD/")
            .then(|| error(403, "ExpiredToken"))
    }));
    for _ in 0..20 {
        let refused = origin.read_range("objects/forbidden", 0, 8, BOUNDS).await;
        assert_eq!(refused.err().unwrap().fault(), Fault::CredentialRefused);
        assert!(provider.current().is_ok(), "the credential is not withheld");
    }
    give(AK);
    // The range says that a credential is awaited; a request of the origin's own waits for it.
    let awaited = origin
        .read_range("objects/a", 0, 8, BOUNDS)
        .await
        .err()
        .unwrap();
    assert_eq!(awaited.fault(), Fault::NotReady);
    assert!(awaited.to_string().contains("ExpiredToken"), "{awaited}");
    assert!(provider.current().is_err());
    fake.store.lock().intercept = None;
    provider.warmed().await.unwrap();
    let missing = origin
        .read_range("objects/a", 0, 8, BOUNDS)
        .await
        .err()
        .unwrap();
    assert_eq!(missing.fault(), Fault::NotHere);
    let runs = std::fs::read_to_string(&runs).unwrap();
    assert_eq!(runs.lines().count(), 2);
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
            origin
                .put_if("k", body, &Metadata::new(), condition)
                .await
                .unwrap()
        }
    };
    let none = Metadata::new();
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
                &none,
                WriteCondition::Matches(&first),
            )
            .await
            .unwrap(),
    );
    // Whoever read the first version writes nothing over the second.
    let stale = WriteCondition::Matches(&first);
    let late = origin.put_if("k", Bytes::from_static(b"late"), &none, stale);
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
        minted: false,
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
        minted: false,
    }
    .send(Arc::new(body.clone()), Arc::new(NoPermits))
    .await
    .unwrap_err();
    let upload = error.resumable_upload().unwrap().clone();
    assert_eq!(error.fault(), Fault::NotNow);
    fake.store.lock().intercept = None;
    let before = fake.server.log.lock().len();
    let report = Upload {
        origin: &origin,
        copy,
        size: body.len() as u64,
        resume: Some(upload.clone()),
        minted: false,
    }
    .send(Arc::new(body.clone()), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    assert_eq!(report.upload_id.as_ref(), Some(&upload.id));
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
async fn an_upload_given_up_ends_at_once_and_goes_on_later_from_its_parts() {
    let fake = fake().await;
    let mut config = config(&fake, "");
    config.part_bytes = 5 * MIB as u64;
    let origin = open(&config);
    let body = pattern(16 * MIB, 9);
    let copy = copy_of(&body);
    // The store holds the answer to every send of part 3 back.
    fake.store.lock().intercept = Some(Box::new(|r| {
        (r.query_value("partNumber").as_deref() == Some("3")).then(|| {
            let mut late = error(503, "SlowDown");
            late.delay = Duration::from_secs(20);
            late
        })
    }));
    let upload = |resume| Upload {
        origin: &origin,
        copy,
        size: body.len() as u64,
        resume,
        minted: false,
    };
    let started = std::time::Instant::now();
    let given_up = async {
        // Once part 3 is on its way.
        loop {
            let asked = (fake.server.log.lock().iter())
                .any(|r| r.query_value("partNumber").as_deref() == Some("3"));
            if asked {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let error = upload(None)
        .send_until(Arc::new(body.clone()), Arc::new(NoPermits), given_up)
        .await
        .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(error.fault(), Fault::NotNow);
    let left = error.resumable_upload().unwrap().clone();
    fake.store.lock().intercept = None;
    // One that is given up before it asks anything names the upload it was to go on with.
    let error = upload(Some(left.clone()))
        .send_until(
            Arc::new(body.clone()),
            Arc::new(NoPermits),
            std::future::ready(()),
        )
        .await
        .unwrap_err();
    assert_eq!(error.resumable_upload(), Some(&left));
    let report = upload(Some(left.clone()))
        .send(Arc::new(body.clone()), Arc::new(NoPermits))
        .await
        .unwrap();
    assert_eq!(report.upload_id.as_ref(), Some(&left.id));
    assert_eq!(fake.store.lock().objects[&copy.key()], body.to_vec());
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
        minted: false,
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
        minted: false,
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

#[tokio::test]
async fn a_stat_without_a_size_is_an_error_and_not_an_empty_object() {
    let fake = fake().await;
    let origin = open(&config(&fake, ""));
    let copy = copy_of(b"x");
    origin
        .put(&copy.key(), Bytes::from_static(b"x"))
        .await
        .unwrap();
    // An answer in chunks declares no length.
    fake.store.lock().intercept = Some(Box::new(|request: &Request| {
        (request.method == "HEAD").then(|| Response::new(200).plan(BodyPlan::Chunked))
    }));
    let error = origin.head(&copy.key()).await.unwrap_err();
    assert!(error.to_string().contains("no size"), "{error}");
}

#[tokio::test]
async fn a_listed_part_without_a_size_is_left_out() {
    let fake = fake().await;
    let origin = s3(&fake, "");
    fake.store.lock().intercept = Some(Box::new(|request: &Request| {
        let listing = request.method == "GET" && request.query_value("uploadId").is_some();
        listing.then(|| {
            Response::new(200).body(
                "<ListPartsResult>\
                 <Part><PartNumber>1</PartNumber><ETag>\"a\"</ETag><Size>7</Size></Part>\
                 <Part><PartNumber>2</PartNumber><ETag>\"b\"</ETag></Part>\
                 <Part><PartNumber>3</PartNumber><ETag>\"c\"</ETag><Size>9</Size></Part>\
                 <IsTruncated>false</IsTruncated></ListPartsResult>",
            )
        })
    }));
    let parts = origin.list_parts("k", "u").await.unwrap().unwrap();
    let told: Vec<_> = parts.iter().map(|part| (part.number, part.size)).collect();
    assert_eq!(told, [(1, 7), (3, 9)]);
}

/// A store whose objects are as old as the contract wants them: the fake names one fixed day.
fn as_of_now(request: &Request, store: &Arc<Mutex<Store>>) -> Response {
    const DAY: &str = "Mon, 30 Nov 2026 10:00:00 GMT";
    let mut answer = handle(store, request);
    let now = jiff::Timestamp::now().strftime("%a, %d %b %Y %H:%M:%S GMT");
    for (_, value) in answer.headers.iter_mut().filter(|(_, v)| v == DAY) {
        *value = now.to_string();
    }
    answer
}

#[tokio::test]
async fn the_contract_tells_a_store_that_does_everything_from_one_that_knows_no_condition() {
    for conditional in [true, false] {
        let store = Arc::new(Mutex::new(Store {
            conditional,
            ..Store::default()
        }));
        let shared = Arc::clone(&store);
        let server = Server::start(move |request| as_of_now(request, &shared)).await;
        let fake = Fake { server, store };
        let table = contract::ask(&s3(&fake, "cell/")).await.unwrap();
        assert!(table.missing().is_empty(), "{table}");
        for what in [
            "a write where no object is leaves one that is there",
            "a write over the object of another tag is refused",
            "an upload where no object is leaves one that is there",
        ] {
            assert_eq!(
                table.instead(what).is_none(),
                conditional,
                "{what}\n{table}"
            );
        }
        let store = fake.store.lock();
        assert!(store.objects.is_empty(), "{:?}", store.objects.keys());
        assert_eq!(store.bad_signatures, 0);
    }
}

/// The store that a file names, as an `s3` origin of a node's configuration without its `kind`.
const STORE: &str = "AGENTRUN_ORIGIN_CONTRACT";

/// Prints what a store does that is not of this repository. It is left out of the other tests: it
/// needs the store, a bucket and a credential that may write there.
#[tokio::test]
#[ignore = "asks the store that AGENTRUN_ORIGIN_CONTRACT names"]
async fn the_store_that_the_environment_names_keeps_the_contract() {
    let file = std::env::var(STORE).expect("AGENTRUN_ORIGIN_CONTRACT names a file");
    let config: S3Config = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let settings = ClientSettings::default();
    let client = match config.endpoint.starts_with("http://") {
        true => OriginClient::plain(settings),
        false => OriginClient::new(settings),
    };
    let store = S3Origin::new(&config, client.unwrap()).unwrap();
    let table = contract::ask(&store).await.unwrap();
    println!("{table}");
    assert!(table.missing().is_empty(), "{:#?}", table.missing());
}
