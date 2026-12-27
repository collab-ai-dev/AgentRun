//! A fake S3-compatible store on a loopback port, for the tests: path-style buckets, `list-type=2`
//! listings, ranged reads, puts, deletes and multipart uploads. A request whose signature does not
//! name the expected access key is refused with 403, so a test proves the credential reached the
//! signer. A store can be told to refuse every request (an outage), and to hold each answer for a
//! while (a store across a link).

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;

/// The parts of each open multipart upload.
type Uploads = BTreeMap<String, BTreeMap<u32, Vec<u8>>>;

/// The fake store.
#[derive(Clone, Debug)]
pub struct FakeS3 {
    pub port: u16,
    pub bucket: String,
    pub access_key: String,
    pub objects: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    uploads: Arc<Mutex<Uploads>>,
    pub down: Arc<AtomicBool>,
    /// Every key is refused from now on, the expected one too.
    pub revoked: Arc<AtomicBool>,
    /// How long each answer waits before its first byte, in milliseconds.
    pub first_byte_ms: Arc<AtomicU64>,
    pub requests: Arc<AtomicUsize>,
    pub refused: Arc<AtomicUsize>,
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
        self.objects.lock().insert(key.to_owned(), bytes.to_vec());
    }

    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.objects.lock().get(key).cloned()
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
            let (status, extra, payload) = self.answer(&method, &target, &headers, body);
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\n{extra}\r\n",
                payload.len()
            );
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
            return (
                503,
                String::new(),
                b"<Error><Code>SlowDown</Code></Error>".to_vec(),
            );
        }
        let signed = headers
            .get("authorization")
            .is_some_and(|auth| auth.contains(&format!("Credential={}/", self.access_key)));
        if !signed || self.revoked.load(Ordering::SeqCst) {
            self.refused.fetch_add(1, Ordering::SeqCst);
            return (
                403,
                String::new(),
                b"<Error><Code>AccessDenied</Code></Error>".to_vec(),
            );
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
            return (
                404,
                String::new(),
                b"<Error><Code>NoSuchBucket</Code></Error>".to_vec(),
            );
        };
        let key = rest.strip_prefix('/').unwrap_or(rest).to_owned();
        match method {
            "GET" if key.is_empty() => {
                let prefix = query.get("prefix").cloned().unwrap_or_default();
                let mut xml = String::from("<ListBucketResult>");
                for (k, v) in self.objects.lock().iter() {
                    if k.starts_with(&prefix) {
                        xml.push_str(&format!(
                            "<Contents><Key>{}</Key><Size>{}</Size><LastModified>2026-01-01T00:00:00Z</LastModified></Contents>",
                            escape(k),
                            v.len()
                        ));
                    }
                }
                xml.push_str("<IsTruncated>false</IsTruncated></ListBucketResult>");
                (200, String::new(), xml.into_bytes())
            }
            "GET" | "HEAD" => {
                // Read under the lock: a range of a large object copies that range alone.
                let objects = self.objects.lock();
                let Some(bytes) = objects.get(&key) else {
                    return (
                        404,
                        String::new(),
                        b"<Error><Code>NoSuchKey</Code></Error>".to_vec(),
                    );
                };
                match headers.get("range").and_then(|r| r.strip_prefix("bytes=")) {
                    Some(range) => {
                        let (first, last) = range.split_once('-').unwrap();
                        let first: usize = first.parse().unwrap();
                        let last: usize = last.parse::<usize>().unwrap().min(bytes.len() - 1);
                        (
                            206,
                            format!("content-range: bytes {first}-{last}/{}\r\n", bytes.len()),
                            bytes[first..=last].to_vec(),
                        )
                    }
                    None => (200, String::new(), bytes.clone()),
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
                    self.objects.lock().insert(key, body);
                    (200, "etag: \"x\"\r\n".to_owned(), Vec::new())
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
                    return (
                        404,
                        String::new(),
                        b"<Error><Code>NoSuchUpload</Code></Error>".to_vec(),
                    );
                };
                let whole: Vec<u8> = parts.into_values().flatten().collect();
                self.objects.lock().insert(key, whole);
                (
                    200,
                    String::new(),
                    b"<CompleteMultipartUploadResult><ETag>\"m\"</ETag></CompleteMultipartUploadResult>".to_vec(),
                )
            }
            "DELETE" => {
                if let Some(upload) = query.get("uploadId") {
                    self.uploads.lock().remove(upload);
                } else {
                    self.objects.lock().remove(&key);
                }
                (204, String::new(), Vec::new())
            }
            _ => (405, String::new(), Vec::new()),
        }
    }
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
}
