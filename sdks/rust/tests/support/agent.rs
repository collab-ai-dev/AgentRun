//! A scripted guest agent: the agent side of the wire over any stream, for the client's tests.
//!
//! Commands: `echo ARGS...` prints its arguments; `cat` echoes its input until the end of it;
//! `fail` prints to stderr and exits 3; `sleep` runs until it is killed (exit 137); `refuse` is
//! refused `resource_exhausted`. Sessions echo their input, report a resize, and end on `exit`.
//! Uploads grant 8 bytes of credit at a time; the key `done-key` names an ended upload and
//! `resume-key` one the agent holds 3 bytes of. Downloads serve `/etc/hello`.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use agentrun_desktop_protocol::WindowsDiagnostics;
use agentrun_desktop_protocol::bounds::{MACOS_HELPER_PATH, WINDOWS_HELPER_PATH};
use agentrun_guest_wire::agent::v1::{
    ExecutionOutput, FileCredit, FileOutput, GuestEnvelope, HostEnvelope, OutputStream,
    SessionOutput, guest_envelope, host_envelope,
};
use bytes::Bytes;
use parking_lot::Mutex;
use prost::Message;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// What the mock agent saw, for a test to check.
#[derive(Debug, Default)]
pub struct Seen {
    pub control: Vec<Value>,
    pub uploads: HashMap<String, Vec<u8>>,
    pub resizes: Vec<(u64, u64)>,
    pub keys: Vec<String>,
    pub killed: Vec<u64>,
    /// The one desktop of the guest.
    pub desktop: Desktop,
}

/// The guest's Windows desktop as its helper keeps it.
#[derive(Debug, Default)]
pub struct Desktop {
    pub grant: Option<String>,
    pub closed: bool,
    /// Every request the helper read.
    pub requests: Vec<Value>,
    /// What the helper answers in place of its descriptor: its exit status, its standard output
    /// and its standard error.
    pub instead: Option<(i64, Vec<u8>, &'static str)>,
    /// What the macOS helper and PowerShell read; they answer `instead` alone.
    pub inputs: Vec<Vec<u8>>,
    /// The helper reads its request and never ends.
    pub hangs: bool,
}

/// The digest of the mock desktop's certificate.
pub const DESKTOP_PIN: &str = "5d41402abc4b2a76b9719d911017c5925d41402abc4b2a76b9719d911017c592";

/// How the mock answers the hello.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hello {
    /// `hello_ack` at the current wire, then `ready`.
    Ready,
    /// `hello_ack` at another major, then an `unsupported` error.
    OtherMajor,
    /// An error frame instead of an answer.
    Refuse,
    /// Nothing at all.
    Silent,
}

pub const HELLO_FILE: &[u8] = b"hello world, this is a file of the guest\n";

struct Download {
    data: Vec<u8>,
    sent: usize,
    credit: u64,
    start: u64,
}

struct Upload {
    path: String,
    data: Vec<u8>,
    fail: bool,
}

struct Agent<W> {
    writer: W,
    seen: Arc<Mutex<Seen>>,
    next_id: u64,
    running: HashMap<u64, String>,
    exec_out: HashMap<u64, u64>,
    sessions: HashMap<u64, u64>,
    uploads: HashMap<u64, Upload>,
    downloads: HashMap<u64, Download>,
    /// What each running desktop helper has read.
    helpers: HashMap<u64, Vec<u8>>,
}

async fn read<R: AsyncRead + Unpin>(reader: &mut R) -> Option<HostEnvelope> {
    let mut header = [0u8; 4];
    reader.read_exact(&mut header).await.ok()?;
    let mut payload = vec![0u8; u32::from_be_bytes(header) as usize];
    reader.read_exact(&mut payload).await.ok()?;
    Some(HostEnvelope::decode(payload.as_slice()).expect("a host envelope"))
}

pub fn frame(payload: guest_envelope::Payload) -> Vec<u8> {
    let envelope = GuestEnvelope {
        payload: Some(payload),
    };
    let body = envelope.encode_to_vec();
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(&body);
    out
}

pub fn control(value: &Value) -> Vec<u8> {
    frame(guest_envelope::Payload::ControlJson(
        serde_json::to_vec(value).unwrap(),
    ))
}

impl<W: AsyncWrite + Unpin> Agent<W> {
    async fn send(&mut self, bytes: Vec<u8>) {
        let _ = self.writer.write_all(&bytes).await;
        let _ = self.writer.flush().await;
    }

    async fn json(&mut self, value: Value) {
        self.send(control(&value)).await;
    }

    async fn respond(&mut self, request_id: u64, operation: &str, payload: Option<Value>) {
        let mut response = json!({"operation": operation});
        if let Some(payload) = payload {
            response["payload"] = payload;
        }
        self.json(json!({"op": "response", "request_id": request_id, "response": response}))
            .await;
    }

    async fn refuse(&mut self, request_id: Option<u64>, code: &str, retryable: bool) {
        let mut frame = json!({"op": "error",
            "error": {"code": code, "message": format!("refused: {code}"), "retryable": retryable}});
        if let Some(id) = request_id {
            frame["request_id"] = json!(id);
        }
        self.json(frame).await;
    }

    async fn output(&mut self, execution_id: u64, stream: OutputStream, data: &[u8]) {
        let offset = self.exec_out.entry(execution_id).or_insert(0);
        let at = *offset;
        *offset += data.len() as u64;
        self.send(frame(guest_envelope::Payload::ExecutionOutput(
            ExecutionOutput {
                execution_id,
                stream: stream as i32,
                data: Bytes::copy_from_slice(data),
                offset: at,
            },
        )))
        .await;
    }

    async fn exit(&mut self, execution_id: u64, code: i64) {
        self.running.remove(&execution_id);
        self.json(
            json!({"op": "exit", "result": {"execution_id": execution_id, "exit_code": code}}),
        )
        .await;
    }

    /// The Windows desktop helper, once its request ended.
    async fn desktop(&mut self, id: u64, input: &[u8]) {
        let request: Value = serde_json::from_slice(input).unwrap();
        let grant = [&request["grant"]["grant_id"], &request["grant_id"]]
            .into_iter()
            .find_map(|id| id.as_str().map(str::to_string))
            .unwrap();
        let (code, stdout, stderr) = {
            let desktop = &mut self.seen.lock().desktop;
            desktop.requests.push(request.clone());
            if desktop.hangs {
                return;
            }
            let state = match request["operation"].as_str().unwrap() {
                "close" => {
                    desktop.closed = true;
                    "closed"
                }
                _ => "ready",
            };
            let held = desktop.grant.get_or_insert_with(|| grant.clone()).clone();
            match desktop.instead.clone() {
                Some(instead) => instead,
                None if held != grant => (1, Vec::new(), "another grant owns the desktop"),
                None => {
                    let descriptor = json!({"grant_id": grant, "username": "agentrun-d1",
                        "state": state, "port": 3389, "certificate_sha256": DESKTOP_PIN});
                    (0, serde_json::to_vec(&descriptor).unwrap(), "")
                }
            }
        };
        self.end_helper(id, (code, stdout, stderr)).await;
    }

    async fn end_helper(&mut self, id: u64, answer: (i64, Vec<u8>, &'static str)) {
        let (code, stdout, stderr) = answer;
        for chunk in stdout.chunks(512 << 10) {
            self.output(id, OutputStream::Stdout, chunk).await;
        }
        if !stderr.is_empty() {
            self.output(id, OutputStream::Stderr, stderr.as_bytes())
                .await;
        }
        self.exit(id, code).await;
    }

    async fn session_output(&mut self, session_id: u64, data: &[u8]) {
        let offset = self.sessions.entry(session_id).or_insert(0);
        let at = *offset;
        *offset += data.len() as u64;
        self.send(frame(guest_envelope::Payload::SessionOutput(
            SessionOutput {
                session_id,
                stream: OutputStream::Pty as i32,
                data: Bytes::copy_from_slice(data),
                offset: at,
            },
        )))
        .await;
    }

    async fn push_download(&mut self, transfer_id: u64) {
        let Some(download) = self.downloads.get_mut(&transfer_id) else {
            return;
        };
        let mut frames = Vec::new();
        while download.sent < download.data.len() {
            let at = download.start + download.sent as u64;
            if at >= download.credit {
                break;
            }
            let room = (download.credit - at) as usize;
            let end = (download.sent + room.min(5)).min(download.data.len());
            frames.push(frame(guest_envelope::Payload::FileOutput(FileOutput {
                transfer_id,
                data: Bytes::copy_from_slice(&download.data[download.sent..end]),
                offset: at,
            })));
            download.sent = end;
        }
        let done = download.sent == download.data.len();
        let bytes = download.data.len();
        for bytes in frames {
            self.send(bytes).await;
        }
        if done {
            self.downloads.remove(&transfer_id);
            self.json(json!({"op": "transfer_ended", "transfer_id": transfer_id,
                "result": {"bytes": bytes}}))
                .await;
        }
    }

    async fn request(&mut self, request_id: u64, key: String, request: Value) {
        self.seen.lock().keys.push(key.clone());
        let operation = request["operation"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let payload = request.get("payload").cloned().unwrap_or(Value::Null);
        match operation.as_str() {
            "probe" => self.respond(request_id, "alive", None).await,
            "execute" => {
                let argv: Vec<String> = serde_json::from_value(payload["argv"].clone()).unwrap();
                if argv[0] == "refuse" {
                    self.refuse(Some(request_id), "resource_exhausted", true)
                        .await;
                    return;
                }
                self.next_id += 1;
                let id = self.next_id;
                self.respond(
                    request_id,
                    "exec_accepted",
                    Some(json!({"execution_id": id, "started": true})),
                )
                .await;
                self.running.insert(id, argv[0].clone());
                match argv[0].as_str() {
                    "echo" => {
                        let text = format!("{}\n", argv[1..].join(" "));
                        self.output(id, OutputStream::Stdout, text.as_bytes()).await;
                        self.exit(id, 0).await;
                    }
                    program
                        if program == WINDOWS_HELPER_PATH
                            || program == MACOS_HELPER_PATH
                            || argv == WindowsDiagnostics::COMMAND =>
                    {
                        self.helpers.insert(id, Vec::new());
                    }
                    "fail" => {
                        self.output(id, OutputStream::Stderr, b"boom\n").await;
                        self.exit(id, 3).await;
                    }
                    _ => {}
                }
            }
            "create_session" => {
                self.next_id += 1;
                let id = self.next_id;
                self.respond(
                    request_id,
                    "session_created",
                    Some(json!({"session_id": id, "kind": payload["kind"]})),
                )
                .await;
                self.sessions.insert(id, 0);
                self.session_output(id, b"$ ").await;
            }
            "resize_pty" => {
                let id = payload["session_id"].as_u64().unwrap();
                let rows = payload["request"]["rows"].as_u64().unwrap();
                let columns = payload["request"]["columns"].as_u64().unwrap();
                self.seen.lock().resizes.push((rows, columns));
                self.respond(request_id, "pty_resized", None).await;
                self.session_output(id, format!("[{rows}x{columns}]").as_bytes())
                    .await;
            }
            "close_session" => {
                let id = payload["session_id"].as_u64().unwrap();
                let open = self.sessions.remove(&id).is_some();
                self.respond(request_id, "session_closed", Some(json!({"closed": open})))
                    .await;
                if open {
                    self.json(json!({"op": "session_exit", "session_id": id, "exit_code": 0}))
                        .await;
                }
            }
            "stat_file" => {
                let path = payload["path"].as_str().unwrap().to_string();
                if path == "/missing" {
                    self.refuse(Some(request_id), "not_found", false).await;
                } else {
                    self.respond(
                        request_id,
                        "file_stat",
                        Some(json!({"path": path, "kind": "regular", "size": 41,
                            "mode": 420, "modified_unix_nanos": 7})),
                    )
                    .await;
                }
            }
            "open_transfer" => {
                let path = payload["path"].as_str().unwrap().to_string();
                let direction = &payload["direction"];
                if direction["kind"] == "upload" {
                    if key == "done-key" {
                        self.respond(request_id, "upload_completed", Some(json!({"bytes": 5})))
                            .await;
                        return;
                    }
                    let held: &[u8] = if key == "resume-key" { b"abc" } else { b"" };
                    self.next_id += 1;
                    let id = self.next_id;
                    self.uploads.insert(
                        id,
                        Upload {
                            path: path.clone(),
                            data: held.to_vec(),
                            fail: path == "/fail",
                        },
                    );
                    self.respond(
                        request_id,
                        "upload_opened",
                        Some(json!({"transfer_id": id, "offset": held.len(),
                            "credit": held.len() + 8})),
                    )
                    .await;
                } else {
                    if path == "/missing" {
                        self.refuse(Some(request_id), "not_found", false).await;
                        return;
                    }
                    self.next_id += 1;
                    let id = self.next_id;
                    let start = direction["offset"].as_u64().unwrap_or(0);
                    let mut data = HELLO_FILE[start as usize..].to_vec();
                    if let Some(length) = direction["length"].as_u64() {
                        data.truncate(length as usize);
                    }
                    let window = direction["window"].as_u64().unwrap();
                    self.respond(
                        request_id,
                        "download_opened",
                        Some(json!({"transfer_id": id, "offset": start,
                            "size": HELLO_FILE.len()})),
                    )
                    .await;
                    self.downloads.insert(
                        id,
                        Download {
                            data,
                            sent: 0,
                            credit: start + window,
                            start,
                        },
                    );
                    self.push_download(id).await;
                }
            }
            other => {
                let _ = other;
                self.refuse(Some(request_id), "unsupported", false).await;
            }
        }
    }

    async fn host_frame(&mut self, envelope: HostEnvelope) {
        match envelope.payload.expect("a payload") {
            host_envelope::Payload::ControlJson(json) => {
                let value: Value = serde_json::from_slice(&json).unwrap();
                self.seen.lock().control.push(value.clone());
                match value["op"].as_str().unwrap() {
                    "request" => {
                        let request_id = value["request_id"].as_u64().unwrap();
                        let key = value["idempotency_key"].as_str().unwrap().to_string();
                        self.request(request_id, key, value["request"].clone())
                            .await;
                    }
                    "kill_execution" => {
                        let id = value["execution_id"].as_u64().unwrap();
                        self.seen.lock().killed.push(id);
                        if self.running.contains_key(&id) {
                            self.exit(id, 137).await;
                        }
                    }
                    _ => {}
                }
            }
            host_envelope::Payload::ExecutionInput(input) => {
                let id = input.execution_id;
                if let Some(read) = self.helpers.get_mut(&id) {
                    read.extend_from_slice(&input.data);
                    if input.eof {
                        let read = self.helpers.remove(&id).unwrap();
                        if self.running[&id] == WINDOWS_HELPER_PATH {
                            self.desktop(id, &read).await;
                        } else {
                            let answer = {
                                let desktop = &mut self.seen.lock().desktop;
                                desktop.inputs.push(read);
                                desktop.instead.clone().unwrap()
                            };
                            self.end_helper(id, answer).await;
                        }
                    }
                    return;
                }
                if self.running.get(&id).map(String::as_str) == Some("cat") {
                    if !input.data.is_empty() {
                        let data = input.data.to_vec();
                        self.output(id, OutputStream::Stdout, &data).await;
                    }
                    if input.eof {
                        self.exit(id, 0).await;
                    }
                }
            }
            host_envelope::Payload::SessionInput(input) => {
                if input.data.as_ref() == b"bad" {
                    self.refuse(Some(input.request_id), "invalid_request", false)
                        .await;
                    return;
                }
                self.respond(input.request_id, "session_input_accepted", None)
                    .await;
                let id = input.session_id;
                if input.data.as_ref() == b"exit\n" || input.eof {
                    self.sessions.remove(&id);
                    self.json(json!({"op": "session_exit", "session_id": id, "exit_code": 0}))
                        .await;
                } else {
                    let data = input.data.to_vec();
                    self.session_output(id, &data).await;
                }
            }
            host_envelope::Payload::FileInput(input) => {
                let id = input.transfer_id;
                let Some(upload) = self.uploads.get_mut(&id) else {
                    return;
                };
                assert_eq!(input.offset as usize, upload.data.len(), "upload offset");
                upload.data.extend_from_slice(&input.data);
                let total = upload.data.len() as u64;
                if upload.fail && total > 0 {
                    self.uploads.remove(&id);
                    self.json(json!({"op": "transfer_failed", "transfer_id": id,
                        "error": {"code": "permission_denied", "message": "no", "retryable": false}}))
                        .await;
                    return;
                }
                if input.eof {
                    let upload = self.uploads.remove(&id).unwrap();
                    self.seen
                        .lock()
                        .uploads
                        .insert(upload.path, upload.data.clone());
                    self.json(json!({"op": "transfer_ended", "transfer_id": id,
                        "result": {"bytes": total}}))
                        .await;
                } else {
                    self.send(frame(guest_envelope::Payload::FileCredit(FileCredit {
                        transfer_id: id,
                        up_to: total + 8,
                    })))
                    .await;
                }
            }
            host_envelope::Payload::FileCredit(credit) => {
                if let Some(download) = self.downloads.get_mut(&credit.transfer_id) {
                    download.credit = download.credit.max(credit.up_to);
                }
                self.push_download(credit.transfer_id).await;
            }
        }
    }
}

/// Serves the agent side of the wire over `io` until the client goes away.
pub async fn serve<T>(io: T, hello: Hello, seen: Arc<Mutex<Seen>>)
where
    T: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    let (mut reader, writer) = tokio::io::split(io);
    let mut agent = Agent {
        writer,
        seen,
        next_id: 0,
        running: HashMap::new(),
        exec_out: HashMap::new(),
        sessions: HashMap::new(),
        uploads: HashMap::new(),
        downloads: HashMap::new(),
        helpers: HashMap::new(),
    };
    let Some(first) = read(&mut reader).await else {
        return;
    };
    agent.host_frame_hello(first).await;
    match hello {
        Hello::Ready => {
            agent
                .json(json!({"op": "hello_ack",
                    "wire": agentrun_guest_wire::GuestWireVersion::CURRENT.to_string(),
                    "agent": "mock-agent/1"}))
                .await;
            agent
                .json(json!({"op": "ready",
                    "boot": {"agent_start_uptime_us": 1, "ready_uptime_us": 2},
                    "rootfs": {"transport": "block", "device": "vda", "source": "/dev/vda",
                        "filesystem": "ext4", "read_only": false, "dax": false}}))
                .await;
        }
        Hello::OtherMajor => {
            agent
                .json(json!({"op": "hello_ack", "wire": "2.0", "agent": "mock-agent/2"}))
                .await;
            agent.refuse(None, "unsupported", false).await;
            return;
        }
        Hello::Refuse => {
            agent.refuse(None, "internal", false).await;
            return;
        }
        Hello::Silent => {
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
            return;
        }
    }
    while let Some(envelope) = read(&mut reader).await {
        agent.host_frame(envelope).await;
    }
}

impl<W: AsyncWrite + Unpin> Agent<W> {
    async fn host_frame_hello(&mut self, envelope: HostEnvelope) {
        let Some(host_envelope::Payload::ControlJson(json)) = envelope.payload else {
            panic!("the first frame is not a control frame");
        };
        let value: Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(value["op"], "hello", "the first frame is the hello");
        self.seen.lock().control.push(value);
    }
}
