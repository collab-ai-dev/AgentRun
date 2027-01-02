//! A fake S3-compatible store on a loopback port, for the tests: path-style buckets, `list-type=2`
//! listings in pages, ranged reads, puts, deletes and multipart uploads, entity tags of the
//! content and the conditions on them, metadata of an object, and copies in the store of a part or
//! of an object onto itself. A request whose signature does not name the expected access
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

/// An object's metadata, by names without their `x-amz-meta-`.
pub type Metadata = BTreeMap<String, String>;

/// The metadata and the parts of each open multipart upload.
type Uploads = BTreeMap<String, (Metadata, BTreeMap<u32, Vec<u8>>)>;

/// One stored object.
#[derive(Clone, Debug)]
struct Object {
    bytes: Vec<u8>,
    etag: String,
    /// Seconds since 1970.
    modified: u64,
    metadata: Metadata,
}

/// What an answer had of an object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub key: String,
    pub bytes: std::ops::Range<u64>,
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
    /// The answer's body is as long as it has to be, and a byte of each page of it is another: not
    /// the same one from an answer to the next, as on a bad wire and not as in a bad copy.
    Damaged,
}

/// A failure of the next `times` requests of `method` for a key that ends in `key`. The method of
/// the request that completes an upload in parts is `COMPLETE`.
#[derive(Clone, Debug)]
struct Rule {
    method: &'static str,
    key: String,
    times: usize,
    failure: Failure,
}

/// The thread that accepts ends with this. A property test starts a store for each of its cases, and
/// thousands of them left behind are more than the host's memory.
#[derive(Debug)]
struct Accepting {
    port: u16,
    ended: Arc<AtomicBool>,
}

impl Drop for Accepting {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::SeqCst);
        // The thread looks once it has accepted.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

/// The fake store. It serves until the last clone of it is gone.
#[derive(Clone, Debug)]
pub struct FakeS3 {
    pub port: u16,
    pub bucket: String,
    pub access_key: String,
    objects: Arc<Mutex<BTreeMap<String, Object>>>,
    uploads: Arc<Mutex<Uploads>>,
    /// The multipart uploads there ever were.
    opened: Arc<AtomicU64>,
    pub down: Arc<AtomicBool>,
    /// Every key is refused from now on, the expected one too.
    pub revoked: Arc<AtomicBool>,
    /// How long each answer waits before its first byte, in milliseconds.
    pub first_byte_ms: Arc<AtomicU64>,
    /// The requests that wait for their first byte now, and how many began while no other waited.
    waiting: Arc<AtomicU64>,
    alone: Arc<AtomicU64>,
    pub requests: Arc<AtomicUsize>,
    pub refused: Arc<AtomicUsize>,
    /// The answers that were damaged.
    damaged: Arc<AtomicUsize>,
    /// The keys of one page of a listing.
    pub page: Arc<AtomicUsize>,
    /// Whether the store knows conditional writes; else it answers them 501.
    pub conditions: Arc<AtomicBool>,
    /// Whether the store copies objects; else it answers 501.
    pub copies: Arc<AtomicBool>,
    /// The bytes of objects that came in requests, and that went out in answers.
    pub received: Arc<AtomicU64>,
    pub sent: Arc<AtomicU64>,
    rules: Arc<Mutex<Vec<Rule>>>,
    /// `<method> <key>` of each request that was done, in order; the method of a copy is `COPY`,
    /// and that of a listing `LIST`, of a prefix or, with a `*`, of one directory.
    log: Arc<Mutex<Vec<String>>>,
    /// What the store sent of its objects, in order.
    answers: Arc<Mutex<Vec<Sent>>>,
    /// Absent in the store's own threads.
    accepting: Option<Arc<Accepting>>,
}

impl FakeS3 {
    /// A store of `bucket` that takes `access_key`'s signature, serving on a thread.
    pub fn start(bucket: &str, access_key: &str) -> FakeS3 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ended = Arc::new(AtomicBool::new(false));
        let serving = FakeS3 {
            port,
            bucket: bucket.to_owned(),
            access_key: access_key.to_owned(),
            objects: Arc::default(),
            uploads: Arc::default(),
            opened: Arc::default(),
            down: Arc::default(),
            revoked: Arc::default(),
            first_byte_ms: Arc::default(),
            waiting: Arc::default(),
            alone: Arc::default(),
            requests: Arc::default(),
            refused: Arc::default(),
            damaged: Arc::default(),
            page: Arc::new(AtomicUsize::new(1_000)),
            conditions: Arc::new(AtomicBool::new(true)),
            copies: Arc::new(AtomicBool::new(true)),
            received: Arc::default(),
            sent: Arc::default(),
            rules: Arc::default(),
            log: Arc::default(),
            answers: Arc::default(),
            accepting: None,
        };
        let fake = FakeS3 {
            accepting: Some(Arc::new(Accepting {
                port,
                ended: Arc::clone(&ended),
            })),
            ..serving.clone()
        };
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                if ended.load(Ordering::SeqCst) {
                    return;
                }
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
        self.store(key, bytes.to_vec(), "", Metadata::new());
    }

    /// Stores an object with metadata, as another client of the store does.
    pub fn put_with(&self, key: &str, bytes: &[u8], metadata: &[(&str, &str)]) {
        let metadata = metadata.iter().map(|(k, v)| ((*k).into(), (*v).into()));
        self.store(key, bytes.to_vec(), "", metadata.collect());
    }

    /// Has an object be stored `seconds` after 1970.
    pub fn date(&self, key: &str, seconds: u64) {
        if let Some(object) = self.objects.lock().get_mut(key) {
            object.modified = seconds;
        }
    }

    /// The metadata of an object.
    pub fn metadata(&self, key: &str) -> Option<Metadata> {
        let objects = self.objects.lock();
        objects.get(key).map(|object| object.metadata.clone())
    }

    fn store(&self, key: &str, bytes: Vec<u8>, suffix: &str, metadata: Metadata) -> String {
        let object = Object {
            metadata,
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

    /// Ends every failure that [`FakeS3::fail`] began.
    pub fn heal(&self) {
        self.rules.lock().clear();
    }

    /// How many requests began while no other waited for its first byte, since the last call: all
    /// of them where a client waits for one after the other, however slow the host is.
    pub fn take_alone(&self) -> usize {
        self.alone.swap(0, Ordering::SeqCst) as usize
    }

    /// The requests done since the last call: `<method> <key>`.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock())
    }

    /// What the store sent of its objects since the last call.
    pub fn take_answers(&self) -> Vec<Sent> {
        std::mem::take(&mut *self.answers.lock())
    }

    /// The multipart uploads that are open.
    pub fn open_uploads(&self) -> usize {
        self.uploads.lock().len()
    }

    fn failure_of(&self, method: &str, target: &str) -> Option<Failure> {
        let path = decode(target.split('?').next().unwrap_or(target));
        let completes = method == "POST" && target.contains("uploadId=");
        let method = if completes { "COMPLETE" } else { method };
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
        // Else the client's delayed acknowledgement holds a body back for 40 ms.
        stream.set_nodelay(true).unwrap();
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
                if self.waiting.fetch_add(1, Ordering::SeqCst) == 0 {
                    self.alone.fetch_add(1, Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_millis(wait));
                self.waiting.fetch_sub(1, Ordering::SeqCst);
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
            if failure == Some(Failure::Damaged) {
                let other = 1 + self.damaged.fetch_add(1, Ordering::SeqCst) % 255;
                for page in payload.chunks_mut(4 << 10) {
                    page[0] ^= other as u8;
                }
            }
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
        let copies = headers.contains_key("x-amz-copy-source");
        let done = if copies { "COPY" } else { method };
        let listed = query
            .get("prefix")
            .filter(|_| method == "GET" && key.is_empty());
        self.log.lock().push(match listed {
            Some(prefix) if query.contains_key("delimiter") => format!("LIST {prefix}*"),
            Some(prefix) => format!("LIST {prefix}"),
            None => format!("{done} {key}"),
        });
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
                // A key with a further delimiter is told of by its directory, once for each.
                let directory = |k: &str| {
                    let end = k[prefix.len()..].find(query.get("delimiter")?)?;
                    Some(k[..prefix.len() + end + 1].to_owned())
                };
                let mut names: Vec<(String, Option<&Object>)> = Vec::new();
                for (k, object) in objects.iter().filter(|(k, _)| k.starts_with(&prefix)) {
                    let entry = match directory(k) {
                        Some(directory) => (directory, None),
                        None => (k.clone(), Some(object)),
                    };
                    if names.last().is_none_or(|(last, _)| *last != entry.0) {
                        names.push(entry);
                    }
                }
                let mut left = names.iter().filter(|(k, _)| *k > after);
                let mut last = "";
                for (k, object) in left.by_ref().take(page) {
                    last = k;
                    let Some(object) = object else {
                        xml.push_str(&format!(
                            "<CommonPrefixes><Prefix>{}</Prefix></CommonPrefixes>",
                            escape(k)
                        ));
                        continue;
                    };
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
                    metadata,
                }) = objects.get(&key)
                else {
                    return error(404, "NoSuchKey");
                };
                let at = jiff::Timestamp::from_second(*modified as i64).unwrap();
                let at = at.strftime("%a, %d %b %Y %H:%M:%S GMT");
                let mut said = format!("etag: {etag}\r\nlast-modified: {at}\r\n");
                for (name, value) in metadata {
                    said.push_str(&format!("x-amz-meta-{name}: {value}\r\n"));
                }
                let sends = |from: usize, to: usize| {
                    if method == "GET" {
                        self.answers.lock().push(Sent {
                            key: key.clone(),
                            bytes: from as u64..to as u64,
                        });
                    }
                };
                match headers.get("range").and_then(|r| r.strip_prefix("bytes=")) {
                    Some(range) => {
                        let (first, last) = range.split_once('-').unwrap();
                        let first: usize = first.parse().unwrap();
                        let last: usize = last.parse::<usize>().unwrap().min(bytes.len() - 1);
                        let length = (last + 1 - first) as u64;
                        self.sent.fetch_add(length, Ordering::SeqCst);
                        sends(first, last + 1);
                        (
                            206,
                            format!(
                                "{said}content-range: bytes {first}-{last}/{}\r\n",
                                bytes.len()
                            ),
                            bytes[first..=last].to_vec(),
                        )
                    }
                    None => {
                        sends(0, bytes.len());
                        (200, said, bytes.clone())
                    }
                }
            }
            "PUT" => {
                let mut body = body;
                let copy = headers.get("x-amz-copy-source");
                self.received.fetch_add(body.len() as u64, Ordering::SeqCst);
                if let Some(source) = copy {
                    body = match self.copied(source, headers) {
                        Ok(bytes) => bytes,
                        Err(refusal) => return refusal,
                    };
                }
                let etag = match (query.get("partNumber"), query.get("uploadId")) {
                    (Some(number), Some(upload)) => {
                        let mut uploads = self.uploads.lock();
                        let (_, parts) = uploads.entry(upload.clone()).or_default();
                        parts.insert(number.parse().unwrap(), body);
                        format!("\"p{number}\"")
                    }
                    _ => self.store(&key, body, "", metadata_of(headers)),
                };
                let answer = format!("<CopyResult><ETag>{}</ETag></CopyResult>", escape(&etag));
                let answer = copy.map(|_| answer.into_bytes()).unwrap_or_default();
                (200, format!("etag: {etag}\r\n"), answer)
            }
            "POST" if query.contains_key("uploads") => {
                let id = format!("u{}", self.opened.fetch_add(1, Ordering::SeqCst));
                let opened = (metadata_of(headers), BTreeMap::new());
                self.uploads.lock().insert(id.clone(), opened);
                (
                    200,
                    String::new(),
                    format!("<InitiateMultipartUploadResult><UploadId>{id}</UploadId></InitiateMultipartUploadResult>").into_bytes(),
                )
            }
            "POST" => {
                let Some((metadata, parts)) = query
                    .get("uploadId")
                    .and_then(|upload| self.uploads.lock().remove(upload))
                else {
                    return error(404, "NoSuchUpload");
                };
                let suffix = format!("-{}", parts.len());
                let whole: Vec<u8> = parts.into_values().flatten().collect();
                let etag = escape(&self.store(&key, whole, &suffix, metadata));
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
    /// The bytes that a copy names, or its refusal.
    fn copied(
        &self,
        source: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<Vec<u8>, (u16, String, Vec<u8>)> {
        if !self.copies.load(Ordering::SeqCst) {
            return Err(error(501, "NotImplemented"));
        }
        let source = decode(source);
        let key = source.strip_prefix(&format!("/{}/", self.bucket)).unwrap();
        let objects = self.objects.lock();
        let object = objects.get(key).ok_or_else(|| error(404, "NoSuchKey"))?;
        let tag = headers.get("x-amz-copy-source-if-match");
        if tag.is_some_and(|tag| *tag != object.etag) {
            return Err(error(412, "PreconditionFailed"));
        }
        let Some(range) = headers.get("x-amz-copy-source-range") else {
            return Ok(object.bytes.clone());
        };
        let (first, last) = range
            .strip_prefix("bytes=")
            .unwrap()
            .split_once('-')
            .unwrap();
        let (first, last): (usize, usize) = (first.parse().unwrap(), last.parse().unwrap());
        let bytes = object.bytes.get(first..=last).map(<[u8]>::to_vec);
        bytes.ok_or_else(|| error(416, "InvalidRange"))
    }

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

fn metadata_of(headers: &BTreeMap<String, String>) -> Metadata {
    let own = |name: &String| name.strip_prefix("x-amz-meta-").map(str::to_owned);
    let named = headers
        .iter()
        .filter_map(|(n, v)| Some((own(n)?, v.clone())));
    named.collect()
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
