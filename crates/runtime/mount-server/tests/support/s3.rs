//! A fake S3-compatible store on a loopback port, for the tests: path-style buckets, `list-type=2`
//! listings in pages, ranged reads, puts, deletes and multipart uploads, entity tags of the
//! content and the conditions on them. A request whose signature does not name the expected access
//! key is refused with 403, so a test proves the credential reached the signer. A store can be
//! told to refuse every request (an outage), to hold each answer for a while (a store across a
//! link), and to fail single requests by rule; it logs what it answered.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;

/// The parts of each open multipart upload.
type Uploads = BTreeMap<String, BTreeMap<u32, Vec<u8>>>;

/// One stored object.
#[derive(Clone, Debug)]
struct Object {
    bytes: Vec<u8>,
    etag: String,
    /// Seconds since 1970.
    modified: u64,
}

/// How a request fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Nothing is done, and this status and code are answered.
    Refused(u16, &'static str),
    /// The request is done, and the connection ends before its answer.
    AnswerLost,
    /// The answer's body ends after this many bytes.
    Cut(usize),
}

/// A failure of the next `times` requests of `method` for a key that ends in `key`.
#[derive(Clone, Debug)]
struct Rule {
    method: &'static str,
    key: String,
    times: usize,
    failure: Failure,
}

/// The fake store.
#[derive(Clone, Debug)]
pub struct FakeS3 {
    pub port: u16,
    pub bucket: String,
    pub access_key: String,
    objects: Arc<Mutex<BTreeMap<String, Object>>>,
    uploads: Arc<Mutex<Uploads>>,
    pub down: Arc<AtomicBool>,
    /// Every key is refused from now on, the expected one too.
    pub revoked: Arc<AtomicBool>,
    /// How long each answer waits before its first byte, in milliseconds.
    pub first_byte_ms: Arc<AtomicU64>,
    pub requests: Arc<AtomicUsize>,
    pub refused: Arc<AtomicUsize>,
    /// The keys of one page of a listing.
    pub page: Arc<AtomicUsize>,
    /// Whether the store knows conditional writes; else it answers them 501.
    pub conditions: Arc<AtomicBool>,
    rules: Arc<Mutex<Vec<Rule>>>,
    /// `<method> <key>` of each request that was done, in order.
    log: Arc<Mutex<Vec<String>>>,
}

impl FakeS3 {
    /// A store of `bucket` that takes `access_key`'s signature, serving on a thread.
    pub fn start(bucket: &str, access_key: &str) -> FakeS3 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let fake = FakeS3 {
            port: listener.local_addr().unwrap().port(),
            bucket: bucket.to_owned(),
            access_key: access_key.to_owned(),
            objects: Arc::default(),
            uploads: Arc::default(),
            down: Arc::default(),
            revoked: Arc::default(),
            first_byte_ms: Arc::default(),
            requests: Arc::default(),
            refused: Arc::default(),
            page: Arc::new(AtomicUsize::new(1_000)),
            conditions: Arc::new(AtomicBool::new(true)),
            rules: Arc::default(),
            log: Arc::default(),
        };
        let serving = fake.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let serving = serving.clone();
                std::thread::spawn(move || serving.serve(stream));
            }
        });
        fake
    }

    /// The endpoint the store answers at.
    pub fn endpoint(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// A credential file's text naming the access key.
    pub fn credential(&self) -> String {
        format!(
            "access_key_id={}\nsecret_access_key=fake-secret-{}\n",
            self.access_key, self.access_key
        )
    }

    pub fn put(&self, key: &str, bytes: &[u8]) {
        self.store(key, bytes.to_vec(), "");
    }

    fn store(&self, key: &str, bytes: Vec<u8>, suffix: &str) -> String {
        let object = Object {
            etag: format!("\"{}{suffix}\"", tag(&bytes)),
            bytes,
            modified: now(),
        };
        let etag = object.etag.clone();
        self.objects.lock().insert(key.to_owned(), object);
        etag
    }

    pub fn remove(&self, key: &str) {
        self.objects.lock().remove(key);
    }

    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        let objects = self.objects.lock();
        objects.get(key).map(|object| object.bytes.clone())
    }

    /// Has the next `times` requests of `method` for a key that ends in `key` fail.
    pub fn fail(&self, method: &'static str, key: &str, times: usize, failure: Failure) {
        self.rules.lock().push(Rule {
            method,
            key: key.to_owned(),
            times,
            failure,
        });
    }

    /// The requests done since the last call: `<method> <key>`.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock())
    }

    /// The multipart uploads that are open.
    pub fn open_uploads(&self) -> usize {
        self.uploads.lock().len()
    }

    fn failure_of(&self, method: &str, target: &str) -> Option<Failure> {
        let path = decode(target.split('?').next().unwrap_or(target));
        let mut rules = self.rules.lock();
        let at = rules
            .iter()
            .position(|rule| rule.method == method && path.ends_with(&rule.key))?;
        rules[at].times -= 1;
        let failure = rules[at].failure;
        if rules[at].times == 0 {
            rules.remove(at);
        }
        Some(failure)
    }

    pub fn keys(&self) -> Vec<String> {
        self.objects.lock().keys().cloned().collect()
    }

    fn serve(&self, stream: TcpStream) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut writer = stream;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            let mut parts = line.split_whitespace();
            let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
                return;
            };
            let (method, target) = (method.to_owned(), target.to_owned());
            let mut headers = BTreeMap::new();
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 {
                    return;
                }
                let header = header.trim_end();
                if header.is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':') {
                    headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
                }
            }
            let length: usize = headers
                .get("content-length")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let mut body = vec![0u8; length];
            if reader.read_exact(&mut body).is_err() {
                return;
            }
            self.requests.fetch_add(1, Ordering::SeqCst);
            let wait = self.first_byte_ms.load(Ordering::SeqCst);
            if wait > 0 {
                std::thread::sleep(Duration::from_millis(wait));
            }
            let failure = self.failure_of(&method, &target);
            let (status, extra, mut payload) = match failure {
                Some(Failure::Refused(status, code)) => error(status, code),
                _ => self.answer(&method, &target, &headers, body),
            };
            if failure == Some(Failure::AnswerLost) {
                return;
            }
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\n{extra}\r\n",
                payload.len()
            );
            if let Some(Failure::Cut(most)) = failure {
                payload.truncate(most);
                let _ = writer.write_all(head.as_bytes());
                let _ = writer.write_all(&payload);
                return;
            }
            if writer.write_all(head.as_bytes()).is_err()
                || (method != "HEAD" && writer.write_all(&payload).is_err())
            {
                return;
            }
        }
    }

    fn answer(
        &self,
        method: &str,
        target: &str,
        headers: &BTreeMap<String, String>,
        body: Vec<u8>,
    ) -> (u16, String, Vec<u8>) {
        if self.down.load(Ordering::SeqCst) {
            return error(503, "SlowDown");
        }
        let signed = headers
            .get("authorization")
            .is_some_and(|auth| auth.contains(&format!("Credential={}/", self.access_key)));
        if !signed || self.revoked.load(Ordering::SeqCst) {
            self.refused.fetch_add(1, Ordering::SeqCst);
            return error(403, "AccessDenied");
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let query: BTreeMap<String, String> = query
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (k, v) = p.split_once('=').unwrap_or((p, ""));
                (k.to_owned(), decode(v))
            })
            .collect();
        let path = decode(path);
        let Some(rest) = path.strip_prefix(&format!("/{}", self.bucket)) else {
            return error(404, "NoSuchBucket");
        };
        let key = rest.strip_prefix('/').unwrap_or(rest).to_owned();
        self.log.lock().push(format!("{method} {key}"));
        if matches!(method, "PUT" | "POST" | "GET")
            && !query.contains_key("partNumber")
            && let Some(refusal) = self.refusal(method, &key, headers)
        {
            return refusal;
        }
        match method {
            "GET" if key.is_empty() => {
                let prefix = query.get("prefix").cloned().unwrap_or_default();
                let after = query.get("continuation-token").cloned().unwrap_or_default();
                let page = self.page.load(Ordering::SeqCst);
                let mut xml = String::from("<ListBucketResult>");
                let objects = self.objects.lock();
                let mut left = objects
                    .iter()
                    .filter(|(k, _)| k.starts_with(&prefix) && k.as_str() > after.as_str());
                let mut last = "";
                for (k, object) in left.by_ref().take(page) {
                    last = k;
                    xml.push_str(&format!(
                        "<Contents><Key>{}</Key><Size>{}</Size><ETag>{}</ETag><LastModified>{}</LastModified></Contents>",
                        escape(k),
                        object.bytes.len(),
                        escape(&object.etag),
                        jiff::Timestamp::from_second(object.modified as i64).unwrap(),
                    ));
                }
                if left.next().is_some() {
                    xml.push_str(&format!(
                        "<IsTruncated>true</IsTruncated><NextContinuationToken>{}</NextContinuationToken>",
                        escape(last)
                    ));
                } else {
                    xml.push_str("<IsTruncated>false</IsTruncated>");
                }
                xml.push_str("</ListBucketResult>");
                (200, String::new(), xml.into_bytes())
            }
            "GET" | "HEAD" => {
                // Read under the lock: a range of a large object copies that range alone.
                let objects = self.objects.lock();
                let Some(Object {
                    bytes,
                    etag,
                    modified,
                }) = objects.get(&key)
                else {
                    return error(404, "NoSuchKey");
                };
                match headers.get("range").and_then(|r| r.strip_prefix("bytes=")) {
                    Some(range) => {
                        let (first, last) = range.split_once('-').unwrap();
                        let first: usize = first.parse().unwrap();
                        let last: usize = last.parse::<usize>().unwrap().min(bytes.len() - 1);
                        (
                            206,
                            format!(
                                "etag: {etag}\r\ncontent-range: bytes {first}-{last}/{}\r\n",
                                bytes.len()
                            ),
                            bytes[first..=last].to_vec(),
                        )
                    }
                    None => {
                        let at = jiff::Timestamp::from_second(*modified as i64).unwrap();
                        let at = at.strftime("%a, %d %b %Y %H:%M:%S GMT");
                        let headers = format!("etag: {etag}\r\nlast-modified: {at}\r\n");
                        (200, headers, bytes.clone())
                    }
                }
            }
            "PUT" => match (query.get("partNumber"), query.get("uploadId")) {
                (Some(number), Some(upload)) => {
                    self.uploads
                        .lock()
                        .entry(upload.clone())
                        .or_default()
                        .insert(number.parse().unwrap(), body);
                    (200, format!("etag: \"p{number}\"\r\n"), Vec::new())
                }
                _ => {
                    let etag = self.store(&key, body, "");
                    (200, format!("etag: {etag}\r\n"), Vec::new())
                }
            },
            "POST" if query.contains_key("uploads") => {
                let id = format!("u{}", self.requests.load(Ordering::SeqCst));
                self.uploads.lock().insert(id.clone(), BTreeMap::new());
                (
                    200,
                    String::new(),
                    format!("<InitiateMultipartUploadResult><UploadId>{id}</UploadId></InitiateMultipartUploadResult>").into_bytes(),
                )
            }
            "POST" => {
                let Some(parts) = query
                    .get("uploadId")
                    .and_then(|upload| self.uploads.lock().remove(upload))
                else {
                    return error(404, "NoSuchUpload");
                };
                let suffix = format!("-{}", parts.len());
                let whole: Vec<u8> = parts.into_values().flatten().collect();
                let etag = escape(&self.store(&key, whole, &suffix));
                (
                    200,
                    String::new(),
                    format!("<CompleteMultipartUploadResult><ETag>{etag}</ETag></CompleteMultipartUploadResult>").into_bytes(),
                )
            }
            "DELETE" => {
                if let Some(upload) = query.get("uploadId") {
                    self.uploads.lock().remove(upload);
                } else if let Some(refusal) = self.refusal(method, &key, headers) {
                    return refusal;
                } else {
                    self.objects.lock().remove(&key);
                }
                (204, String::new(), Vec::new())
            }
            _ => (405, String::new(), Vec::new()),
        }
    }
}

impl FakeS3 {
    /// The refusal of a request whose condition does not hold.
    fn refusal(
        &self,
        method: &str,
        key: &str,
        headers: &BTreeMap<String, String>,
    ) -> Option<(u16, String, Vec<u8>)> {
        let absent = headers.get("if-none-match").is_some_and(|v| v == "*");
        let matches = headers.get("if-match");
        if !absent && matches.is_none() {
            return None;
        }
        if method != "GET" && !self.conditions.load(Ordering::SeqCst) {
            return Some(error(501, "NotImplemented"));
        }
        let held = self.objects.lock().get(key).map(|o| o.etag.clone());
        match (matches, held) {
            (Some(_), None) if method == "DELETE" => None,
            (Some(_), None) => Some(error(404, "NoSuchKey")),
            (Some(tag), Some(held)) if *tag != held => Some(error(412, "PreconditionFailed")),
            (None, Some(_)) => Some(error(412, "PreconditionFailed")),
            _ => None,
        }
    }
}

fn error(status: u16, code: &str) -> (u16, String, Vec<u8>) {
    let body = format!("<Error><Code>{code}</Code></Error>");
    (status, String::new(), body.into_bytes())
}

/// A tag of the content, as a store gives one put.
fn tag(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&text[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
